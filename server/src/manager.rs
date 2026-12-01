//! Fait tourner chaque monde sur son propre thread, 24 h/24, indépendamment
//! des navigateurs connectés. Les clients reçoivent des « frames » publiées
//! régulièrement ; les commandes sont appliquées au début du tick suivant.

use crate::db::{Db, SnapshotRow, WorldRow};
use crate::sim::worldgen::GenParams;
use crate::sim::{SNAPSHOT_VERSION, World, WorldOptions};
use anyhow::{Context, Result, bail};
use serde_json::Value;
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::{oneshot, watch};

pub const SPEEDS: [f32; 6] = [0.0, 1.0, 2.0, 5.0, 10.0, 25.0];
const BASE_TPS: f32 = 8.0;
const MAX_MANUAL_SAVES: usize = 20;

pub enum Inspect {
    Human(u32),
    Village(u32),
    Tile(f32, f32),
}

pub enum Cmd {
    Spawn { x: f32, y: f32, count: usize },
    Animals { x: f32, y: f32, carnivore: bool },
    Bless { x: f32, y: f32 },
    Meteor { x: f32, y: f32 },
    Speed(f32),
    Inspect(Inspect, oneshot::Sender<Value>),
    Save { name: String, reply: oneshot::Sender<Result<SnapshotRow, String>> },
    Restore { path: String, reply: oneshot::Sender<Result<(), String>> },
    Map(oneshot::Sender<Arc<Vec<u8>>>),
    Chronicle(oneshot::Sender<Value>),
    Stop { save: bool, reply: oneshot::Sender<()> },
}

#[derive(Default)]
pub struct Frame {
    pub entities: Arc<Vec<u8>>,
    pub meta: Arc<String>,
    pub meta_seq: u64,
    pub veg: Arc<Vec<u8>>,
    pub veg_seq: u64,
    pub history: Arc<String>,
    pub history_seq: u64,
}

pub struct Handle {
    pub tx: Sender<Cmd>,
    pub frames: watch::Receiver<Arc<Frame>>,
}

pub struct Manager {
    pub db: Arc<Db>,
    pub data_dir: PathBuf,
    pub autosave_secs: u64,
    worlds: Mutex<HashMap<i64, Handle>>,
}

impl Manager {
    pub fn new(db: Arc<Db>, data_dir: PathBuf, autosave_secs: u64) -> Manager {
        Manager { db, data_dir, autosave_secs, worlds: Mutex::new(HashMap::new()) }
    }

    pub fn world_dir(&self, id: i64) -> PathBuf {
        self.data_dir.join("worlds").join(id.to_string())
    }

    pub fn handle(&self, id: i64) -> Option<(Sender<Cmd>, watch::Receiver<Arc<Frame>>)> {
        self.worlds.lock().unwrap().get(&id).map(|h| (h.tx.clone(), h.frames.clone()))
    }

    pub fn send(&self, id: i64, cmd: Cmd) -> bool {
        match self.worlds.lock().unwrap().get(&id) {
            Some(h) => h.tx.send(cmd).is_ok(),
            None => false,
        }
    }

    /// Démarre tous les mondes connus (au lancement du serveur).
    pub fn start_all(self: &Arc<Self>) -> Result<()> {
        for row in self.db.all_worlds()? {
            if let Err(e) = self.start(&row) {
                tracing::error!("impossible de démarrer le monde {} : {e:#}", row.id);
            }
        }
        Ok(())
    }

    pub fn start(self: &Arc<Self>, row: &WorldRow) -> Result<()> {
        std::fs::create_dir_all(self.world_dir(row.id))?;
        // Reprend la sauvegarde la plus récente, sinon génère le monde.
        let mut world = None;
        for s in self.db.snapshots(row.id)? {
            match load_snapshot(Path::new(&s.path)) {
                Ok(w) => {
                    tracing::info!("monde {} repris depuis « {} » (an {})", row.id, s.name, s.year);
                    world = Some(w);
                    break;
                }
                Err(e) => tracing::warn!("sauvegarde {} illisible : {e:#}", s.path),
            }
        }
        let world = match world {
            Some(w) => w,
            None => {
                let t0 = Instant::now();
                let w = World::new(row.seed as u64, params_of(row), WorldOptions { mutation_rate: row.mutation as f32 });
                tracing::info!("monde {} généré en {:?}", row.id, t0.elapsed());
                w
            }
        };
        let (tx, rx) = channel();
        let (ftx, frx) = watch::channel(Arc::new(Frame::default()));
        let me = self.clone();
        let id = row.id;
        std::thread::Builder::new().name(format!("monde-{id}")).spawn(move || run_world(me, id, world, rx, ftx))?;
        self.worlds.lock().unwrap().insert(id, Handle { tx, frames: frx });
        Ok(())
    }

    pub async fn stop(&self, id: i64, save: bool) {
        let h = self.worlds.lock().unwrap().remove(&id);
        if let Some(h) = h {
            let (otx, orx) = oneshot::channel();
            if h.tx.send(Cmd::Stop { save, reply: otx }).is_ok() {
                let _ = tokio::time::timeout(Duration::from_secs(30), orx).await;
            }
        }
    }

    pub async fn stop_all(&self) {
        let ids: Vec<i64> = self.worlds.lock().unwrap().keys().copied().collect();
        for id in ids {
            self.stop(id, true).await;
        }
    }

    pub fn save_world(&self, id: i64, world: &World, name: &str, auto: bool) -> Result<SnapshotRow> {
        let dir = self.world_dir(id);
        std::fs::create_dir_all(&dir)?;
        let file = if auto { "auto.bin.zst".to_string() } else { format!("save-{}-{}.bin.zst", crate::db::now(), world.tick) };
        let path = dir.join(&file);
        let bytes = write_snapshot(world, &path)?;
        let path_s = path.to_string_lossy().to_string();
        let year = world.year() as i64;
        let pop = world.humans.len() as i64;
        if auto {
            self.db.upsert_auto(id, year, pop, bytes as i64, &path_s)?;
        } else {
            self.db.add_snapshot(id, name, "manual", year, pop, bytes as i64, &path_s)?;
            // Rotation : on garde les N sauvegardes manuelles les plus récentes.
            let manual: Vec<SnapshotRow> = self.db.snapshots(id)?.into_iter().filter(|s| s.kind == "manual").collect();
            for old in manual.iter().skip(MAX_MANUAL_SAVES) {
                let _ = std::fs::remove_file(&old.path);
                self.db.delete_snapshot(old.id)?;
            }
        }
        let row = self.db.snapshots(id)?.into_iter().find(|s| s.path == path_s).context("sauvegarde introuvable")?;
        Ok(row)
    }
}

pub fn params_of(row: &WorldRow) -> GenParams {
    GenParams { width: row.size as usize, height: row.size as usize, ocean: row.ocean as f32, climate: row.climate as f32 }
}

const MAGIC: &[u8; 4] = b"GNS1";

/// Écriture atomique : fichier temporaire puis renommage.
pub fn write_snapshot(world: &World, path: &Path) -> Result<usize> {
    let raw = bincode::serialize(world)?;
    let z = zstd::encode_all(&raw[..], 3)?;
    let tmp = path.with_extension("tmp");
    {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(MAGIC)?;
        f.write_all(&SNAPSHOT_VERSION.to_le_bytes())?;
        f.write_all(&z)?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, path)?;
    Ok(z.len() + 8)
}

pub fn load_snapshot(path: &Path) -> Result<World> {
    let data = std::fs::read(path)?;
    if data.len() < 8 || &data[0..4] != MAGIC {
        bail!("format de sauvegarde inconnu");
    }
    let version = u32::from_le_bytes(data[4..8].try_into().unwrap());
    if version != SNAPSHOT_VERSION {
        bail!("sauvegarde en version {version}, attendu {SNAPSHOT_VERSION}");
    }
    let raw = zstd::decode_all(&data[8..])?;
    let mut w: World = bincode::deserialize(&raw)?;
    w.after_load();
    Ok(w)
}

fn run_world(mgr: Arc<Manager>, id: i64, mut world: World, rx: Receiver<Cmd>, ftx: watch::Sender<Arc<Frame>>) {
    let mut speed = 1.0f32;
    let mut debt = 0.0f32;
    let mut last = Instant::now();
    let mut last_entities = Instant::now() - Duration::from_secs(1);
    let mut last_meta = Instant::now() - Duration::from_secs(5);
    let mut last_veg = Instant::now() - Duration::from_secs(60);
    let mut last_hist = Instant::now() - Duration::from_secs(60);
    let mut last_save = Instant::now();
    let mut map_cache: Option<(u32, Arc<Vec<u8>>)> = None;
    let mut frame = Frame::default();
    let mut seq = 0u64;
    loop {
        // --- Commandes -------------------------------------------------------
        let mut force_meta = false;
        loop {
            let cmd = match rx.try_recv() {
                Ok(c) => c,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return,
            };
            force_meta = true;
            match cmd {
                Cmd::Spawn { x, y, count } => {
                    world.spawn_humans(x, y, count.clamp(1, 30));
                }
                Cmd::Animals { x, y, carnivore } => world.power_spawn_animals(x, y, carnivore),
                Cmd::Bless { x, y } => world.power_bless(x, y),
                Cmd::Meteor { x, y } => world.power_meteor(x, y),
                Cmd::Speed(s) => speed = s.clamp(0.0, 25.0),
                Cmd::Inspect(what, reply) => {
                    let v = match what {
                        Inspect::Human(h) => world.inspect_human(h),
                        Inspect::Village(v) => world.inspect_village(v),
                        Inspect::Tile(x, y) => world.inspect_tile(x, y),
                    };
                    let _ = reply.send(v);
                }
                Cmd::Save { name, reply } => {
                    let r = mgr.save_world(id, &world, &name, false).map_err(|e| format!("{e:#}"));
                    if r.is_ok() {
                        world.log("sauvegarde", format!("Le monde est sauvegardé : « {} ».", name), 0.0, 0.0);
                    }
                    let _ = reply.send(r);
                }
                Cmd::Restore { path, reply } => match load_snapshot(Path::new(&path)) {
                    Ok(w) => {
                        world = w;
                        world.log("sauvegarde", "Retour dans le temps : une sauvegarde a été restaurée.".into(), 0.0, 0.0);
                        last_veg = Instant::now() - Duration::from_secs(60);
                        last_hist = Instant::now() - Duration::from_secs(60);
                        let _ = reply.send(Ok(()));
                    }
                    Err(e) => {
                        let _ = reply.send(Err(format!("{e:#}")));
                    }
                },
                Cmd::Map(reply) => {
                    let m = match &map_cache {
                        Some((v, m)) if *v == world.map_version => m.clone(),
                        _ => {
                            let m = Arc::new(world.map_bytes());
                            map_cache = Some((world.map_version, m.clone()));
                            m
                        }
                    };
                    let _ = reply.send(m);
                }
                Cmd::Chronicle(reply) => {
                    let _ = reply.send(serde_json::to_value(&world.events).unwrap_or_default());
                }
                Cmd::Stop { save, reply } => {
                    if save {
                        if let Err(e) = mgr.save_world(id, &world, "", true) {
                            tracing::error!("sauvegarde du monde {id} à l'arrêt : {e:#}");
                        }
                    }
                    let _ = reply.send(());
                    return;
                }
            }
        }

        // --- Simulation ------------------------------------------------------
        let now = Instant::now();
        let dt = now.duration_since(last).as_secs_f32();
        last = now;
        if speed > 0.0 {
            debt = (debt + dt * BASE_TPS * speed).min(BASE_TPS * speed * 0.5 + 1.0);
            let budget = Instant::now();
            while debt >= 1.0 && budget.elapsed() < Duration::from_millis(120) {
                world.step();
                debt -= 1.0;
            }
            // Si le CPU ne suit pas, le temps de jeu ralentit au lieu de saturer.
            if budget.elapsed() >= Duration::from_millis(120) {
                debt = 0.0;
            }
        }

        // --- Publication -----------------------------------------------------
        let mut changed = false;
        if now.duration_since(last_entities) >= Duration::from_millis(200) {
            frame.entities = Arc::new(world.entities_bytes());
            last_entities = now;
            changed = true;
        }
        if force_meta || now.duration_since(last_meta) >= Duration::from_millis(1000) {
            let since = world.event_seq.saturating_sub(60);
            let mut meta = world.meta_json(since, speed);
            if let Some(o) = meta.as_object_mut() {
                o.remove("history");
            }
            frame.meta = Arc::new(meta.to_string());
            seq += 1;
            frame.meta_seq = seq;
            last_meta = now;
            changed = true;
        }
        if now.duration_since(last_veg) >= Duration::from_secs(4) {
            frame.veg = Arc::new(world.veg_bytes());
            seq += 1;
            frame.veg_seq = seq;
            last_veg = now;
            changed = true;
        }
        if now.duration_since(last_hist) >= Duration::from_secs(10) {
            let h = serde_json::json!({"type": "history", "history": world.history.iter().rev().take(500).collect::<Vec<_>>()});
            frame.history = Arc::new(h.to_string());
            seq += 1;
            frame.history_seq = seq;
            last_hist = now;
            changed = true;
        }
        if changed {
            let f = Frame {
                entities: frame.entities.clone(),
                meta: frame.meta.clone(),
                meta_seq: frame.meta_seq,
                veg: frame.veg.clone(),
                veg_seq: frame.veg_seq,
                history: frame.history.clone(),
                history_seq: frame.history_seq,
            };
            let _ = ftx.send(Arc::new(f));
        }

        // --- Sauvegarde automatique --------------------------------------------
        if now.duration_since(last_save) >= Duration::from_secs(mgr.autosave_secs) {
            last_save = now;
            match mgr.save_world(id, &world, "", true) {
                Ok(s) => tracing::info!("monde {id} sauvegardé automatiquement ({} Ko, an {})", s.bytes / 1024, s.year),
                Err(e) => tracing::error!("sauvegarde automatique du monde {id} : {e:#}"),
            }
        }

        std::thread::sleep(Duration::from_millis(15));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_roundtrip() {
        let p = GenParams { width: 128, height: 128, ..Default::default() };
        let mut w = World::new(9, p, WorldOptions::default());
        for _ in 0..100 {
            w.step();
        }
        let dir = std::env::temp_dir().join(format!("genesis-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("s.bin.zst");
        write_snapshot(&w, &path).unwrap();
        let w2 = load_snapshot(&path).unwrap();
        assert_eq!(w2.tick, w.tick);
        assert_eq!(w2.animals.len(), w.animals.len());
        assert_eq!(w2.terrain.biome, w.terrain.biome);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
