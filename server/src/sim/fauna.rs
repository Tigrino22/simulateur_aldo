//! Faune : chaque animal est simulé avec son génome. Manger rapporte de
//! l'énergie, bouger et se reproduire en coûtent. Les descendants mutent ;
//! quand un groupe s'éloigne assez du type d'origine, une espèce nouvelle naît.

use super::genome::{self, Genome};
use super::{MAX_ANIMALS, TICKS_PER_YEAR, World};
use rand::Rng;
use rand::seq::SliceRandom;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Animal {
    pub id: u32,
    pub species: u32,
    pub x: f32,
    pub y: f32,
    pub energy: f32,
    pub age: u32,
    pub genome: Genome,
    pub cooldown: u16,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Species {
    pub id: u32,
    pub name: String,
    /// Génome type de l'espèce à sa naissance.
    pub center: Genome,
    pub carnivore: bool,
    pub parent: Option<u32>,
    pub born: u64,
    pub extinct: Option<u64>,
    pub count: u32,
    pub peak: u32,
}

const ROOTS: &[&str] = &[
    "Vel", "Kor", "Ash", "Mira", "Tov", "Gral", "Sela", "Bru", "Oka", "Zin", "Pel", "Dra", "Lum", "Fen", "Ruk", "Ith",
    "Nar", "Quel", "Sto", "Har",
];
const HERB_SUFFIX: &[&str] = &["corne", "trotte", "brout", "pelage", "museau", "laine", "sabot"];
const CARN_SUFFIX: &[&str] = &["croc", "griffe", "rôdeur", "chasseur", "gueule", "ombre"];

impl World {
    pub(super) fn seed_fauna(&mut self) {
        for k in 0..6 {
            let carnivore = k >= 4;
            for _ in 0..40 {
                let i = self.rng.gen_range(0..self.capacity.len());
                if self.capacity[i] > 0.4 {
                    let (x, y) = ((i % self.terrain.width) as f32 + 0.5, (i / self.terrain.width) as f32 + 0.5);
                    let sp = self.new_species(carnivore, None, x, y);
                    let center = self.species.last().unwrap().center;
                    let count = if carnivore { 30 } else { 160 };
                    for _ in 0..count {
                        if let Some((ax, ay)) = self.pick_land_near(x, y, 12.0) {
                            let g = Genome::around(&center.0, 0.03, &mut self.rng);
                            self.add_animal(sp, ax, ay, g);
                        }
                    }
                    break;
                }
            }
        }
    }

    pub(super) fn new_species(&mut self, carnivore: bool, parent: Option<(u32, Genome)>, _x: f32, _y: f32) -> u32 {
        let id = self.id();
        let center = match parent {
            Some((_, g)) => g,
            None => {
                let mut base = [0.5f32; genome::G];
                for v in base.iter_mut() {
                    *v = self.rng.gen_range(0.2..0.8);
                }
                base[genome::DIET] = if carnivore { 0.8 } else { 0.15 };
                if carnivore {
                    base[genome::STRENGTH] = self.rng.gen_range(0.45..0.85);
                    base[genome::SPEED] = self.rng.gen_range(0.5..0.85);
                } else {
                    base[genome::FERTILITY] = self.rng.gen_range(0.5..0.85);
                }
                Genome(base)
            }
        };
        let root = ROOTS.choose(&mut self.rng).unwrap();
        let suffix = if carnivore { CARN_SUFFIX.choose(&mut self.rng).unwrap() } else { HERB_SUFFIX.choose(&mut self.rng).unwrap() };
        let mut name = format!("{}{}", root, suffix);
        if self.species.iter().any(|s| s.name == name) {
            name = format!("{} {}", name, ["des plaines", "des collines", "géant", "nain", "rayé", "pâle", "sombre", "agile"].choose(&mut self.rng).unwrap());
        }
        self.species.push(Species {
            id,
            name,
            center,
            carnivore,
            parent: parent.map(|p| p.0),
            born: self.tick,
            extinct: None,
            count: 0,
            peak: 0,
        });
        id
    }

    pub(super) fn add_animal(&mut self, species: u32, x: f32, y: f32, g: Genome) {
        let id = self.id();
        let age = self.rng.gen_range(0..TICKS_PER_YEAR as u32 * 2);
        self.animals.push(Animal { id, species, x, y, energy: 0.7, age, genome: g, cooldown: 0 });
    }

    pub(super) fn update_animals(&mut self) {
        let n = self.animals.len();
        let mut babies: Vec<Animal> = vec![];
        let cap_factor = (1.0 - n as f32 / MAX_ANIMALS as f32).max(0.0);
        let rate = self.options.mutation_rate;
        let mut near = std::mem::take(&mut self.scratch);
        // Densité-dépendance par espèce : aucune espèce ne peut tout envahir.
        let mut per_species: HashMap<u32, u32> = HashMap::new();
        for a in self.animals.iter() {
            *per_species.entry(a.species).or_default() += 1;
        }
        let species_cap = MAX_ANIMALS as f32 * 0.3;
        for i in 0..n {
            if self.animals[i].energy <= -1.0 {
                continue;
            }
            let a = &mut self.animals[i];
            a.age += 1;
            if a.cooldown > 0 {
                a.cooldown -= 1;
            }
            let g = a.genome;
            let size = g.get(genome::STRENGTH);
            let carn = g.get(genome::DIET) > 0.5;
            let lifespan = (2.0 + 13.0 * g.get(genome::LONGEVITY)) * TICKS_PER_YEAR as f32;
            if a.age as f32 > lifespan {
                a.energy = -2.0;
                continue;
            }
            let (px, py) = (a.x, a.y);
            let ti = self.tile(px, py);
            let temp = self.temperature_at(ti);
            let low = 4.0 - 26.0 * g.get(genome::COLD);
            let high = 28.0 + 16.0 * g.get(genome::HEAT);
            let stress = if temp < low { (low - temp) / 10.0 } else if temp > high { (temp - high) / 10.0 } else { 0.0 };
            let a = &mut self.animals[i];
            a.energy -= 0.004 + 0.005 * size + 0.003 * g.get(genome::SPEED) + 0.002 * g.get(genome::METABOLISM) + stress * 0.01;
            if a.energy <= 0.0 {
                a.energy = -2.0;
                continue;
            }
            let speed = 0.2 + 0.6 * g.get(genome::SPEED);
            let (mut tx, mut ty) = (a.x, a.y);
            if carn {
                // Chasse : la proie la plus proche, plus petite que soi.
                let (ax, ay, aen) = (a.x, a.y, a.energy);
                if aen < 0.7 {
                    self.agrid.near(ax, ay, 4.0, &mut near);
                    let mut target = None;
                    let mut best_d = 16.0;
                    for &j in near.iter() {
                        let j = j as usize;
                        if j == i || j >= n {
                            continue;
                        }
                        let p = &self.animals[j];
                        if p.energy <= -1.0 || p.genome.get(genome::DIET) > 0.5 || p.genome.get(genome::STRENGTH) > size * 1.3 + 0.1 {
                            continue;
                        }
                        let d = (p.x - ax).powi(2) + (p.y - ay).powi(2);
                        if d < best_d {
                            best_d = d;
                            target = Some(j);
                        }
                    }
                    if let Some(j) = target {
                        tx = self.animals[j].x;
                        ty = self.animals[j].y;
                        if best_d < 1.5 {
                            let p_speed = self.animals[j].genome.get(genome::SPEED);
                            let chance = 0.25 + 0.5 * (g.get(genome::SPEED) - p_speed) + 0.2 * (size - self.animals[j].genome.get(genome::STRENGTH));
                            if self.rng.r#gen::<f32>() < chance.clamp(0.05, 0.9) {
                                let meat = 0.35 + 0.5 * self.animals[j].genome.get(genome::STRENGTH);
                                self.animals[j].energy = -2.0;
                                self.animals[i].energy = (self.animals[i].energy + meat).min(1.0);
                            }
                        }
                    } else if size > 0.65 && aen < 0.35 {
                        // Grand prédateur affamé : un humain isolé peut être attaqué.
                        self.hgrid.near(ax, ay, 2.0, &mut near);
                        for &h in near.iter() {
                            let h = h as usize;
                            if h >= self.humans.len() {
                                continue;
                            }
                            let hu = &mut self.humans[h];
                            if (hu.x - ax).abs() < 1.2 && (hu.y - ay).abs() < 1.2 && hu.village.is_none() || (hu.is_child() && (hu.x - ax).abs() < 1.0 && (hu.y - ay).abs() < 1.0) {
                                if self.rng.r#gen::<f32>() < 0.03 * (1.5 - hu.genome.get(genome::STRENGTH)) {
                                    let sp = self.species.iter().find(|s| s.id == self.animals[i].species).map(|s| s.name.clone()).unwrap_or_default();
                                    hu.health = -10.0;
                                    hu.killed_by = Some(format!("dévoré par un {}", sp.to_lowercase()));
                                    self.animals[i].energy = 1.0;
                                }
                                break;
                            }
                        }
                    }
                }
            } else {
                // Herbivore : broute, puis va vers une tuile plus verte.
                let food = self.veg[ti];
                if food > 0.04 && a.energy < 0.95 {
                    let take = food.min(0.03 + 0.03 * size);
                    self.veg[ti] -= take;
                    a.energy = (a.energy + take * 2.0).min(1.0);
                }
                if food < 0.2 || self.rng.r#gen::<f32>() < 0.1 {
                    let mut best = (px, py, food);
                    let r = 3.0 + 3.0 * g.get(genome::INTELLIGENCE);
                    for _ in 0..3 {
                        let (cx, cy) = (px + self.rng.gen_range(-r..r), py + self.rng.gen_range(-r..r));
                        if self.is_land_at(cx, cy) {
                            let v = self.veg[self.tile(cx, cy)];
                            if v > best.2 {
                                best = (cx, cy, v);
                            }
                        }
                    }
                    tx = best.0;
                    ty = best.1;
                }
            }
            if tx == self.animals[i].x && ty == self.animals[i].y && self.rng.r#gen::<f32>() < 0.3 {
                tx += self.rng.gen_range(-2.0..2.0);
                ty += self.rng.gen_range(-2.0..2.0);
            }
            let a = &self.animals[i];
            let (dx, dy) = (tx - a.x, ty - a.y);
            let d = (dx * dx + dy * dy).sqrt();
            if d > 0.05 {
                let step = d.min(speed);
                let (nx, ny) = (a.x + dx / d * step, a.y + dy / d * step);
                if self.is_land_at(nx, ny) {
                    let a = &mut self.animals[i];
                    a.x = nx;
                    a.y = ny;
                }
            }
            // Reproduction (asexuée simplifiée + mutation).
            let a = &self.animals[i];
            if a.energy > 0.75 && a.age > TICKS_PER_YEAR as u32 && a.cooldown == 0 {
                let sp_factor = (1.0 - per_species.get(&a.species).copied().unwrap_or(0) as f32 / species_cap).max(0.0);
                let p = 0.03 * (0.3 + g.get(genome::FERTILITY)) * cap_factor * sp_factor * if carn { 0.5 } else { 1.0 };
                if self.rng.r#gen::<f32>() < p {
                    let mut cg = a.genome;
                    cg.mutate(rate * 1.5, &mut self.rng);
                    let (sp, ax, ay) = (a.species, a.x, a.y);
                    let id = self.next_id;
                    self.next_id += 1;
                    babies.push(Animal { id, species: sp, x: ax, y: ay, energy: 0.45, age: 0, genome: cg, cooldown: 0 });
                    let a = &mut self.animals[i];
                    a.energy -= 0.35;
                    a.cooldown = 20;
                }
            }
        }
        self.scratch = near;
        self.animals.retain(|a| a.energy > -1.0);
        self.animals.extend(babies);
    }

    /// Spéciation et extinctions, une fois par an.
    pub(super) fn update_species(&mut self) {
        let sindex: HashMap<u32, usize> = self.species.iter().enumerate().map(|(i, s)| (s.id, i)).collect();
        let mut members: Vec<Vec<usize>> = vec![vec![]; self.species.len()];
        for (i, a) in self.animals.iter().enumerate() {
            if let Some(&si) = sindex.get(&a.species) {
                members[si].push(i);
            }
        }
        let ns = self.species.len();
        let mut splits = 0;
        for si in 0..ns {
            let count = members[si].len() as u32;
            let s = &mut self.species[si];
            s.count = count;
            s.peak = s.peak.max(count);
            if count == 0 && s.extinct.is_none() {
                s.extinct = Some(self.tick);
                let txt = format!("Extinction : les {} ont disparu.", s.name);
                self.log("extinction", txt, 0.0, 0.0);
                continue;
            }
            if count < 12 || splits >= 1 || self.tick - self.species[si].born < 80 * TICKS_PER_YEAR {
                continue;
            }
            // Individus qui ont trop divergé du type de l'espèce.
            let center = self.species[si].center;
            let divergent: Vec<usize> = members[si].iter().copied().filter(|&i| self.animals[i].genome.distance(&center) > 0.2).collect();
            if divergent.len() >= 10 && divergent.len() * 3 >= members[si].len() {
                splits += 1;
                let mut mean = [0.0f32; genome::G];
                for &i in &divergent {
                    for k in 0..genome::G {
                        mean[k] += self.animals[i].genome.0[k];
                    }
                }
                for v in mean.iter_mut() {
                    *v /= divergent.len() as f32;
                }
                let ng = Genome(mean);
                if ng.distance(&center) < 0.1 {
                    continue;
                }
                let carn = mean[genome::DIET] > 0.5;
                let parent_id = self.species[si].id;
                let parent_name = self.species[si].name.clone();
                let (x, y) = (self.animals[divergent[0]].x, self.animals[divergent[0]].y);
                let nid = self.new_species(carn, Some((parent_id, ng)), x, y);
                for &i in &divergent {
                    if self.animals[i].genome.distance(&ng) < self.animals[i].genome.distance(&center) {
                        self.animals[i].species = nid;
                    }
                }
                let nname = self.species.last().unwrap().name.clone();
                let diff = describe_diff(&center, &ng);
                self.log("espèce", format!("Spéciation : les {} descendent des {} ({}).", nname, parent_name, diff), x, y);
            }
        }
    }
}

fn describe_diff(a: &Genome, b: &Genome) -> String {
    let mut best = (0usize, 0.0f32);
    for k in 0..genome::G {
        let d = b.0[k] - a.0[k];
        if d.abs() > best.1.abs() {
            best = (k, d);
        }
    }
    let k = best.0;
    if k == genome::DIET {
        return if best.1 > 0.0 { "devenus carnivores".into() } else { "devenus herbivores".into() };
    }
    format!("{} {}", genome::GENE_NAMES[k].to_lowercase(), if best.1 > 0.0 { "en hausse" } else { "en baisse" })
}
