//! Génome commun à toutes les créatures (humains et animaux) : un vecteur de
//! gènes numériques 0..1 hérité des parents avec recombinaison et mutation.

use rand::Rng;
use rand_distr::{Distribution, Normal};
use serde::{Deserialize, Serialize};

pub const G: usize = 16;

pub const STRENGTH: usize = 0; // force / taille corporelle chez les animaux
pub const SPEED: usize = 1;
pub const INTELLIGENCE: usize = 2;
pub const FERTILITY: usize = 3;
pub const LONGEVITY: usize = 4;
pub const COLD: usize = 5; // tolérance au froid
pub const HEAT: usize = 6; // tolérance à la chaleur
pub const SOCIAL: usize = 7;
pub const AGGRESSION: usize = 8;
pub const CHARISMA: usize = 9;
pub const SKIN: usize = 10; // teinte de peau (humains) / couleur (animaux)
pub const HAIR: usize = 11; // cheveux / motif du pelage
pub const HEIGHT: usize = 12;
pub const IMMUNITY: usize = 13;
pub const DIET: usize = 14; // 0 = herbivore, 1 = carnivore (animaux)
pub const METABOLISM: usize = 15;

pub const GENE_NAMES: [&str; G] = [
    "Force",
    "Vitesse",
    "Intelligence",
    "Fécondité",
    "Longévité",
    "Résistance au froid",
    "Résistance à la chaleur",
    "Sociabilité",
    "Agressivité",
    "Charisme",
    "Pigmentation",
    "Pilosité",
    "Taille",
    "Immunité",
    "Régime carné",
    "Métabolisme",
];

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct Genome(pub [f32; G]);

impl Genome {
    pub fn around<R: Rng>(base: &[f32; G], spread: f32, rng: &mut R) -> Genome {
        let n = Normal::new(0.0, spread.max(1e-4)).unwrap();
        let mut g = [0.0; G];
        for i in 0..G {
            g[i] = (base[i] + n.sample(rng)).clamp(0.0, 1.0);
        }
        Genome(g)
    }

    /// Recombinaison des deux parents (chaque gène vient de l'un, de l'autre,
    /// ou d'un mélange), puis mutation.
    pub fn child<R: Rng>(a: &Genome, b: &Genome, rate: f32, rng: &mut R) -> (Genome, Option<usize>) {
        let mut g = [0.0; G];
        for i in 0..G {
            g[i] = match rng.gen_range(0..3) {
                0 => a.0[i],
                1 => b.0[i],
                _ => (a.0[i] + b.0[i]) * 0.5,
            };
        }
        let mut c = Genome(g);
        let jump = c.mutate(rate, rng);
        (c, jump)
    }

    /// Mutation gaussienne faible sur chaque gène, plus de rares « sauts »
    /// qui changent fortement un gène d'un coup. Renvoie le gène qui a sauté.
    pub fn mutate<R: Rng>(&mut self, rate: f32, rng: &mut R) -> Option<usize> {
        let small = Normal::new(0.0, 0.025 * rate.max(0.0)).unwrap();
        for v in self.0.iter_mut() {
            *v = (*v + small.sample(rng)).clamp(0.0, 1.0);
        }
        if rng.r#gen::<f32>() < 0.015 * rate {
            let i = rng.gen_range(0..G);
            let big = Normal::new(0.0, 0.3).unwrap();
            self.0[i] = (self.0[i] + big.sample(rng)).clamp(0.0, 1.0);
            return Some(i);
        }
        None
    }

    pub fn distance(&self, o: &Genome) -> f32 {
        let mut s = 0.0;
        for i in 0..G {
            s += (self.0[i] - o.0[i]).powi(2);
        }
        (s / G as f32).sqrt()
    }

    #[inline]
    pub fn get(&self, i: usize) -> f32 {
        self.0[i]
    }

    /// Traits visibles : gènes extrêmes qui donnent un surnom à l'individu.
    pub fn human_traits(&self) -> Vec<&'static str> {
        let g = &self.0;
        let mut t = vec![];
        if g[STRENGTH] > 0.82 {
            t.push("Colosse");
        }
        if g[INTELLIGENCE] > 0.82 {
            t.push("Génie");
        }
        if g[LONGEVITY] > 0.85 {
            t.push("Longévif");
        }
        if g[FERTILITY] > 0.85 {
            t.push("Fécond");
        }
        if g[COLD] > 0.82 {
            t.push("Enfant du froid");
        }
        if g[HEAT] > 0.82 {
            t.push("Enfant du soleil");
        }
        if g[CHARISMA] > 0.82 {
            t.push("Charismatique");
        }
        if g[AGGRESSION] > 0.85 {
            t.push("Sanguin");
        }
        if g[SOCIAL] < 0.12 {
            t.push("Solitaire");
        }
        if g[IMMUNITY] > 0.85 {
            t.push("Robuste");
        }
        if g[HEIGHT] > 0.88 {
            t.push("Géant");
        }
        if g[HEIGHT] < 0.1 {
            t.push("Petit peuple");
        }
        if g[SPEED] > 0.85 {
            t.push("Coureur");
        }
        if g[SKIN] < 0.04 {
            t.push("Albinos");
        }
        t
    }
}
