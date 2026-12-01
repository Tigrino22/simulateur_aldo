//! Le monde simulé : terrain, végétation, faune, humains, villages, cultures,
//! religions, langues et technologies. Un tick ≈ une semaine de jeu.

pub mod genome;
pub mod language;
pub mod society;
pub mod tech;
pub mod worldgen;

mod fauna;
mod humans;
mod view;
mod villages;

pub use fauna::{Animal, Species};
pub use humans::{Band, Human};
pub use villages::Village;

use genome::Genome;
use language::Language;
use rand::{Rng, SeedableRng};
use rand_chacha::ChaCha8Rng;
use serde::{Deserialize, Serialize};
use society::{Culture, Religion};
use std::collections::{HashMap, HashSet, VecDeque};
use worldgen::{GenParams, Terrain};

pub const TICKS_PER_YEAR: u64 = 48;
pub const SNAPSHOT_VERSION: u32 = 1;
pub const MAX_HUMANS: usize = 8000;
pub const MAX_ANIMALS: usize = 7000;
const GRID: usize = 8;

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct WorldOptions {
    /// Multiplicateur du taux de mutation (1 = normal).
    pub mutation_rate: f32,
}

impl Default for WorldOptions {
    fn default() -> Self {
        WorldOptions { mutation_rate: 1.0 }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Event {
    pub seq: u64,
    pub tick: u64,
    pub kind: String,
    pub text: String,
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StatPoint {
    pub year: u64,
    pub humans: u32,
    pub animals: u32,
    pub villages: u32,
    pub species: u32,
    pub religions: u32,
    pub max_age: u8,
}

fn default_rng() -> ChaCha8Rng {
    ChaCha8Rng::seed_from_u64(0)
}

/// Grille de hachage spatiale pour trouver vite « qui est à portée ».
#[derive(Default)]
pub struct Grid {
    cols: usize,
    rows: usize,
    cells: Vec<Vec<u32>>,
}

impl Grid {
    fn new(w: usize, h: usize) -> Grid {
        let cols = w.div_ceil(GRID);
        let rows = h.div_ceil(GRID);
        Grid { cols, rows, cells: vec![Vec::new(); cols * rows] }
    }
    fn clear(&mut self) {
        for c in self.cells.iter_mut() {
            c.clear();
        }
    }
    fn insert(&mut self, x: f32, y: f32, idx: u32) {
        let cx = (x as usize / GRID).min(self.cols - 1);
        let cy = (y as usize / GRID).min(self.rows - 1);
        self.cells[cy * self.cols + cx].push(idx);
    }
    /// Indices des entités dans les cellules qui touchent le cercle (à filtrer).
    fn near(&self, x: f32, y: f32, r: f32, out: &mut Vec<u32>) {
        out.clear();
        let x0 = ((x - r).max(0.0) as usize / GRID).min(self.cols - 1);
        let x1 = ((x + r).max(0.0) as usize / GRID).min(self.cols - 1);
        let y0 = ((y - r).max(0.0) as usize / GRID).min(self.rows - 1);
        let y1 = ((y + r).max(0.0) as usize / GRID).min(self.rows - 1);
        for cy in y0..=y1 {
            for cx in x0..=x1 {
                out.extend_from_slice(&self.cells[cy * self.cols + cx]);
            }
        }
    }
}

#[derive(Serialize, Deserialize)]
pub struct World {
    pub version: u32,
    pub seed: u64,
    pub params: GenParams,
    pub options: WorldOptions,
    pub terrain: Terrain,
    /// Biomasse comestible par tuile.
    pub veg: Vec<f32>,
    /// Biomasse maximale par tuile (sol, eau, climat).
    pub capacity: Vec<f32>,
    /// Champs cultivés (agriculture) autour des villages.
    pub farmland: Vec<bool>,
    pub tick: u64,
    pub map_version: u32,
    pub next_id: u32,
    pub humans: Vec<Human>,
    pub bands: HashMap<u32, Band>,
    pub animals: Vec<Animal>,
    pub species: Vec<Species>,
    pub villages: Vec<Village>,
    pub family_names: HashMap<u32, String>,
    pub languages: Vec<Language>,
    pub cultures: Vec<Culture>,
    pub religions: Vec<Religion>,
    pub events: VecDeque<Event>,
    pub event_seq: u64,
    pub history: Vec<StatPoint>,
    pub seen_traits: HashSet<String>,
    pub world_techs: u64,
    pub max_generation: u32,
    pub deaths_famine_year: u32,

    #[serde(skip, default = "default_rng")]
    pub rng: ChaCha8Rng,
    #[serde(skip)]
    pub hindex: HashMap<u32, usize>,
    #[serde(skip)]
    pub hgrid: Grid,
    #[serde(skip)]
    pub agrid: Grid,
    #[serde(skip)]
    pub scratch: Vec<u32>,
}

impl World {
    pub fn new(seed: u64, params: GenParams, options: WorldOptions) -> World {
        let terrain = worldgen::generate(seed, params);
        let n = terrain.width * terrain.height;
        let mut w = World {
            version: SNAPSHOT_VERSION,
            seed,
            params,
            options,
            veg: vec![0.0; n],
            capacity: vec![0.0; n],
            farmland: vec![false; n],
            terrain,
            tick: 0,
            map_version: 1,
            next_id: 1,
            humans: vec![],
            bands: HashMap::new(),
            animals: vec![],
            species: vec![],
            villages: vec![],
            family_names: HashMap::new(),
            languages: vec![],
            cultures: vec![],
            religions: vec![],
            events: VecDeque::new(),
            event_seq: 0,
            history: vec![],
            seen_traits: HashSet::new(),
            world_techs: 0,
            max_generation: 0,
            deaths_famine_year: 0,
            rng: ChaCha8Rng::seed_from_u64(seed ^ 0x9e37_79b9_7f4a_7c15),
            hindex: HashMap::new(),
            hgrid: Grid::default(),
            agrid: Grid::default(),
            scratch: vec![],
        };
        w.compute_capacity();
        for i in 0..n {
            w.veg[i] = w.capacity[i] * 0.8;
        }
        w.after_load();
        w.seed_fauna();
        w.log("monde", "Le monde est né. Les continents attendent leurs premiers habitants.".into(), 0.0, 0.0);
        w
    }

    /// À appeler après désérialisation : reconstruit les structures non sauvegardées.
    pub fn after_load(&mut self) {
        self.rng = ChaCha8Rng::seed_from_u64(self.seed ^ self.tick.wrapping_mul(0x2545_f491_4f6c_dd1d) ^ 0xabcdef);
        self.hgrid = Grid::new(self.terrain.width, self.terrain.height);
        self.agrid = Grid::new(self.terrain.width, self.terrain.height);
        self.rebuild_index();
    }

    pub fn id(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub fn year(&self) -> u64 {
        self.tick / TICKS_PER_YEAR
    }

    pub fn log(&mut self, kind: &str, text: String, x: f32, y: f32) {
        self.event_seq += 1;
        self.events.push_back(Event { seq: self.event_seq, tick: self.tick, kind: kind.into(), text, x, y });
        while self.events.len() > 600 {
            self.events.pop_front();
        }
    }

    pub fn compute_capacity(&mut self) {
        let t = &self.terrain;
        for i in 0..self.capacity.len() {
            let b = t.biome_at(i);
            let mut c = b.capacity() * (0.6 + 0.4 * t.moisture[i]);
            if t.river[i] > 0.0 && c > 0.0 {
                c = (c + 0.25).min(1.2);
            }
            self.capacity[i] = c;
        }
    }

    #[inline]
    pub fn tile(&self, x: f32, y: f32) -> usize {
        let xi = (x.max(0.0) as usize).min(self.terrain.width - 1);
        let yi = (y.max(0.0) as usize).min(self.terrain.height - 1);
        yi * self.terrain.width + xi
    }

    pub fn is_land_at(&self, x: f32, y: f32) -> bool {
        if x < 0.0 || y < 0.0 || x >= self.terrain.width as f32 || y >= self.terrain.height as f32 {
            return false;
        }
        self.terrain.is_land(self.tile(x, y))
    }

    /// Température ressentie avec la saison (été/hiver opposés entre hémisphères).
    pub fn temperature_at(&self, i: usize) -> f32 {
        let y = (i / self.terrain.width) as f32 / self.terrain.height as f32;
        let hemi = if y < 0.5 { 1.0 } else { -1.0 };
        let lat = (y - 0.5).abs() * 2.0;
        let phase = (self.tick % TICKS_PER_YEAR) as f32 / TICKS_PER_YEAR as f32 * std::f32::consts::TAU;
        self.terrain.temperature[i] + phase.sin() * 9.0 * lat * hemi
    }

    pub fn season(&self) -> &'static str {
        match (self.tick % TICKS_PER_YEAR) * 4 / TICKS_PER_YEAR {
            0 => "Printemps",
            1 => "Été",
            2 => "Automne",
            _ => "Hiver",
        }
    }

    /// Distance à l'eau douce ou salée la plus proche (limitée à `r`).
    pub fn water_near(&self, x: f32, y: f32, r: i32) -> (bool, bool, bool) {
        let (mut river, mut sea, mut fresh) = (false, false, false);
        let (cx, cy) = (x as i32, y as i32);
        let (w, h) = (self.terrain.width as i32, self.terrain.height as i32);
        for dy in -r..=r {
            for dx in -r..=r {
                let (nx, ny) = (cx + dx, cy + dy);
                if nx < 0 || ny < 0 || nx >= w || ny >= h {
                    continue;
                }
                let i = (ny * w + nx) as usize;
                if self.terrain.river[i] > 0.0 {
                    river = true;
                    fresh = true;
                }
                match self.terrain.biome_at(i) {
                    worldgen::Biome::Lake => fresh = true,
                    worldgen::Biome::Coast | worldgen::Biome::Ocean => sea = true,
                    _ => {}
                }
            }
        }
        (river, sea, fresh)
    }

    pub fn rebuild_index(&mut self) {
        self.hindex.clear();
        for (i, h) in self.humans.iter().enumerate() {
            self.hindex.insert(h.id, i);
        }
    }

    fn rebuild_grids(&mut self) {
        self.hgrid.clear();
        for (i, h) in self.humans.iter().enumerate() {
            self.hgrid.insert(h.x, h.y, i as u32);
        }
        self.agrid.clear();
        for (i, a) in self.animals.iter().enumerate() {
            self.agrid.insert(a.x, a.y, i as u32);
        }
    }

    fn grow_vegetation(&mut self) {
        // Appelé tous les 5 ticks : la végétation repousse vers sa capacité.
        for i in 0..self.veg.len() {
            let mut cap = self.capacity[i];
            if self.farmland[i] {
                cap = (cap * 1.7).max(0.6);
            }
            let v = self.veg[i];
            if v < cap {
                self.veg[i] = (v + (cap - v) * 0.07 + 0.002).min(cap);
            } else {
                self.veg[i] = v - (v - cap) * 0.1;
            }
        }
    }

    pub fn step(&mut self) {
        self.tick += 1;
        if self.tick % 5 == 0 {
            self.grow_vegetation();
        }
        self.rebuild_grids();
        self.update_humans();
        self.update_animals();
        if self.tick % TICKS_PER_YEAR == 0 {
            self.yearly();
        }
    }

    fn yearly(&mut self) {
        self.update_bands();
        self.update_villages();
        self.update_species();
        let max_age = self.villages.iter().map(|v| tech::age_of(v.techs)).max().unwrap_or(0) as u8;
        self.history.push(StatPoint {
            year: self.year(),
            humans: self.humans.len() as u32,
            animals: self.animals.len() as u32,
            villages: self.villages.len() as u32,
            species: self.species.iter().filter(|s| s.extinct.is_none()).count() as u32,
            religions: self.religions.iter().filter(|r| r.followers > 0).count() as u32,
            max_age,
        });
        if self.history.len() > 1500 {
            // On garde un point sur deux pour les années anciennes.
            let keep: Vec<StatPoint> = self.history.iter().enumerate().filter(|(i, _)| i % 2 == 0).map(|(_, p)| p.clone()).collect();
            self.history = keep;
        }
        self.deaths_famine_year = 0;
    }

    // ------------------------------------------------------------------
    // Pouvoirs divins
    // ------------------------------------------------------------------

    pub fn power_bless(&mut self, x: f32, y: f32) {
        let r = 7i32;
        let (w, h) = (self.terrain.width as i32, self.terrain.height as i32);
        for dy in -r..=r {
            for dx in -r..=r {
                if dx * dx + dy * dy > r * r {
                    continue;
                }
                let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                if nx < 0 || ny < 0 || nx >= w || ny >= h {
                    continue;
                }
                let i = (ny * w + nx) as usize;
                self.veg[i] = (self.capacity[i] * 1.3).max(if self.terrain.is_land(i) { 0.5 } else { 0.0 });
            }
        }
        self.log("pouvoir", "Une pluie bienfaisante rend la terre fertile.".into(), x, y);
        self.miracle_witnessed(x, y, false);
    }

    pub fn power_meteor(&mut self, x: f32, y: f32) {
        let r = 6.0f32;
        let (w, h) = (self.terrain.width as i32, self.terrain.height as i32);
        let ri = r as i32 + 3;
        for dy in -ri..=ri {
            for dx in -ri..=ri {
                let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                if nx < 0 || ny < 0 || nx >= w || ny >= h {
                    continue;
                }
                let d = ((dx * dx + dy * dy) as f32).sqrt();
                let i = (ny * w + nx) as usize;
                if d <= r {
                    let k = 1.0 - d / r;
                    self.terrain.elevation[i] = (self.terrain.elevation[i] - 0.06 * k).max(0.0);
                }
                if d <= r + 3.0 {
                    self.veg[i] = 0.0;
                }
            }
        }
        // Un anneau surélevé autour du cratère.
        for a in 0..64 {
            let ang = a as f32 / 64.0 * std::f32::consts::TAU;
            let (nx, ny) = ((x + ang.cos() * (r + 0.5)) as i32, (y + ang.sin() * (r + 0.5)) as i32);
            if nx >= 0 && ny >= 0 && nx < w && ny < h {
                let i = (ny * w + nx) as usize;
                self.terrain.elevation[i] = (self.terrain.elevation[i] + 0.02).min(1.0);
            }
        }
        self.terrain.recompute_biomes();
        self.compute_capacity();
        self.map_version += 1;
        let mut dead_h = 0;
        self.humans.retain(|h| {
            let d = ((h.x - x).powi(2) + (h.y - y).powi(2)).sqrt();
            let dead = d < r + 2.0;
            if dead {
                dead_h += 1;
            }
            !dead
        });
        let before = self.animals.len();
        self.animals.retain(|a| ((a.x - x).powi(2) + (a.y - y).powi(2)).sqrt() >= r + 2.0);
        let dead_a = before - self.animals.len();
        self.rebuild_index();
        self.log(
            "catastrophe",
            format!("Une météorite s'écrase ! {} humains et {} animaux périssent.", dead_h, dead_a),
            x,
            y,
        );
        self.miracle_witnessed(x, y, true);
    }

    pub fn power_spawn_animals(&mut self, x: f32, y: f32, carnivore: bool) {
        if !self.is_land_at(x, y) {
            return;
        }
        let sp = self.new_species(carnivore, None, x, y);
        let center = self.species.iter().find(|s| s.id == sp).unwrap().center;
        let n = if carnivore { 6 } else { 14 };
        for _ in 0..n {
            let g = Genome::around(&center.0, 0.03, &mut self.rng);
            let (ax, ay) = (x + self.rng.gen_range(-3.0..3.0), y + self.rng.gen_range(-3.0..3.0));
            if self.is_land_at(ax, ay) {
                self.add_animal(sp, ax, ay, g);
            }
        }
        let name = self.species.iter().find(|s| s.id == sp).unwrap().name.clone();
        self.log(
            "espèce",
            format!("Une nouvelle espèce {} apparaît : les {}.", if carnivore { "de prédateurs" } else { "d'herbivores" }, name),
            x,
            y,
        );
    }

    pub fn pick_land_near(&mut self, x: f32, y: f32, r: f32) -> Option<(f32, f32)> {
        for _ in 0..30 {
            let (nx, ny) = (x + self.rng.gen_range(-r..=r), y + self.rng.gen_range(-r..=r));
            if self.is_land_at(nx, ny) {
                return Some((nx, ny));
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn humans_settle_and_reproduce() {
        let p = GenParams { width: 192, height: 192, ..Default::default() };
        let mut w = World::new(3, p, WorldOptions::default());
        // Cherche une bonne tuile de terre fertile pour faire apparaître un groupe.
        let mut best = (0usize, 0.0f32);
        for i in 0..w.capacity.len() {
            if w.capacity[i] > best.1 && w.terrain.temperature[i] > 8.0 && w.terrain.temperature[i] < 26.0 {
                best = (i, w.capacity[i]);
            }
        }
        let (x, y) = ((best.0 % 192) as f32 + 0.5, (best.0 / 192) as f32 + 0.5);
        w.spawn_humans(x, y, 12);
        for _ in 0..(TICKS_PER_YEAR * 60) {
            w.step();
        }
        assert!(!w.humans.is_empty(), "les humains se sont éteints");
        assert!(w.max_generation >= 1, "aucune naissance");
        assert!(!w.villages.is_empty(), "aucun village fondé");
        // Sérialisation aller-retour.
        let bytes = bincode::serialize(&w).unwrap();
        let mut w2: World = bincode::deserialize(&bytes).unwrap();
        w2.after_load();
        assert_eq!(w2.humans.len(), w.humans.len());
        w2.step();
    }
}

#[cfg(test)]
mod bench {
    use super::*;

    /// Run long sans rendu pour équilibrer : `cargo test --release long_run -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn long_run() {
        let years: u64 = std::env::var("YEARS").ok().and_then(|v| v.parse().ok()).unwrap_or(300);
        let t0 = std::time::Instant::now();
        let mut w = World::new(12345, GenParams::default(), WorldOptions::default());
        println!("génération : {:?}", t0.elapsed());
        let mut spots = vec![];
        for i in (0..w.capacity.len()).step_by(997) {
            let t = w.terrain.temperature[i];
            if w.capacity[i] > 0.6 && t > 8.0 && t < 26.0 {
                spots.push(i);
            }
        }
        for k in 0..3 {
            let i = spots[k * spots.len() / 3];
            let (x, y) = ((i % w.terrain.width) as f32 + 0.5, (i / w.terrain.width) as f32 + 0.5);
            w.spawn_humans(x, y, 12);
        }
        let t1 = std::time::Instant::now();
        for y in 0..years {
            let ty = std::time::Instant::now();
            for _ in 0..TICKS_PER_YEAR {
                w.step();
            }
            if y % 25 == 0 {
                println!(
                    "an {:4} | humains {:5} | animaux {:5} | villages {:3} | espèces {:3} | religions {:2} | cultures {:2} | âge max {} | {:?}/an",
                    w.year(),
                    w.humans.len(),
                    w.animals.len(),
                    w.villages.len(),
                    w.species.iter().filter(|s| s.extinct.is_none()).count(),
                    w.religions.iter().filter(|r| r.followers > 0).count(),
                    w.cultures.len(),
                    w.villages.iter().map(|v| v.age).max().unwrap_or(0),
                    ty.elapsed()
                );
            }
        }
        println!("simulation : {:?} pour {} ans", t1.elapsed(), years);
        for e in w.events.iter().rev().take(60).collect::<Vec<_>>().into_iter().rev() {
            println!("[an {}] {}", e.tick / TICKS_PER_YEAR, e.text);
        }
        let bytes = bincode::serialize(&w).unwrap();
        let z = zstd::encode_all(&bytes[..], 3).unwrap();
        println!("snapshot : {} Ko brut, {} Ko zstd", bytes.len() / 1024, z.len() / 1024);
    }
}
