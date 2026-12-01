//! Graphe de technologies. Les âges ne sont qu'une étiquette : un village entre
//! dans un âge quand il maîtrise les technologies clés de cet âge.
//! La découverte est probabiliste (population, savoir, besoin) et les savoirs
//! se diffusent par contact entre villages.

pub struct Tech {
    pub name: &'static str,
    #[allow(dead_code)]
    pub age: usize,
    pub prereqs: &'static [usize],
    /// Savoir accumulé nécessaire avant de pouvoir y penser.
    pub knowledge: f32,
    /// Population minimale du village.
    pub min_pop: usize,
}

pub const AGES: [&str; 9] = [
    "Âge de pierre",
    "Néolithique",
    "Âge du bronze",
    "Âge du fer",
    "Âge médiéval",
    "Renaissance",
    "Âge industriel",
    "Âge moderne",
    "Âge avancé",
];

macro_rules! t {
    ($n:expr, $a:expr, [$($p:expr),*], $k:expr, $m:expr) => {
        Tech { name: $n, age: $a, prereqs: &[$($p),*], knowledge: $k, min_pop: $m }
    };
}

// Index :                                                    // id
pub const TECHS: &[Tech] = &[
    t!("Feu", 0, [], 0.0, 0),                                  // 0
    t!("Outils taillés", 0, [], 2.0, 0),                       // 1
    t!("Chasse organisée", 0, [1], 6.0, 6),                   // 2
    t!("Agriculture", 1, [0, 1], 20.0, 10),                    // 3
    t!("Poterie", 1, [0], 25.0, 10),                           // 4
    t!("Élevage", 1, [2, 3], 40.0, 12),                        // 5
    t!("Métallurgie du bronze", 2, [4], 600.0, 20),            // 6
    t!("Roue", 2, [5], 640.0, 20),                             // 7
    t!("Écriture", 2, [4], 880.0, 25),                         // 8
    t!("Forge du fer", 3, [6], 1400.0, 30),                     // 9
    t!("Monnaie", 3, [6, 8], 1520.0, 30),                       // 10
    t!("Navigation côtière", 3, [7], 1600.0, 25),               // 11
    t!("Moulins", 4, [9, 7], 2600.0, 40),                       // 12
    t!("Châteaux", 4, [9], 2800.0, 45),                         // 13
    t!("Astronomie", 4, [8, 10], 3000.0, 40),                   // 14
    t!("Imprimerie", 5, [14], 4400.0, 50),                     // 15
    t!("Poudre", 5, [13], 4600.0, 50),                         // 16
    t!("Caravelles", 5, [11, 14], 4800.0, 50),                 // 17
    t!("Machine à vapeur", 6, [12, 15], 7200.0, 60),           // 18
    t!("Chemin de fer", 6, [18], 8000.0, 60),                  // 19
    t!("Industrie du charbon", 6, [18], 7600.0, 60),           // 20
    t!("Électricité", 7, [19, 20], 11200.0, 70),                // 21
    t!("Moteur à explosion", 7, [21], 12000.0, 70),             // 22
    t!("Médecine moderne", 7, [15, 21], 12400.0, 70),           // 23
    t!("Informatique", 8, [21], 16800.0, 80),                   // 24
    t!("Aviation", 8, [22], 17200.0, 80),                       // 25
    t!("Conquête spatiale", 8, [24, 25], 20800.0, 90),          // 26
];

pub const KEY_FOR_AGE: [&[usize]; 9] = [
    &[],
    &[3, 4],
    &[6, 8],
    &[9, 10],
    &[12, 13],
    &[15, 16],
    &[18, 19],
    &[21, 22],
    &[24, 26],
];

pub fn has(mask: u64, t: usize) -> bool {
    mask & (1u64 << t) != 0
}

pub fn age_of(mask: u64) -> usize {
    let mut age = 0;
    for a in 1..9 {
        if KEY_FOR_AGE[a].iter().all(|&t| has(mask, t)) {
            age = a;
        } else {
            break;
        }
    }
    age
}

pub fn available(mask: u64) -> impl Iterator<Item = usize> {
    (0..TECHS.len()).filter(move |&t| !has(mask, t) && TECHS[t].prereqs.iter().all(|&p| has(mask, p)))
}

pub fn names(mask: u64) -> Vec<&'static str> {
    (0..TECHS.len()).filter(|&t| has(mask, t)).map(|t| TECHS[t].name).collect()
}
