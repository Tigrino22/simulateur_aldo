//! Cultures et religions. Une culture est un ensemble de valeurs qui se
//! transmet comme un génome (héritage + dérive) et s'adapte au milieu.
//! Une religion naît d'un événement marquant ou d'un prophète, a des dogmes
//! tirés au hasard, se propage et peut se diviser en schismes.

use super::worldgen::Biome;
use rand::Rng;
use rand::seq::SliceRandom;
use serde::{Deserialize, Serialize};

pub const VALUES: usize = 7;
pub const MARTIAL: usize = 0;
pub const OPENNESS: usize = 1;
pub const PIETY: usize = 2;
pub const TRADITION: usize = 3;
pub const COLLECTIVE: usize = 4;
pub const MOBILITY: usize = 5;
/// > 0.5 : filiation par le père, < 0.5 : par la mère.
pub const PATRILINEAL: usize = 6;

pub const VALUE_NAMES: [&str; VALUES] =
    ["Esprit guerrier", "Ouverture", "Piété", "Tradition", "Sens du collectif", "Nomadisme", "Filiation paternelle"];

/// Milieu de vie dominant d'un peuple, qui oriente son mode de vie
/// (comme les grandes familles de cultures humaines réelles).
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Milieu {
    River,
    Coast,
    Forest,
    Steppe,
    Desert,
    Mountain,
    Cold,
    Jungle,
}

impl Milieu {
    pub fn people(self) -> &'static str {
        match self {
            Milieu::River => "bâtisseurs des fleuves",
            Milieu::Coast => "peuple de la mer",
            Milieu::Forest => "peuple des forêts",
            Milieu::Steppe => "pasteurs des plaines",
            Milieu::Desert => "nomades du désert",
            Milieu::Mountain => "montagnards",
            Milieu::Cold => "peuple du grand froid",
            Milieu::Jungle => "gens de la jungle",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Culture {
    pub id: u32,
    pub name: String,
    pub values: [f32; VALUES],
    pub milieu: Milieu,
    pub parent: Option<u32>,
    pub founded: u64,
    pub hue: f32,
}

impl Culture {
    pub fn random<R: Rng>(id: u32, name: String, milieu: Milieu, tick: u64, rng: &mut R) -> Culture {
        let mut values = [0.5; VALUES];
        for v in values.iter_mut() {
            *v = rng.gen_range(0.2..0.8);
        }
        let mut c = Culture { id, name, values, milieu, parent: None, founded: tick, hue: rng.r#gen() };
        c.adapt(milieu, 0.3);
        c
    }

    /// Le milieu pousse les valeurs : les plaines et déserts favorisent le
    /// nomadisme, les côtes l'ouverture, les montagnes la tradition…
    pub fn adapt(&mut self, m: Milieu, k: f32) {
        let pull: &[(usize, f32)] = match m {
            Milieu::River => &[(COLLECTIVE, 0.75), (MOBILITY, 0.15), (TRADITION, 0.6)],
            Milieu::Coast => &[(OPENNESS, 0.8), (MOBILITY, 0.45)],
            Milieu::Forest => &[(PIETY, 0.65), (COLLECTIVE, 0.55)],
            Milieu::Steppe => &[(MOBILITY, 0.85), (MARTIAL, 0.7)],
            Milieu::Desert => &[(MOBILITY, 0.9), (PIETY, 0.7), (OPENNESS, 0.35)],
            Milieu::Mountain => &[(TRADITION, 0.85), (OPENNESS, 0.25), (MARTIAL, 0.6)],
            Milieu::Cold => &[(COLLECTIVE, 0.8), (TRADITION, 0.7)],
            Milieu::Jungle => &[(PIETY, 0.75), (OPENNESS, 0.35)],
        };
        for &(i, target) in pull {
            self.values[i] += (target - self.values[i]) * k;
        }
        self.milieu = m;
    }

    pub fn drift<R: Rng>(&mut self, rng: &mut R, amount: f32) {
        for v in self.values.iter_mut() {
            *v = (*v + rng.gen_range(-amount..amount)).clamp(0.0, 1.0);
        }
    }

    pub fn derive<R: Rng>(&self, id: u32, name: String, tick: u64, rng: &mut R) -> Culture {
        let mut c = self.clone();
        c.id = id;
        c.name = name;
        c.parent = Some(self.id);
        c.founded = tick;
        c.hue = (self.hue + rng.gen_range(-0.08..0.08)).rem_euclid(1.0);
        c.drift(rng, 0.12);
        c
    }

    /// Description lisible : « Kelvar, pasteurs des plaines, guerriers et pieux ».
    pub fn describe(&self) -> String {
        let mut adj = vec![];
        let v = &self.values;
        if v[MARTIAL] > 0.68 {
            adj.push("guerriers");
        }
        if v[MARTIAL] < 0.25 {
            adj.push("pacifiques");
        }
        if v[OPENNESS] > 0.7 {
            adj.push("ouverts aux étrangers");
        }
        if v[OPENNESS] < 0.25 {
            adj.push("méfiants");
        }
        if v[PIETY] > 0.7 {
            adj.push("très pieux");
        }
        if v[TRADITION] > 0.75 {
            adj.push("attachés aux traditions");
        }
        if v[COLLECTIVE] > 0.72 {
            adj.push("solidaires");
        }
        if v[PATRILINEAL] < 0.35 {
            adj.push("matrilinéaires");
        }
        let mut s = format!("{}, {}", self.name, self.milieu.people());
        if !adj.is_empty() {
            s.push_str(", ");
            s.push_str(&adj.join(", "));
        }
        s
    }
}

pub fn milieu_from(biome: Biome, near_river: bool, near_sea: bool) -> Milieu {
    if near_river {
        return Milieu::River;
    }
    if near_sea {
        return Milieu::Coast;
    }
    match biome {
        Biome::Desert => Milieu::Desert,
        Biome::Savanna | Biome::Grassland => Milieu::Steppe,
        Biome::Mountain | Biome::Snow => Milieu::Mountain,
        Biome::Tundra | Biome::Taiga => Milieu::Cold,
        Biome::Jungle | Biome::Swamp => Milieu::Jungle,
        _ => Milieu::Forest,
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Deity {
    Sky,
    Sun,
    Earth,
    Sea,
    Ancestors,
    River,
    Moon,
    Fire,
    Player,
}

impl Deity {
    pub fn label(self) -> &'static str {
        match self {
            Deity::Sky => "le Ciel",
            Deity::Sun => "le Soleil",
            Deity::Earth => "la Terre mère",
            Deity::Sea => "l'Océan",
            Deity::Ancestors => "les Ancêtres",
            Deity::River => "le Fleuve",
            Deity::Moon => "la Lune",
            Deity::Fire => "le Feu",
            Deity::Player => "la Main d'en haut",
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Dogma {
    Pacifist,
    Warrior,
    Ascetic,
    Sacrificial,
    Proselyte,
    Fertility,
    Nature,
    Ancestors,
}

impl Dogma {
    pub const ALL: [Dogma; 8] = [
        Dogma::Pacifist,
        Dogma::Warrior,
        Dogma::Ascetic,
        Dogma::Sacrificial,
        Dogma::Proselyte,
        Dogma::Fertility,
        Dogma::Nature,
        Dogma::Ancestors,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Dogma::Pacifist => "pacifiste",
            Dogma::Warrior => "guerrière",
            Dogma::Ascetic => "ascète",
            Dogma::Sacrificial => "sacrificielle",
            Dogma::Proselyte => "prosélyte",
            Dogma::Fertility => "culte de la fécondité",
            Dogma::Nature => "respect de la nature",
            Dogma::Ancestors => "culte des ancêtres",
        }
    }
    fn opposite(self) -> Option<Dogma> {
        match self {
            Dogma::Pacifist => Some(Dogma::Warrior),
            Dogma::Warrior => Some(Dogma::Pacifist),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Religion {
    pub id: u32,
    pub name: String,
    pub deity: Deity,
    pub dogmas: Vec<Dogma>,
    pub founder: String,
    pub origin_village: u32,
    pub founded: u64,
    pub parent: Option<u32>,
    pub hue: f32,
    pub followers: u32,
}

impl Religion {
    pub fn new<R: Rng>(
        id: u32,
        name: String,
        deity: Deity,
        founder: String,
        village: u32,
        tick: u64,
        rng: &mut R,
    ) -> Religion {
        let mut dogmas = vec![];
        let n = rng.gen_range(1..=3);
        while dogmas.len() < n {
            let d = *Dogma::ALL.choose(rng).unwrap();
            if !dogmas.contains(&d) && !d.opposite().map(|o| dogmas.contains(&o)).unwrap_or(false) {
                dogmas.push(d);
            }
        }
        Religion { id, name, deity, dogmas, founder, origin_village: village, founded: tick, parent: None, hue: rng.r#gen(), followers: 0 }
    }

    pub fn has(&self, d: Dogma) -> bool {
        self.dogmas.contains(&d)
    }

    pub fn describe(&self) -> String {
        format!("{} — {}", self.name, self.summary())
    }

    pub fn summary(&self) -> String {
        let d: Vec<&str> = self.dogmas.iter().map(|d| d.label()).collect();
        format!("vénère {} ; {}", self.deity.label(), d.join(", "))
    }

    /// Schisme : une branche garde le dieu mais change un dogme.
    pub fn schism<R: Rng>(&self, id: u32, name: String, founder: String, village: u32, tick: u64, rng: &mut R) -> Religion {
        let mut r = self.clone();
        r.id = id;
        r.name = name;
        r.founder = founder;
        r.origin_village = village;
        r.founded = tick;
        r.parent = Some(self.id);
        r.followers = 0;
        r.hue = (self.hue + rng.gen_range(0.1..0.3)).rem_euclid(1.0);
        let i = rng.gen_range(0..r.dogmas.len());
        let mut d = *Dogma::ALL.choose(rng).unwrap();
        let mut tries = 0;
        while (r.dogmas.contains(&d) || d.opposite().map(|o| r.dogmas.contains(&o) && r.dogmas[i] != o).unwrap_or(false)) && tries < 10 {
            d = *Dogma::ALL.choose(rng).unwrap();
            tries += 1;
        }
        r.dogmas[i] = d;
        r
    }
}

pub fn deity_for(milieu: Milieu, rng: &mut impl Rng) -> Deity {
    let opts: &[Deity] = match milieu {
        Milieu::River => &[Deity::River, Deity::Sun, Deity::Earth],
        Milieu::Coast => &[Deity::Sea, Deity::Moon, Deity::Sky],
        Milieu::Forest => &[Deity::Earth, Deity::Ancestors, Deity::Moon],
        Milieu::Steppe => &[Deity::Sky, Deity::Sun, Deity::Ancestors],
        Milieu::Desert => &[Deity::Sun, Deity::Sky, Deity::Moon],
        Milieu::Mountain => &[Deity::Sky, Deity::Fire, Deity::Ancestors],
        Milieu::Cold => &[Deity::Moon, Deity::Fire, Deity::Ancestors],
        Milieu::Jungle => &[Deity::Earth, Deity::Ancestors, Deity::Sun],
    };
    *opts.choose(rng).unwrap()
}
