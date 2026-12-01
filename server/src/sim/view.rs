//! Ce que voit le client : un paquet binaire compact pour les positions,
//! du JSON pour le reste (villages, chronique, statistiques, inspection).

use super::genome::{self, GENE_NAMES};
use super::society::VALUE_NAMES;
use super::tech;
use super::{TICKS_PER_YEAR, World};
use serde_json::{Value, json};

impl World {
    /// Carte : [largeur u16][hauteur u16][niveau de la mer u8] puis, par tuile,
    /// altitude u8, biome u8, rivière u8, température u8.
    pub fn map_bytes(&self) -> Vec<u8> {
        let t = &self.terrain;
        let n = t.width * t.height;
        let mut out = Vec::with_capacity(5 + n * 4);
        out.extend_from_slice(&(t.width as u16).to_le_bytes());
        out.extend_from_slice(&(t.height as u16).to_le_bytes());
        out.push((t.sea_level * 255.0) as u8);
        for i in 0..n {
            out.push((t.elevation[i].clamp(0.0, 1.0) * 255.0) as u8);
        }
        out.extend_from_slice(&t.biome);
        for i in 0..n {
            out.push((t.river[i] * 40.0).clamp(0.0, 255.0) as u8);
        }
        for i in 0..n {
            out.push(((t.temperature[i] + 40.0) * 3.0).clamp(0.0, 255.0) as u8);
        }
        out
    }

    /// Végétation (u8 par tuile) et champs cultivés (bit de poids fort).
    pub fn veg_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.veg.len() + 1);
        out.push(3u8);
        for (i, v) in self.veg.iter().enumerate() {
            let b = ((v / 1.3).clamp(0.0, 1.0) * 127.0) as u8;
            out.push(if self.farmland[i] { b | 0x80 } else { b });
        }
        out
    }

    /// Entités : type 1, tick u32, nb humains u32, nb animaux u32, puis
    /// humains (id u32, x u16, y u16, peau u8, drapeaux u8, cheveux u8,
    /// teinte des habits u8 (255 = nomade), village u16)
    /// et animaux (id u32, x u16, y u16, espèce u16, couleur u8, taille u8).
    pub fn entities_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(13 + (self.humans.len() + self.animals.len()) * 14);
        out.push(1u8);
        out.extend_from_slice(&(self.tick as u32).to_le_bytes());
        out.extend_from_slice(&(self.humans.len() as u32).to_le_bytes());
        out.extend_from_slice(&(self.animals.len() as u32).to_le_bytes());
        let chiefs: std::collections::HashSet<u32> = self.villages.iter().filter_map(|v| v.chief).collect();
        let vindex: std::collections::HashMap<u32, u16> =
            self.villages.iter().enumerate().map(|(i, v)| (v.id, i as u16)).collect();
        // Les habits prennent la couleur de la culture du village.
        let chue: std::collections::HashMap<u32, f32> = self.cultures.iter().map(|c| (c.id, c.hue)).collect();
        let cloth: std::collections::HashMap<u32, u8> = self
            .villages
            .iter()
            .map(|v| (v.id, v.culture.and_then(|c| chue.get(&c)).map(|h| (h * 254.0) as u8).unwrap_or(255)))
            .collect();
        for h in &self.humans {
            out.extend_from_slice(&h.id.to_le_bytes());
            out.extend_from_slice(&((h.x * 32.0) as u16).to_le_bytes());
            out.extend_from_slice(&((h.y * 32.0) as u16).to_le_bytes());
            out.push((h.genome.get(genome::SKIN) * 255.0) as u8);
            let mut f = 0u8;
            if h.female {
                f |= 1;
            }
            if h.is_child() {
                f |= 2;
            }
            if h.pregnancy.is_some() {
                f |= 4;
            }
            if chiefs.contains(&h.id) {
                f |= 8;
            }
            if !h.genome.human_traits().is_empty() {
                f |= 16;
            }
            if h.years() >= 55 {
                f |= 32;
            }
            out.push(f);
            out.push((h.genome.get(genome::HAIR) * 255.0) as u8);
            out.push(h.village.and_then(|v| cloth.get(&v).copied()).unwrap_or(255));
            let v = h.village.and_then(|v| vindex.get(&v).copied()).unwrap_or(u16::MAX);
            out.extend_from_slice(&v.to_le_bytes());
        }
        let sindex: std::collections::HashMap<u32, u16> =
            self.species.iter().enumerate().map(|(i, s)| (s.id, i as u16)).collect();
        for a in &self.animals {
            out.extend_from_slice(&a.id.to_le_bytes());
            out.extend_from_slice(&((a.x * 32.0) as u16).to_le_bytes());
            out.extend_from_slice(&((a.y * 32.0) as u16).to_le_bytes());
            out.extend_from_slice(&sindex.get(&a.species).copied().unwrap_or(0).to_le_bytes());
            out.push((a.genome.get(genome::SKIN) * 255.0) as u8);
            let mut size = (a.genome.get(genome::STRENGTH) * 127.0) as u8;
            if a.genome.get(genome::DIET) > 0.5 {
                size |= 0x80;
            }
            out.push(size);
        }
        out
    }

    fn culture_json(&self, id: Option<u32>) -> Value {
        match id.and_then(|c| self.cultures.iter().find(|x| x.id == c)) {
            Some(c) => json!({
                "id": c.id, "name": c.name, "description": c.describe(), "hue": c.hue,
                "values": c.values.iter().zip(VALUE_NAMES.iter()).map(|(v, n)| json!({"name": n, "value": v})).collect::<Vec<_>>(),
            }),
            None => Value::Null,
        }
    }

    fn religion_json(&self, id: Option<u32>) -> Value {
        match id.and_then(|r| self.religions.iter().find(|x| x.id == r)) {
            Some(r) => json!({
                "id": r.id, "name": r.name, "description": r.describe(), "summary": r.summary(), "founder": r.founder,
                "deity": r.deity.label(), "dogmas": r.dogmas.iter().map(|d| d.label()).collect::<Vec<_>>(),
                "followers": r.followers, "hue": r.hue,
                "parent": r.parent.and_then(|p| self.religions.iter().find(|x| x.id == p)).map(|p| p.name.clone()),
                "foundedYear": r.founded / TICKS_PER_YEAR,
            }),
            None => Value::Null,
        }
    }

    /// Résumé envoyé chaque seconde.
    pub fn meta_json(&self, since_event: u64, speed: f32) -> Value {
        let villages: Vec<Value> = self
            .villages
            .iter()
            .map(|v| {
                json!({
                    "id": v.id, "name": v.name, "x": v.x, "y": v.y, "pop": v.population, "food": v.food.round(),
                    "houses": v.houses, "hue": v.hue, "radius": v.radius(), "age": v.age,
                    "culture": v.culture, "religion": v.religion,
                })
            })
            .collect();
        let events: Vec<&super::Event> = self.events.iter().filter(|e| e.seq > since_event).collect();
        let species: Vec<Value> = self
            .species
            .iter()
            .filter(|s| s.extinct.is_none())
            .map(|s| json!({"id": s.id, "name": s.name, "count": s.count, "carnivore": s.carnivore, "hue": s.center.get(genome::SKIN)}))
            .collect();
        let religions: Vec<Value> = self
            .religions
            .iter()
            .filter(|r| r.followers > 0)
            .map(|r| json!({"id": r.id, "name": r.name, "followers": r.followers, "hue": r.hue, "deity": r.deity.label()}))
            .collect();
        let cultures: Vec<Value> = self
            .cultures
            .iter()
            .filter(|c| self.villages.iter().any(|v| v.culture == Some(c.id)))
            .map(|c| json!({"id": c.id, "name": c.name, "hue": c.hue, "description": c.describe()}))
            .collect();
        let max_age = self.villages.iter().map(|v| v.age).max().unwrap_or(0) as usize;
        json!({
            "type": "meta",
            "tick": self.tick,
            "year": self.year(),
            "season": self.season(),
            "speed": speed,
            "population": self.humans.len(),
            "animals": self.animals.len(),
            "generation": self.max_generation,
            "age": tech::AGES[max_age],
            "mapVersion": self.map_version,
            "villages": villages,
            "species": species,
            "religions": religions,
            "cultures": cultures,
            "languages": self.languages.len(),
            "events": events,
            "history": self.history.iter().rev().step_by(1).take(400).collect::<Vec<_>>(),
        })
    }

    pub fn inspect_human(&self, id: u32) -> Value {
        let Some(&i) = self.hindex.get(&id) else { return json!({"type": "human", "id": id, "missing": true}) };
        let h = &self.humans[i];
        let name_of = |o: Option<u32>| {
            o.and_then(|id| self.hindex.get(&id)).map(|&j| {
                let p = &self.humans[j];
                format!("{} {}", p.name, self.family_names.get(&p.family).cloned().unwrap_or_default())
            })
        };
        let village = h.village.and_then(|v| self.villages.iter().find(|x| x.id == v));
        let lang = self.languages.iter().find(|l| l.id == h.language);
        json!({
            "type": "human",
            "id": h.id,
            "name": h.name,
            "family": self.family_names.get(&h.family).cloned().unwrap_or_default(),
            "female": h.female,
            "age": h.years(),
            "generation": h.generation,
            "energy": h.energy,
            "health": h.health,
            "action": h.action.label(),
            "pregnant": h.pregnancy.is_some(),
            "children": h.children,
            "partner": name_of(h.partner),
            "mother": name_of(h.mother),
            "father": name_of(h.father),
            "village": village.map(|v| v.name.clone()),
            "villageId": village.map(|v| v.id),
            "nomad": h.village.is_none(),
            "language": lang.map(|l| l.name.clone()),
            "culture": self.culture_json(village.and_then(|v| v.culture)),
            "religion": self.religion_json(h.religion),
            "traits": h.genome.human_traits(),
            "genes": h.genome.0.iter().zip(GENE_NAMES.iter()).take(14).map(|(v, n)| json!({"name": n, "value": v})).collect::<Vec<_>>(),
            "x": h.x, "y": h.y,
        })
    }

    pub fn inspect_village(&self, id: u32) -> Value {
        let Some(v) = self.villages.iter().find(|x| x.id == id) else { return json!({"type": "village", "id": id, "missing": true}) };
        let mut families: std::collections::HashMap<u32, u32> = std::collections::HashMap::new();
        let mut kids = 0;
        for h in self.humans.iter().filter(|h| h.village == Some(id)) {
            *families.entry(h.family).or_default() += 1;
            if h.is_child() {
                kids += 1;
            }
        }
        let mut fams: Vec<(u32, u32)> = families.into_iter().collect();
        fams.sort_by(|a, b| b.1.cmp(&a.1));
        let lang = self.languages.iter().find(|l| l.id == v.language);
        let chief = v.chief.and_then(|c| self.hindex.get(&c)).map(|&j| {
            let p = &self.humans[j];
            json!({"id": p.id, "name": format!("{} {}", p.name, self.family_names.get(&p.family).cloned().unwrap_or_default()), "age": p.years()})
        });
        json!({
            "type": "village",
            "id": v.id,
            "name": v.name,
            "population": v.population,
            "children": kids,
            "food": v.food.round(),
            "foodCap": v.food_cap().round(),
            "foundedYear": v.founded / TICKS_PER_YEAR,
            "parent": v.parent.and_then(|p| self.villages.iter().find(|x| x.id == p)).map(|p| p.name.clone()),
            "chief": chief,
            "age": tech::AGES[v.age as usize],
            "techs": tech::names(v.techs),
            "knowledge": v.knowledge.round(),
            "language": lang.map(|l| json!({"name": l.name, "parent": l.parent.and_then(|p| self.languages.iter().find(|x| x.id == p)).map(|p| p.name.clone())})),
            "culture": self.culture_json(v.culture),
            "religion": self.religion_json(v.religion),
            "families": fams.iter().take(8).map(|(f, c)| json!({"name": self.family_names.get(f).cloned().unwrap_or_default(), "count": c})).collect::<Vec<_>>(),
            "x": v.x, "y": v.y,
        })
    }

    pub fn inspect_tile(&self, x: f32, y: f32) -> Value {
        let i = self.tile(x, y);
        let t = &self.terrain;
        json!({
            "type": "tile",
            "x": x.floor(), "y": y.floor(),
            "biome": t.biome_at(i).name(),
            "temperature": (self.temperature_at(i) * 10.0).round() / 10.0,
            "moisture": t.moisture[i],
            "altitude": ((t.elevation[i] - t.sea_level) * 4000.0).round(),
            "vegetation": self.veg[i],
            "river": t.river[i] > 0.0,
        })
    }
}
