//! Langues procédurales : un inventaire de sons et des règles de formation
//! des mots. Chaque peuple a sa langue, qui dérive lentement quand un groupe
//! se sépare : les noms des villages et des personnes en portent la trace.

use rand::Rng;
use rand::seq::SliceRandom;
use serde::{Deserialize, Serialize};

const ONSETS: &[&str] = &[
    "b", "d", "g", "k", "l", "m", "n", "p", "r", "s", "t", "v", "z", "h", "f", "th", "sh", "kh", "ch", "y", "w", "j",
    "dr", "tr", "br", "gr", "kr", "st", "fl", "q",
];
const VOWELS: &[&str] = &["a", "e", "i", "o", "u", "a", "e", "i", "o", "ai", "ei", "ou", "ae", "y", "ia", "é"];
const CODAS: &[&str] = &["n", "r", "l", "s", "m", "k", "th", "nd", "rn", "sh", "t"];
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Language {
    pub id: u32,
    pub name: String,
    pub consonants: Vec<String>,
    pub vowels: Vec<String>,
    /// Consonnes finales autorisées.
    pub codas: Vec<String>,
    /// Probabilité qu'une syllabe commence par une consonne / finisse par une consonne.
    pub onset_p: f32,
    pub coda_p: f32,
    /// Suffixes typiques des lieux (« -heim », « -abad »… mais inventés).
    pub place_suffix: Vec<String>,
    pub min_syl: u8,
    pub max_syl: u8,
    pub parent: Option<u32>,
}

impl Language {
    pub fn random<R: Rng>(id: u32, rng: &mut R) -> Language {
        let mut cons: Vec<String> = ONSETS.iter().map(|s| s.to_string()).collect();
        cons.shuffle(rng);
        cons.truncate(rng.gen_range(6..11));
        let mut vow: Vec<String> = VOWELS.iter().map(|s| s.to_string()).collect();
        vow.shuffle(rng);
        vow.truncate(rng.gen_range(3..6));
        let mut codas: Vec<String> = CODAS.iter().map(|s| s.to_string()).collect();
        codas.shuffle(rng);
        codas.truncate(rng.gen_range(2..5));
        let mut lang = Language {
            id,
            name: String::new(),
            consonants: cons,
            vowels: vow,
            codas,
            onset_p: rng.gen_range(0.7..0.95),
            coda_p: rng.gen_range(0.1..0.45),
            place_suffix: vec![],
            min_syl: 1,
            max_syl: rng.gen_range(2..4),
            parent: None,
        };
        lang.place_suffix = (0..2).map(|_| lang.syllable(rng, true)).collect();
        lang.name = lang.word(rng);
        lang
    }

    fn syllable<R: Rng>(&self, rng: &mut R, force_onset: bool) -> String {
        let mut s = String::new();
        if force_onset || rng.r#gen::<f32>() < self.onset_p {
            s.push_str(self.consonants.choose(rng).unwrap());
        }
        s.push_str(self.vowels.choose(rng).unwrap());
        if rng.r#gen::<f32>() < self.coda_p {
            s.push_str(self.codas.choose(rng).unwrap());
        }
        s
    }

    pub fn word<R: Rng>(&self, rng: &mut R) -> String {
        for _ in 0..8 {
            let n = rng.gen_range(self.min_syl..=self.max_syl).max(1);
            let mut w = String::new();
            for k in 0..n {
                // Entre deux syllabes, on évite deux voyelles collées.
                let ends_vowel = w.chars().last().map(|c| "aeiouyé".contains(c)).unwrap_or(false);
                w.push_str(&self.syllable(rng, k > 0 && ends_vowel));
            }
            if w.chars().count() >= 2 && w.chars().count() <= 9 {
                return capitalize(&w);
            }
        }
        capitalize(&self.syllable(rng, true))
    }

    pub fn person_name<R: Rng>(&self, rng: &mut R) -> String {
        self.word(rng)
    }

    pub fn place_name<R: Rng>(&self, rng: &mut R) -> String {
        let base = self.word(rng);
        if rng.gen_bool(0.6) {
            let base: String = base.chars().take(6).collect();
            format!("{}{}", base, self.place_suffix.choose(rng).unwrap())
        } else {
            base
        }
    }

    /// Une langue fille : quelques sons changent, d'autres apparaissent.
    pub fn derive<R: Rng>(&self, id: u32, rng: &mut R) -> Language {
        let mut l = self.clone();
        l.id = id;
        l.parent = Some(self.id);
        for _ in 0..rng.gen_range(1..4) {
            match rng.gen_range(0..4) {
                0 if l.consonants.len() > 4 => {
                    let i = rng.gen_range(0..l.consonants.len());
                    l.consonants[i] = ONSETS.choose(rng).unwrap().to_string();
                }
                1 => {
                    let i = rng.gen_range(0..l.vowels.len());
                    l.vowels[i] = VOWELS.choose(rng).unwrap().to_string();
                }
                2 => l.coda_p = (l.coda_p + rng.gen_range(-0.1..0.1)).clamp(0.05, 0.6),
                _ => {
                    let i = rng.gen_range(0..l.place_suffix.len());
                    l.place_suffix[i] = l.syllable(rng, true);
                }
            }
        }
        l.name = l.word(rng);
        l
    }
}

pub fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}
