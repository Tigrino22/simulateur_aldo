//! Les humains : besoins, déplacements, couples, naissances avec héritage
//! génétique et mutations, mort. Les groupes nomades (« bandes ») cherchent
//! un bon endroit et finissent par y fonder un village.

use super::genome::{self, Genome};
use super::language::Language;
use super::society::{Dogma, PATRILINEAL};
use super::tech;
use super::{MAX_HUMANS, TICKS_PER_YEAR, World};
use rand::Rng;
use rand_distr::{Distribution, Normal};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Action {
    Idle,
    Eating,
    Foraging,
    Gathering,
    Hunting,
    Walking,
    Courting,
    Playing,
}

impl Action {
    pub fn label(self) -> &'static str {
        match self {
            Action::Idle => "se repose",
            Action::Eating => "mange",
            Action::Foraging => "cherche de la nourriture",
            Action::Gathering => "récolte pour le village",
            Action::Hunting => "chasse",
            Action::Walking => "marche",
            Action::Courting => "rejoint son conjoint",
            Action::Playing => "joue",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Pregnancy {
    pub left: u16,
    pub father: u32,
    pub father_genome: Genome,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Human {
    pub id: u32,
    pub name: String,
    pub family: u32,
    pub female: bool,
    pub age: u32,
    pub lifespan: u32,
    pub x: f32,
    pub y: f32,
    pub tx: f32,
    pub ty: f32,
    pub energy: f32,
    pub health: f32,
    pub genome: Genome,
    pub partner: Option<u32>,
    pub mother: Option<u32>,
    pub father: Option<u32>,
    pub village: Option<u32>,
    pub band: Option<u32>,
    pub language: u32,
    pub religion: Option<u32>,
    pub pregnancy: Option<Pregnancy>,
    pub generation: u32,
    pub children: u16,
    pub cooldown: u16,
    pub action: Action,
    pub born: u64,
    pub killed_by: Option<String>,
}

impl Human {
    pub fn years(&self) -> u32 {
        self.age / TICKS_PER_YEAR as u32
    }
    pub fn is_adult(&self) -> bool {
        self.years() >= 15
    }
    pub fn is_child(&self) -> bool {
        self.years() < 12
    }
}

/// Un groupe nomade, avant (ou après) la vie en village.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Band {
    pub id: u32,
    pub x: f32,
    pub y: f32,
    pub since: u64,
    pub language: u32,
    pub culture: Option<u32>,
    pub religion: Option<u32>,
    pub parent_village: Option<u32>,
}

fn lifespan<R: Rng>(g: &Genome, rng: &mut R) -> u32 {
    let n = Normal::new(0.0, 6.0).unwrap();
    let years = (38.0 + 52.0 * g.get(genome::LONGEVITY) + n.sample(rng)).clamp(18.0, 120.0);
    (years * TICKS_PER_YEAR as f32) as u32
}

impl World {
    /// Pouvoir « Peupler » : un petit groupe d'humains apparaît avec une langue à lui.
    pub fn spawn_humans(&mut self, x: f32, y: f32, count: usize) -> usize {
        if !self.is_land_at(x, y) {
            return 0;
        }
        let lid = self.id();
        let lang = Language::random(lid, &mut self.rng);
        self.languages.push(lang.clone());
        let band_id = self.id();
        self.bands.insert(
            band_id,
            Band { id: band_id, x, y, since: self.tick, language: lid, culture: None, religion: None, parent_village: None },
        );
        // Base génétique du groupe : la pigmentation suit le soleil local.
        let ti = self.tile(x, y);
        let temp = self.terrain.temperature[ti];
        let mut base = [0.5f32; genome::G];
        base[genome::SKIN] = ((temp - 2.0) / 28.0).clamp(0.08, 0.95);
        base[genome::COLD] = ((14.0 - temp) / 30.0 + 0.45).clamp(0.2, 0.8);
        base[genome::HEAT] = ((temp - 14.0) / 30.0 + 0.45).clamp(0.2, 0.8);
        base[genome::HAIR] = self.rng.gen_range(0.1..0.9);
        let mut made = 0;
        for k in 0..count {
            let Some((hx, hy)) = self.pick_land_near(x, y, 2.5) else { continue };
            let g = Genome::around(&base, 0.08, &mut self.rng);
            let id = self.id();
            let fam = id;
            let surname = lang.word(&mut self.rng);
            self.family_names.insert(fam, surname);
            let years = self.rng.gen_range(16..30);
            let h = Human {
                id,
                name: lang.person_name(&mut self.rng),
                family: fam,
                female: k % 2 == 0,
                age: years * TICKS_PER_YEAR as u32,
                lifespan: lifespan(&g, &mut self.rng).max((years + 15) * TICKS_PER_YEAR as u32),
                x: hx,
                y: hy,
                tx: hx,
                ty: hy,
                energy: 0.8,
                health: 1.0,
                genome: g,
                partner: None,
                mother: None,
                father: None,
                village: None,
                band: Some(band_id),
                language: lid,
                religion: None,
                pregnancy: None,
                generation: 0,
                children: 0,
                cooldown: 0,
                action: Action::Idle,
                born: self.tick,
                killed_by: None,
            };
            self.humans.push(h);
            made += 1;
        }
        self.rebuild_index();
        self.log(
            "peuple",
            format!("{} humains apparaissent. Ils parlent une langue nouvelle : le {}.", made, lang.name.to_lowercase()),
            x,
            y,
        );
        made
    }

    pub(super) fn update_humans(&mut self) {
        let mut humans = std::mem::take(&mut self.humans);
        let n = humans.len();
        let mut dead: Vec<Option<String>> = vec![None; n];
        let mut births: Vec<Human> = vec![];
        let vindex: HashMap<u32, usize> = self.villages.iter().enumerate().map(|(i, v)| (v.id, i)).collect();
        let crowd_global = (1.0 - n as f32 / MAX_HUMANS as f32).max(0.0);
        let rate = self.options.mutation_rate;
        let mut near = std::mem::take(&mut self.scratch);

        for i in 0..n {
            // Mort violente marquée par un prédateur au tick précédent.
            if humans[i].health <= -5.0 {
                dead[i] = Some(humans[i].killed_by.clone().unwrap_or_else(|| "tué".into()));
                continue;
            }
            // Conjoint mort ?
            if let Some(p) = humans[i].partner {
                if !self.hindex.contains_key(&p) {
                    humans[i].partner = None;
                }
            }
            let partner_idx = humans[i].partner.and_then(|p| self.hindex.get(&p).copied()).filter(|&j| j < n && dead[j].is_none());
            let mother_idx = humans[i].mother.and_then(|p| self.hindex.get(&p).copied()).filter(|&j| j < n);
            let partner_pos = partner_idx.map(|j| (humans[j].x, humans[j].y));
            let mother_pos = mother_idx.map(|j| (humans[j].x, humans[j].y));
            let vi = humans[i].village.and_then(|v| vindex.get(&v).copied());

            let h = &mut humans[i];
            h.age += 1;
            if h.cooldown > 0 {
                h.cooldown -= 1;
            }
            if h.age >= h.lifespan {
                dead[i] = Some("de vieillesse".into());
                continue;
            }
            let g = h.genome;
            let ti = self.tile(h.x, h.y);
            let temp = self.temperature_at(ti);
            let child = h.is_child();

            // --- Métabolisme -------------------------------------------------
            let mut cost = 0.0045 + 0.0025 * g.get(genome::STRENGTH) + 0.0015 * g.get(genome::HEIGHT) + 0.001 * g.get(genome::INTELLIGENCE);
            if child {
                cost *= 0.6;
            }
            if h.pregnancy.is_some() {
                cost += 0.0015;
            }
            h.energy -= cost;

            // --- Climat ------------------------------------------------------
            let low = 6.0 - 22.0 * g.get(genome::COLD);
            let high = 27.0 + 14.0 * g.get(genome::HEAT);
            let mut stress = if temp < low {
                (low - temp) / 10.0
            } else if temp > high {
                (temp - high) / 10.0
            } else {
                0.0
            };
            if let Some(vi) = vi {
                stress *= if tech::has(self.villages[vi].techs, 0) { 0.25 } else { 0.4 };
            }
            h.health -= stress * 0.008 * (1.2 - 0.4 * g.get(genome::IMMUNITY));
            if h.energy <= 0.0 {
                h.energy = 0.0;
                h.health -= 0.03;
            } else if h.energy > 0.3 {
                h.health = (h.health + 0.004).min(1.0);
            }
            if self.rng.r#gen::<f32>() < 0.00012 * (1.3 - g.get(genome::IMMUNITY)) {
                dead[i] = Some("de maladie".into());
                continue;
            }
            if h.health <= 0.0 {
                dead[i] = Some(if h.energy <= 0.0 { "de faim".into() } else if temp < low { "de froid".into() } else { "de chaleur".into() });
                if h.energy <= 0.0 {
                    self.deaths_famine_year += 1;
                    if let Some(vi) = vi {
                        self.villages[vi].famine += 1;
                    }
                }
                continue;
            }

            // --- Grossesse ---------------------------------------------------
            let mut birth = None;
            if let Some(p) = h.pregnancy.as_mut() {
                if p.left == 0 {
                    birth = h.pregnancy.take();
                } else {
                    p.left -= 1;
                }
            }

            // --- Décision ----------------------------------------------------
            let speed = 0.22 + 0.32 * g.get(genome::SPEED);
            let hungry = h.energy < 0.55;
            let mut ate = false;
            if hungry {
                let tile_food = self.veg[ti];
                if tile_food > 0.06 {
                    let take = tile_food.min(0.07);
                    self.veg[ti] -= take;
                    h.energy = (h.energy + take * 2.2).min(1.0);
                    ate = true;
                } else if let Some(vi) = vi {
                    let v = &mut self.villages[vi];
                    if v.food > 0.15 {
                        let take = v.food.min(0.18);
                        v.food -= take;
                        h.energy = (h.energy + take).min(1.0);
                        ate = true;
                    }
                }
                if ate {
                    h.action = Action::Eating;
                }
            }

            if child {
                // Les enfants suivent leur mère (ou restent au village).
                h.action = if ate { Action::Eating } else { Action::Playing };
                if let Some((mx, my)) = mother_pos {
                    h.tx = mx + self.rng.gen_range(-1.2..1.2);
                    h.ty = my + self.rng.gen_range(-1.2..1.2);
                } else if let Some(vi) = vi {
                    let v = &self.villages[vi];
                    h.tx = v.x + self.rng.gen_range(-2.0..2.0);
                    h.ty = v.y + self.rng.gen_range(-2.0..2.0);
                }
            } else if hungry && !ate {
                // Chasse si un herbivore est à portée.
                let mut hunted = false;
                let hunt_skill = 0.15 + 0.25 * g.get(genome::STRENGTH) + if vi.map(|v| tech::has(self.villages[v].techs, 2)).unwrap_or(false) { 0.2 } else { 0.0 };
                self.agrid.near(h.x, h.y, 3.0, &mut near);
                for &a in near.iter() {
                    let an = &mut self.animals[a as usize];
                    if an.energy <= -1.0 || an.genome.get(genome::DIET) > 0.5 {
                        continue;
                    }
                    if (an.x - h.x).abs() > 3.0 || (an.y - h.y).abs() > 3.0 {
                        continue;
                    }
                    h.action = Action::Hunting;
                    h.tx = an.x;
                    h.ty = an.y;
                    if self.rng.r#gen::<f32>() < hunt_skill * 0.4 {
                        let meat = 0.4 + an.genome.get(genome::STRENGTH) * 0.8;
                        an.energy = -2.0;
                        h.energy = (h.energy + 0.5).min(1.0);
                        if let Some(vi) = vi {
                            let v = &mut self.villages[vi];
                            v.food = (v.food + meat).min(v.food_cap());
                        }
                    }
                    hunted = true;
                    break;
                }
                if !hunted {
                    // Cherche la tuile la plus riche dans son rayon de perception.
                    let r = 4.0 + 8.0 * g.get(genome::INTELLIGENCE);
                    let mut best = (h.x, h.y, -1.0f32);
                    for _ in 0..6 {
                        let (cx, cy) = (h.x + self.rng.gen_range(-r..r), h.y + self.rng.gen_range(-r..r));
                        if !self.is_land_at(cx, cy) {
                            continue;
                        }
                        let v = self.veg[self.tile(cx, cy)];
                        if v > best.2 {
                            best = (cx, cy, v);
                        }
                    }
                    if best.2 > 0.0 {
                        h.tx = best.0;
                        h.ty = best.1;
                    }
                    h.action = Action::Foraging;
                }
            } else if !ate {
                // Rejoindre son conjoint s'il est loin.
                let far_partner = partner_pos.filter(|&(px, py)| (px - h.x).abs() + (py - h.y).abs() > 8.0);
                if let Some((px, py)) = far_partner {
                    h.tx = px;
                    h.ty = py;
                    h.action = Action::Courting;
                } else if let Some(vi) = vi {
                    // Travail pour le village : cueillette et stockage.
                    let tile_food = self.veg[ti];
                    let v = &mut self.villages[vi];
                    if tile_food > 0.12 && v.food < v.food_cap() && (h.tx - h.x).abs() + (h.ty - h.y).abs() < 0.5 {
                        let k = if tech::has(v.techs, 3) { 1.6 } else { 1.0 };
                        let take = tile_food.min(0.05 * (1.0 + 0.5 * g.get(genome::STRENGTH)));
                        self.veg[ti] -= take;
                        v.food = (v.food + take * 1.4 * k).min(v.food_cap());
                        h.action = Action::Gathering;
                    } else if (h.tx - h.x).abs() + (h.ty - h.y).abs() < 0.5 || self.rng.r#gen::<f32>() < 0.05 {
                        let r = v.radius();
                        let (vx, vy) = (v.x, v.y);
                        let mut best = (vx, vy, -1.0f32);
                        for _ in 0..4 {
                            let (cx, cy) = (vx + self.rng.gen_range(-r..r), vy + self.rng.gen_range(-r..r));
                            if !self.is_land_at(cx, cy) {
                                continue;
                            }
                            let val = self.veg[self.tile(cx, cy)];
                            if val > best.2 {
                                best = (cx, cy, val);
                            }
                        }
                        h.tx = best.0;
                        h.ty = best.1;
                        h.action = Action::Walking;
                    }
                } else if let Some(b) = h.band.and_then(|b| self.bands.get(&b)) {
                    if (h.tx - h.x).abs() + (h.ty - h.y).abs() < 0.5 || self.rng.r#gen::<f32>() < 0.04 {
                        h.tx = b.x + self.rng.gen_range(-4.0..4.0);
                        h.ty = b.y + self.rng.gen_range(-4.0..4.0);
                        h.action = Action::Walking;
                    }
                } else {
                    // Isolé : erre, et rejoint le premier village croisé.
                    if (h.tx - h.x).abs() + (h.ty - h.y).abs() < 0.5 {
                        h.tx = h.x + self.rng.gen_range(-6.0..6.0);
                        h.ty = h.y + self.rng.gen_range(-6.0..6.0);
                    }
                    h.action = Action::Walking;
                    if let Some(v) = self.villages.iter().find(|v| (v.x - h.x).abs() < 14.0 && (v.y - h.y).abs() < 14.0) {
                        h.village = Some(v.id);
                        h.religion = h.religion.or(v.religion);
                    }
                }
            }

            // --- Déplacement -------------------------------------------------
            let (dx, dy) = (h.tx - h.x, h.ty - h.y);
            let dist = (dx * dx + dy * dy).sqrt();
            if dist > 0.05 {
                let step = dist.min(speed);
                let (nx, ny) = (h.x + dx / dist * step, h.y + dy / dist * step);
                if self.is_land_at(nx, ny) {
                    h.x = nx;
                    h.y = ny;
                } else {
                    h.tx = h.x + self.rng.gen_range(-3.0..3.0);
                    h.ty = h.y + self.rng.gen_range(-3.0..3.0);
                }
            }

            // --- Naissance ---------------------------------------------------
            if let Some(p) = birth {
                let mother_g = h.genome;
                let (mx, my, mid, mfam, mgen, mlang, mvil, mband, mrel) =
                    (h.x, h.y, h.id, h.family, h.generation, h.language, h.village, h.band, h.religion);
                h.children += 1;
                h.cooldown = 30;
                let father_idx = self.hindex.get(&p.father).copied().filter(|&j| j < n);
                let (ffam, fgen) = father_idx.map(|j| (humans[j].family, humans[j].generation)).unwrap_or((mfam, mgen));
                if let Some(j) = father_idx {
                    humans[j].children += 1;
                }
                let twins = if self.rng.r#gen::<f32>() < 0.02 { 2 } else { 1 };
                for _ in 0..twins {
                    let (cg, jump) = Genome::child(&mother_g, &p.father_genome, rate, &mut self.rng);
                    if self.rng.r#gen::<f32>() < 0.05 * (1.2 - cg.get(genome::IMMUNITY)) {
                        continue; // mort à la naissance
                    }
                    let patri = mvil
                        .and_then(|v| vindex.get(&v))
                        .and_then(|&vi| self.villages[vi].culture)
                        .and_then(|c| self.cultures.iter().find(|cu| cu.id == c))
                        .map(|c| c.values[PATRILINEAL] >= 0.5)
                        .unwrap_or(true);
                    let lang = self.languages.iter().find(|l| l.id == mlang).cloned();
                    let name = lang.map(|l| l.person_name(&mut self.rng)).unwrap_or_else(|| "Sans-nom".into());
                    let id = self.next_id;
                    self.next_id += 1;
                    let gen_ = mgen.max(fgen) + 1;
                    self.max_generation = self.max_generation.max(gen_);
                    let ls = lifespan(&cg, &mut self.rng);
                    let child = Human {
                        id,
                        name,
                        family: if patri { ffam } else { mfam },
                        female: self.rng.gen_bool(0.5),
                        age: 0,
                        lifespan: ls,
                        x: mx,
                        y: my,
                        tx: mx,
                        ty: my,
                        energy: 0.7,
                        health: 1.0,
                        genome: cg,
                        partner: None,
                        mother: Some(mid),
                        father: Some(p.father),
                        village: mvil,
                        band: if mvil.is_some() { None } else { mband },
                        language: mlang,
                        religion: mrel,
                        pregnancy: None,
                        generation: gen_,
                        children: 0,
                        cooldown: 0,
                        action: Action::Idle,
                        born: self.tick,
                        killed_by: None,
                    };
                    if let Some(gi) = jump {
                        // Mutation rare et forte : on la raconte si elle crée un trait jamais vu.
                        for t in child.genome.human_traits() {
                            if !self.seen_traits.contains(t) {
                                self.seen_traits.insert(t.to_string());
                                let fam = self.family_names.get(&child.family).cloned().unwrap_or_default();
                                let txt = format!(
                                    "Mutation : {} {} naît avec un trait jamais vu ({}, gène « {} »).",
                                    child.name,
                                    fam,
                                    t,
                                    genome::GENE_NAMES[gi]
                                );
                                births.push(child.clone());
                                self.log("mutation", txt, mx, my);
                                break;
                            }
                        }
                        if births.last().map(|b| b.id) == Some(id) {
                            continue;
                        }
                    }
                    births.push(child);
                }
                continue;
            }

            // --- Couple et reproduction -------------------------------------
            let h = &humans[i];
            let years = h.years();
            if h.partner.is_none() && (16..55).contains(&years) && (self.tick + h.id as u64) % 4 == 0 {
                self.hgrid.near(h.x, h.y, 6.0, &mut near);
                let mut found = None;
                for &j in near.iter() {
                    let j = j as usize;
                    if j == i || j >= n || dead[j].is_some() {
                        continue;
                    }
                    let o = &humans[j];
                    if o.female == h.female || o.partner.is_some() || !(16..55).contains(&o.years()) {
                        continue;
                    }
                    if (o.x - h.x).abs() > 6.0 || (o.y - h.y).abs() > 6.0 {
                        continue;
                    }
                    // Pas de couple entre parents proches.
                    let kin = (h.mother.is_some() && h.mother == o.mother)
                        || (h.father.is_some() && h.father == o.father)
                        || h.mother == Some(o.id)
                        || h.father == Some(o.id)
                        || o.mother == Some(h.id)
                        || o.father == Some(h.id);
                    if kin {
                        continue;
                    }
                    let social = (h.genome.get(genome::SOCIAL) + o.genome.get(genome::SOCIAL)) * 0.5;
                    if self.rng.r#gen::<f32>() < 0.15 + 0.4 * social {
                        found = Some(j);
                        break;
                    }
                }
                if let Some(j) = found {
                    let (hid, oid) = (humans[i].id, humans[j].id);
                    humans[i].partner = Some(oid);
                    humans[j].partner = Some(hid);
                    // Résidence : la femme rejoint le village du mari (ou l'inverse en culture matrilinéaire).
                    let (man, woman) = if humans[i].female { (j, i) } else { (i, j) };
                    let culture_patri = humans[man]
                        .village
                        .or(humans[woman].village)
                        .and_then(|v| vindex.get(&v))
                        .and_then(|&vi| self.villages[vi].culture)
                        .and_then(|c| self.cultures.iter().find(|cu| cu.id == c))
                        .map(|c| c.values[PATRILINEAL] >= 0.5)
                        .unwrap_or(true);
                    let (host, guest) = if culture_patri { (man, woman) } else { (woman, man) };
                    let (host, guest) = if humans[host].village.is_none() && humans[guest].village.is_some() { (guest, host) } else { (host, guest) };
                    humans[guest].village = humans[host].village;
                    humans[guest].band = if humans[host].village.is_some() { None } else { humans[host].band };
                    if humans[guest].religion.is_none() {
                        humans[guest].religion = humans[host].religion;
                    }
                }
            } else if let (Some(pj), true) = (partner_idx, h.female) {
                let o = &humans[pj];
                let close = (o.x - h.x).abs() < 5.0 && (o.y - h.y).abs() < 5.0;
                if close && (16..46).contains(&years) && h.pregnancy.is_none() && h.cooldown == 0 && h.energy > 0.45 {
                    let fert = (h.genome.get(genome::FERTILITY) + o.genome.get(genome::FERTILITY)) * 0.5;
                    let mut crowd = crowd_global;
                    if let Some(vi) = vi {
                        let v = &self.villages[vi];
                        crowd *= (v.food / (v.population as f32 * 0.4 + 1.0)).clamp(0.15, 1.0);
                        if let Some(r) = v.religion.and_then(|r| self.religions.iter().find(|x| x.id == r)) {
                            if r.has(Dogma::Fertility) {
                                crowd *= 1.3;
                            }
                        }
                    } else {
                        crowd *= 0.7;
                    }
                    if self.rng.r#gen::<f32>() < 0.02 * (0.4 + fert) * crowd {
                        let fg = o.genome;
                        let fid = o.id;
                        humans[i].pregnancy = Some(Pregnancy { left: 36, father: fid, father_genome: fg });
                    }
                }
            }
        }

        // --- Morts ------------------------------------------------------------
        let mut chief_deaths = vec![];
        for (i, d) in dead.iter().enumerate() {
            if let Some(cause) = d {
                let h = &humans[i];
                if let Some(v) = h.village.and_then(|v| vindex.get(&v)).map(|&vi| &self.villages[vi]) {
                    if v.chief == Some(h.id) && v.population >= 150 {
                        chief_deaths.push((h.name.clone(), v.name.clone(), h.years(), cause.clone(), h.x, h.y));
                    }
                }
            }
        }
        let mut k = 0;
        humans.retain(|_| {
            let keep = dead[k].is_none();
            k += 1;
            keep
        });
        humans.extend(births);
        self.humans = humans;
        self.scratch = near;
        self.rebuild_index();
        for (name, vname, years, cause, x, y) in chief_deaths.into_iter().filter(|c| c.5 >= 0.0 && c.2 > 0) {
            self.log("mort", format!("{}, chef de {}, meurt {} à {} ans.", name, vname, cause, years), x, y);
        }
        // Population des villages.
        for v in self.villages.iter_mut() {
            v.population = 0;
        }
        let vindex: HashMap<u32, usize> = self.villages.iter().enumerate().map(|(i, v)| (v.id, i)).collect();
        for h in self.humans.iter() {
            if let Some(&vi) = h.village.and_then(|v| vindex.get(&v)) {
                self.villages[vi].population += 1;
            }
        }
    }
}
