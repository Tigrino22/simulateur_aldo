//! Bandes nomades, fondation et vie des villages : chef, culture, religion,
//! savoirs, essaimage vers de nouveaux villages, abandon.

use super::genome;
use super::humans::Band;
use super::society::{self, Culture, Deity, Dogma, Religion, MOBILITY, OPENNESS, PIETY};
use super::tech::{self, TECHS};
use super::{TICKS_PER_YEAR, World};
use rand::Rng;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Village {
    pub id: u32,
    pub name: String,
    pub x: f32,
    pub y: f32,
    pub founded: u64,
    pub language: u32,
    pub culture: Option<u32>,
    pub religion: Option<u32>,
    pub food: f32,
    pub population: u32,
    pub chief: Option<u32>,
    pub parent: Option<u32>,
    pub techs: u64,
    pub knowledge: f32,
    pub famine: u32,
    pub hue: f32,
    pub houses: u32,
    pub age: u8,
}

impl Village {
    pub fn radius(&self) -> f32 {
        3.5 + (self.population as f32).sqrt() * 0.9
    }
    pub fn food_cap(&self) -> f32 {
        let k = if tech::has(self.techs, 4) { 2.0 } else { 1.0 };
        (6.0 + self.population as f32 * 2.0) * k
    }
}

impl World {
    /// Intérêt d'un site pour s'installer : nourriture, eau, climat.
    fn site_score(&self, x: f32, y: f32) -> f32 {
        if !self.is_land_at(x, y) {
            return -1.0;
        }
        let mut food = 0.0;
        let mut c = 0.0;
        for dy in -3..=3 {
            for dx in -3..=3 {
                let (nx, ny) = (x + dx as f32, y + dy as f32);
                if self.is_land_at(nx, ny) {
                    food += self.capacity[self.tile(nx, ny)];
                }
                c += 1.0;
            }
        }
        let (river, sea, fresh) = self.water_near(x, y, 4);
        let t = self.terrain.temperature[self.tile(x, y)];
        let climate = if (8.0..26.0).contains(&t) { 0.15 } else if (0.0..32.0).contains(&t) { 0.0 } else { -0.3 };
        food / c + if river || fresh { 0.3 } else { 0.0 } + if sea { 0.12 } else { 0.0 } + climate
    }

    pub(super) fn update_bands(&mut self) {
        let mut members: HashMap<u32, Vec<usize>> = HashMap::new();
        for (i, h) in self.humans.iter().enumerate() {
            if let (Some(b), None) = (h.band, h.village) {
                members.entry(b).or_default().push(i);
            }
        }
        let ids: Vec<u32> = self.bands.keys().copied().collect();
        for id in ids {
            let Some(m) = members.get(&id) else {
                self.bands.remove(&id);
                continue;
            };
            let b = self.bands[&id].clone();
            let score = self.site_score(b.x, b.y);
            let adults = m.iter().filter(|&&i| self.humans[i].is_adult()).count();
            let couples = m.iter().filter(|&&i| self.humans[i].partner.is_some()).count() / 2;
            let settled_years = (self.tick - b.since) / TICKS_PER_YEAR;
            // Un village existe déjà tout près : on le rejoint.
            if let Some(v) = self.villages.iter().find(|v| (v.x - b.x).abs() < 12.0 && (v.y - b.y).abs() < 12.0) {
                let (vid, rel, name) = (v.id, v.religion, v.name.clone());
                for &i in m {
                    self.humans[i].village = Some(vid);
                    self.humans[i].band = None;
                    if self.humans[i].religion.is_none() {
                        self.humans[i].religion = rel;
                    }
                }
                self.bands.remove(&id);
                if b.parent_village.is_none() {
                    self.log("village", format!("Un groupe nomade rejoint le village de {}.", name), b.x, b.y);
                }
                continue;
            }
            if settled_years >= 2 && score > 0.55 && (couples >= 1 || adults >= 3) {
                self.found_village(&b, m.clone());
                self.bands.remove(&id);
                continue;
            }
            // Mauvais site, ou envie d'ailleurs : la bande migre.
            let mobility = b.culture.and_then(|c| self.cultures.iter().find(|x| x.id == c)).map(|c| c.values[MOBILITY]).unwrap_or(0.5);
            if score < 0.55 || self.rng.r#gen::<f32>() < 0.1 * mobility {
                let mut best = (b.x, b.y, score);
                for _ in 0..14 {
                    let a = self.rng.gen_range(0.0..std::f32::consts::TAU);
                    let d = self.rng.gen_range(6.0..26.0);
                    let (cx, cy) = (b.x + a.cos() * d, b.y + a.sin() * d);
                    let s = self.site_score(cx, cy);
                    if s > best.2 + 0.03 {
                        best = (cx, cy, s);
                    }
                }
                if best.0 != b.x || best.1 != b.y {
                    let bb = self.bands.get_mut(&id).unwrap();
                    bb.x = best.0;
                    bb.y = best.1;
                    bb.since = self.tick;
                }
            }
        }
    }

    fn found_village(&mut self, b: &Band, members: Vec<usize>) {
        let id = self.id();
        // Une nouvelle colonie peut faire évoluer la langue de ses parents.
        let mut lang_id = b.language;
        if b.parent_village.is_some() && self.rng.r#gen::<f32>() < 0.35 {
            if let Some(parent) = self.languages.iter().find(|l| l.id == b.language).cloned() {
                let nid = self.id();
                let nl = parent.derive(nid, &mut self.rng);
                self.languages.push(nl);
                lang_id = nid;
            }
        }
        let lang = self.languages.iter().find(|l| l.id == lang_id).cloned().unwrap();
        let name = lang.place_name(&mut self.rng);
        let ti = self.tile(b.x, b.y);
        let (river, sea, _) = self.water_near(b.x, b.y, 4);
        let milieu = society::milieu_from(self.terrain.biome_at(ti), river, sea);
        // Culture : héritée (et adaptée au nouveau milieu) ou toute neuve.
        let culture_id = match b.culture.and_then(|c| self.cultures.iter().find(|x| x.id == c)).cloned() {
            Some(parent) if parent.milieu == milieu && self.rng.r#gen::<f32>() < 0.75 => parent.id,
            Some(parent) => {
                let cid = self.id();
                let mut c = parent.derive(cid, lang.word(&mut self.rng), self.tick, &mut self.rng);
                c.adapt(milieu, 0.25);
                let txt = format!(
                    "Une nouvelle culture se forme à {} : {} (issue des {}).",
                    name,
                    c.describe(),
                    parent.name
                );
                self.cultures.push(c);
                self.log("culture", txt, b.x, b.y);
                cid
            }
            None => {
                let cid = self.id();
                let c = Culture::random(cid, lang.word(&mut self.rng), milieu, self.tick, &mut self.rng);
                let txt = format!("Naissance d'une culture : {}.", c.describe());
                self.cultures.push(c);
                self.log("culture", txt, b.x, b.y);
                cid
            }
        };
        let parent_techs = b.parent_village.and_then(|p| self.villages.iter().find(|v| v.id == p)).map(|v| v.techs).unwrap_or(0);
        let v = Village {
            id,
            name: name.clone(),
            x: b.x,
            y: b.y,
            founded: self.tick,
            language: lang_id,
            culture: Some(culture_id),
            religion: b.religion,
            food: 4.0,
            population: members.len() as u32,
            chief: None,
            parent: b.parent_village,
            techs: parent_techs | 1, // le feu est connu de tous
            knowledge: 0.0,
            famine: 0,
            hue: self.rng.r#gen(),
            houses: 1,
            age: 0,
        };
        for &i in &members {
            let h = &mut self.humans[i];
            h.village = Some(id);
            h.band = None;
            h.language = lang_id;
        }
        let first = self.villages.is_empty();
        self.villages.push(v);
        let txt = if first {
            format!("Premier village du monde : {} est fondé par {} personnes.", name, members.len())
        } else if let Some(p) = b.parent_village.and_then(|p| self.villages.iter().find(|v| v.id == p)) {
            format!("Des colons venus de {} fondent {}.", p.name, name)
        } else {
            format!("Fondation du village de {}.", name)
        };
        self.log("village", txt, b.x, b.y);
    }

    pub(super) fn update_villages(&mut self) {
        let n = self.villages.len();
        if n == 0 {
            return;
        }
        // Membres par village.
        let vindex: HashMap<u32, usize> = self.villages.iter().enumerate().map(|(i, v)| (v.id, i)).collect();
        let mut members: Vec<Vec<usize>> = vec![vec![]; n];
        for (i, h) in self.humans.iter().enumerate() {
            if let Some(&vi) = h.village.and_then(|v| vindex.get(&v)) {
                members[vi].push(i);
            }
        }
        // Abandon des villages vides.
        let mut abandoned = vec![];
        for vi in 0..n {
            if members[vi].is_empty() {
                abandoned.push(vi);
            }
        }
        for &vi in abandoned.iter().rev() {
            let v = self.villages.remove(vi);
            members.remove(vi);
            self.log("village", format!("{} est abandonné, ses ruines retournent à la nature.", v.name), v.x, v.y);
        }
        let n = self.villages.len();

        // Champs cultivés.
        for f in self.farmland.iter_mut() {
            *f = false;
        }
        for v in self.villages.iter() {
            if !tech::has(v.techs, 3) {
                continue;
            }
            let r = v.radius() as i32;
            let (w, h) = (self.terrain.width as i32, self.terrain.height as i32);
            for dy in -r..=r {
                for dx in -r..=r {
                    let (nx, ny) = (v.x as i32 + dx, v.y as i32 + dy);
                    if nx >= 0 && ny >= 0 && nx < w && ny < h && dx * dx + dy * dy <= r * r {
                        let i = (ny * w + nx) as usize;
                        if self.terrain.is_land(i) && self.capacity[i] > 0.05 {
                            self.farmland[i] = true;
                        }
                    }
                }
            }
        }

        for vi in 0..n {
            let m = members[vi].clone();
            let adults: Vec<usize> = m.iter().copied().filter(|&i| self.humans[i].is_adult()).collect();

            // --- Chef : le plus influent ------------------------------------
            let best = adults
                .iter()
                .copied()
                .max_by(|&a, &b| influence(&self.humans[a]).partial_cmp(&influence(&self.humans[b])).unwrap());
            let new_chief = best.map(|i| self.humans[i].id);
            if new_chief != self.villages[vi].chief {
                if let Some(ci) = best {
                    let h = &self.humans[ci];
                    let fam = self.family_names.get(&h.family).cloned().unwrap_or_default();
                    let txt = format!("{} {} devient chef de {}.", h.name, fam, self.villages[vi].name);
                    let (x, y) = (self.villages[vi].x, self.villages[vi].y);
                    self.villages[vi].chief = new_chief;
                    if self.villages[vi].population >= 120 {
                        self.log("chef", txt, x, y);
                    }
                } else {
                    self.villages[vi].chief = None;
                }
            }
            self.villages[vi].houses = (m.len() as u32).div_ceil(4).max(1);

            // --- Culture : dérive lente -------------------------------------
            if let Some(cid) = self.villages[vi].culture {
                if let Some(c) = self.cultures.iter_mut().find(|c| c.id == cid) {
                    let m = c.milieu;
                    c.drift(&mut self.rng, 0.01);
                    c.adapt(m, 0.01);
                }
            }

            // --- Savoirs ----------------------------------------------------
            let mut k = 0.0;
            for &i in &adults {
                k += self.humans[i].genome.get(genome::INTELLIGENCE);
            }
            let v = &self.villages[vi];
            let mult = 1.0 + if tech::has(v.techs, 8) { 0.5 } else { 0.0 } + if tech::has(v.techs, 15) { 0.5 } else { 0.0 } + if tech::has(v.techs, 24) { 1.0 } else { 0.0 };
            self.villages[vi].knowledge += k * 0.03 * mult;
            let famine = self.villages[vi].famine;
            let pop = m.len();
            let avail: Vec<usize> = tech::available(self.villages[vi].techs).collect();
            for t in avail {
                let tt = &TECHS[t];
                if self.villages[vi].knowledge < tt.knowledge || pop < tt.min_pop {
                    continue;
                }
                // Le besoin pousse à inventer : une famine favorise l'agriculture.
                let need = if t == 3 && famine > 0 { 3.0 } else { 1.0 };
                if self.rng.r#gen::<f32>() < 0.06 * need {
                    self.discover(vi, t, true);
                    break;
                }
            }
            self.villages[vi].famine = 0;

            // --- Religion : prophètes ---------------------------------------
            let piety = self.villages[vi]
                .culture
                .and_then(|c| self.cultures.iter().find(|x| x.id == c))
                .map(|c| c.values[PIETY])
                .unwrap_or(0.5);
            let prophet = adults
                .iter()
                .copied()
                .max_by(|&a, &b| self.humans[a].genome.get(genome::CHARISMA).partial_cmp(&self.humans[b].genome.get(genome::CHARISMA)).unwrap())
                .filter(|&i| self.humans[i].genome.get(genome::CHARISMA) > 0.6);
            let has_rel = self.villages[vi].religion.is_some();
            let chance = if has_rel { 0.004 } else { 0.03 * piety + if famine > 2 { 0.05 } else { 0.0 } };
            if pop >= 6 && prophet.is_some() && self.rng.r#gen::<f32>() < chance {
                self.found_religion(vi, prophet.unwrap(), None);
            }

            // --- Essaimage : un jeune couple part fonder un village ---------
            let cap = self.villages[vi].food_cap();
            let crowded = pop > 25 && (self.villages[vi].food < cap * 0.25 || pop > 45);
            if crowded && self.rng.r#gen::<f32>() < 0.6 {
                self.split_village(vi, &m);
            }
        }

        // --- Diffusion des religions et des savoirs entre voisins -------------
        for vi in 0..n {
            let (x, y, rel, techs) = (self.villages[vi].x, self.villages[vi].y, self.villages[vi].religion, self.villages[vi].techs);
            for vj in 0..n {
                if vi == vj {
                    continue;
                }
                let d = ((self.villages[vj].x - x).powi(2) + (self.villages[vj].y - y).powi(2)).sqrt();
                if d > 45.0 {
                    continue;
                }
                let openness = self.villages[vj]
                    .culture
                    .and_then(|c| self.cultures.iter().find(|x| x.id == c))
                    .map(|c| c.values[OPENNESS])
                    .unwrap_or(0.5);
                // Savoirs : le contact transmet une technologie inconnue.
                let missing = techs & !self.villages[vj].techs;
                if missing != 0 && self.rng.r#gen::<f32>() < 0.08 + 0.12 * openness {
                    let options: Vec<usize> = (0..TECHS.len())
                        .filter(|&t| tech::has(missing, t) && TECHS[t].prereqs.iter().all(|&p| tech::has(self.villages[vj].techs, p)))
                        .collect();
                    if !options.is_empty() {
                        let t = options[self.rng.gen_range(0..options.len())];
                        self.discover(vj, t, false);
                    }
                }
                // Religion : prédication.
                if let Some(r) = rel {
                    if self.villages[vj].religion != Some(r) {
                        let pros = self.religions.iter().find(|x| x.id == r).map(|x| x.has(Dogma::Proselyte)).unwrap_or(false);
                        let p = 0.02 + if pros { 0.08 } else { 0.0 } + 0.05 * openness - if self.villages[vj].religion.is_some() { 0.02 } else { 0.0 };
                        if self.rng.r#gen::<f32>() < p {
                            self.convert_village(vj, r);
                        }
                    }
                }
            }
        }

        // --- Schismes ----------------------------------------------------------
        for vi in 0..n {
            let Some(r) = self.villages[vi].religion else { continue };
            let Some(rel) = self.religions.iter().find(|x| x.id == r).cloned() else { continue };
            let origin = self.villages.iter().find(|v| v.id == rel.origin_village).map(|v| (v.x, v.y));
            let far = origin.map(|(ox, oy)| ((ox - self.villages[vi].x).powi(2) + (oy - self.villages[vi].y).powi(2)).sqrt() > 70.0).unwrap_or(true);
            let chance = if far { 0.02 } else { 0.002 };
            if self.villages[vi].population >= 10 && self.rng.r#gen::<f32>() < chance {
                let adults: Vec<usize> = self
                    .humans
                    .iter()
                    .enumerate()
                    .filter(|(_, h)| h.village == Some(self.villages[vi].id) && h.is_adult())
                    .map(|(i, _)| i)
                    .collect();
                if let Some(&p) = adults.iter().max_by(|&&a, &&b| {
                    self.humans[a].genome.get(genome::CHARISMA).partial_cmp(&self.humans[b].genome.get(genome::CHARISMA)).unwrap()
                }) {
                    self.found_religion(vi, p, Some(rel));
                }
            }
        }

        // --- Fidèles -------------------------------------------------------------
        for r in self.religions.iter_mut() {
            r.followers = 0;
        }
        let rindex: HashMap<u32, usize> = self.religions.iter().enumerate().map(|(i, r)| (r.id, i)).collect();
        for h in self.humans.iter() {
            if let Some(&ri) = h.religion.and_then(|r| rindex.get(&r)) {
                self.religions[ri].followers += 1;
            }
        }
    }

    fn discover(&mut self, vi: usize, t: usize, invented: bool) {
        let before = tech::age_of(self.villages[vi].techs);
        self.villages[vi].techs |= 1u64 << t;
        let after = tech::age_of(self.villages[vi].techs);
        self.villages[vi].age = after as u8;
        let (x, y, name) = (self.villages[vi].x, self.villages[vi].y, self.villages[vi].name.clone());
        let first = !tech::has(self.world_techs, t);
        self.world_techs |= 1u64 << t;
        if first && invented && t > 0 {
            self.log("technologie", format!("Première mondiale : {} invente « {} ».", name, TECHS[t].name), x, y);
        }
        if after > before {
            let first_age = self.villages.iter().enumerate().all(|(j, v)| j == vi || (v.age as usize) < after);
            if first_age {
                self.log("âge", format!("{} entre la première dans l'{}.", name, tech::AGES[after].to_lowercase().replacen("âge", "Âge", 1)), x, y);
            }
        }
    }

    fn found_religion(&mut self, vi: usize, prophet: usize, parent: Option<Religion>) {
        let id = self.id();
        let lang = self.languages.iter().find(|l| l.id == self.villages[vi].language).cloned();
        let rname = lang.map(|l| l.word(&mut self.rng)).unwrap_or_else(|| "Foi".into());
        let fam = self.family_names.get(&self.humans[prophet].family).cloned().unwrap_or_default();
        let founder = format!("{} {}", self.humans[prophet].name, fam);
        let vid = self.villages[vi].id;
        let (x, y) = (self.villages[vi].x, self.villages[vi].y);
        let milieu = self.villages[vi]
            .culture
            .and_then(|c| self.cultures.iter().find(|x| x.id == c))
            .map(|c| c.milieu)
            .unwrap_or(society::Milieu::Forest);
        let rel = match &parent {
            Some(p) => p.schism(id, rname, founder.clone(), vid, self.tick, &mut self.rng),
            None => {
                let deity = society::deity_for(milieu, &mut self.rng);
                Religion::new(id, rname, deity, founder.clone(), vid, self.tick, &mut self.rng)
            }
        };
        let txt = match &parent {
            Some(p) => format!("Schisme à {} : {} rompt avec la foi {} et fonde {}.", self.villages[vi].name, founder, p.name, rel.describe()),
            None => format!("Le prophète {} fonde une religion à {} : {}.", founder, self.villages[vi].name, rel.describe()),
        };
        self.religions.push(rel);
        self.convert_village(vi, id);
        self.log("religion", txt, x, y);
    }

    fn convert_village(&mut self, vi: usize, r: u32) {
        let vid = self.villages[vi].id;
        let had = self.villages[vi].religion.is_some();
        self.villages[vi].religion = Some(r);
        for h in self.humans.iter_mut() {
            if h.village == Some(vid) {
                h.religion = Some(r);
            }
        }
        if had || self.villages[vi].population >= 15 {
            if let Some(rel) = self.religions.iter().find(|x| x.id == r) {
                let txt = format!("{} se convertit à {}.", self.villages[vi].name, rel.name);
                let (x, y) = (self.villages[vi].x, self.villages[vi].y);
                if rel.origin_village != vid {
                    self.log("religion", txt, x, y);
                }
            }
        }
    }

    fn split_village(&mut self, vi: usize, members: &[usize]) {
        let v = self.villages[vi].clone();
        // Un couple jeune et ses enfants partent.
        let Some(&leader) = members.iter().find(|&&i| {
            let h = &self.humans[i];
            !h.female && h.partner.is_some() && (17..35).contains(&h.years()) && v.chief != Some(h.id)
        }) else {
            return;
        };
        let lid = self.humans[leader].id;
        let pid = self.humans[leader].partner.unwrap();
        let mut group: Vec<usize> = members
            .iter()
            .copied()
            .filter(|&i| {
                let h = &self.humans[i];
                h.id == lid || h.id == pid || (h.is_child() && (h.father == Some(lid) || h.mother == Some(pid)))
            })
            .collect();
        // Quelques célibataires suivent le mouvement.
        for &i in members {
            if group.len() >= 14 {
                break;
            }
            let h = &self.humans[i];
            if h.partner.is_none() && h.is_adult() && h.years() < 30 && !group.contains(&i) && self.rng.r#gen::<f32>() < 0.3 {
                group.push(i);
            }
        }
        let mut best = None;
        let mut best_s = 0.4;
        for _ in 0..20 {
            let a = self.rng.gen_range(0.0..std::f32::consts::TAU);
            let d = self.rng.gen_range(16.0..40.0);
            let (cx, cy) = (v.x + a.cos() * d, v.y + a.sin() * d);
            if self.villages.iter().any(|o| (o.x - cx).abs() < 12.0 && (o.y - cy).abs() < 12.0) {
                continue;
            }
            let s = self.site_score(cx, cy);
            if s > best_s {
                best_s = s;
                best = Some((cx, cy));
            }
        }
        let Some((bx, by)) = best else { return };
        let bid = self.id();
        self.bands.insert(
            bid,
            Band {
                id: bid,
                x: bx,
                y: by,
                since: self.tick.saturating_sub(TICKS_PER_YEAR),
                language: v.language,
                culture: v.culture,
                religion: v.religion,
                parent_village: Some(v.id),
            },
        );
        for &i in &group {
            self.humans[i].village = None;
            self.humans[i].band = Some(bid);
        }
    }

    /// Un miracle ou une catastrophe frappe les esprits : les villages proches
    /// peuvent se mettre à vénérer la « Main d'en haut ».
    pub(super) fn miracle_witnessed(&mut self, x: f32, y: f32, fear: bool) {
        let near: Vec<usize> = self
            .villages
            .iter()
            .enumerate()
            .filter(|(_, v)| ((v.x - x).powi(2) + (v.y - y).powi(2)).sqrt() < 40.0)
            .map(|(i, _)| i)
            .collect();
        for vi in near {
            if let Some(c) = self.villages[vi].culture.and_then(|c| self.cultures.iter_mut().find(|x| x.id == c)) {
                c.values[PIETY] = (c.values[PIETY] + 0.08).min(1.0);
            }
            if self.rng.r#gen::<f32>() < 0.35 {
                let adults: Vec<usize> = self
                    .humans
                    .iter()
                    .enumerate()
                    .filter(|(_, h)| h.village == Some(self.villages[vi].id) && h.is_adult())
                    .map(|(i, _)| i)
                    .collect();
                if let Some(&p) = adults.first() {
                    let id = self.id();
                    let lang = self.languages.iter().find(|l| l.id == self.villages[vi].language).cloned();
                    let name = lang.map(|l| l.word(&mut self.rng)).unwrap_or_else(|| "Foi".into());
                    let fam = self.family_names.get(&self.humans[p].family).cloned().unwrap_or_default();
                    let founder = format!("{} {}", self.humans[p].name, fam);
                    let mut r = Religion::new(id, name, Deity::Player, founder.clone(), self.villages[vi].id, self.tick, &mut self.rng);
                    if fear && !r.has(Dogma::Sacrificial) {
                        r.dogmas[0] = Dogma::Sacrificial;
                    }
                    let txt = format!(
                        "Témoin du {}, {} fonde à {} un culte : {}.",
                        if fear { "feu tombé du ciel" } else { "miracle" },
                        founder,
                        self.villages[vi].name,
                        r.describe()
                    );
                    let (vx, vy) = (self.villages[vi].x, self.villages[vi].y);
                    self.religions.push(r);
                    self.convert_village(vi, id);
                    self.log("religion", txt, vx, vy);
                    break;
                }
            }
        }
    }
}

fn influence(h: &super::Human) -> f32 {
    let g = &h.genome;
    let age = (h.years() as f32 / 45.0).min(1.0);
    g.get(genome::CHARISMA) * 2.0 + g.get(genome::INTELLIGENCE) + g.get(genome::STRENGTH) * 0.5 + age
}
