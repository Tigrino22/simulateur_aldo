//! Génération de carte « physique » : plaques tectoniques, relief fractal,
//! érosion hydraulique, lacs et rivières, climat puis biomes.
//!
//! Tout est tiré d'une graine : la même graine redonne exactement la même carte.

use noise::{NoiseFn, OpenSimplex};
use rand::{Rng, SeedableRng};
use rand_chacha::ChaCha8Rng;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::BinaryHeap;

/// Biomes (diagramme de Whittaker simplifié).
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Biome {
    DeepOcean = 0,
    Ocean = 1,
    Coast = 2,
    Lake = 3,
    Beach = 4,
    Desert = 5,
    Savanna = 6,
    Grassland = 7,
    TemperateForest = 8,
    Jungle = 9,
    Taiga = 10,
    Tundra = 11,
    Snow = 12,
    Mountain = 13,
    Swamp = 14,
}

impl Biome {
    pub fn from_u8(v: u8) -> Biome {
        use Biome::*;
        match v {
            0 => DeepOcean,
            1 => Ocean,
            2 => Coast,
            3 => Lake,
            4 => Beach,
            5 => Desert,
            6 => Savanna,
            7 => Grassland,
            8 => TemperateForest,
            9 => Jungle,
            10 => Taiga,
            11 => Tundra,
            12 => Snow,
            13 => Mountain,
            _ => Swamp,
        }
    }
    pub fn is_water(self) -> bool {
        matches!(self, Biome::DeepOcean | Biome::Ocean | Biome::Coast | Biome::Lake)
    }
    /// Biomasse maximale que la tuile peut porter (nourriture cueillable).
    pub fn capacity(self) -> f32 {
        use Biome::*;
        match self {
            DeepOcean | Ocean | Coast | Lake => 0.0,
            Beach => 0.15,
            Desert => 0.05,
            Savanna => 0.45,
            Grassland => 0.8,
            TemperateForest => 0.9,
            Jungle => 1.0,
            Taiga => 0.45,
            Tundra => 0.15,
            Snow => 0.0,
            Mountain => 0.1,
            Swamp => 0.6,
        }
    }
    pub fn name(self) -> &'static str {
        use Biome::*;
        match self {
            DeepOcean => "Océan profond",
            Ocean => "Océan",
            Coast => "Mer côtière",
            Lake => "Lac",
            Beach => "Plage",
            Desert => "Désert",
            Savanna => "Savane",
            Grassland => "Prairie",
            TemperateForest => "Forêt tempérée",
            Jungle => "Jungle",
            Taiga => "Taïga",
            Tundra => "Toundra",
            Snow => "Neiges éternelles",
            Mountain => "Montagne",
            Swamp => "Marais",
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Terrain {
    pub width: usize,
    pub height: usize,
    /// Altitude 0..1 ; la mer est sous `sea_level`.
    pub elevation: Vec<f32>,
    pub sea_level: f32,
    /// Température moyenne en °C.
    pub temperature: Vec<f32>,
    /// Précipitations 0..1.
    pub moisture: Vec<f32>,
    /// Débit de rivière (0 = pas de rivière).
    pub river: Vec<f32>,
    pub biome: Vec<u8>,
    /// Plaque tectonique de chaque tuile (pour la vue géologique).
    pub plate: Vec<u8>,
}

impl Terrain {
    #[inline]
    pub fn biome_at(&self, i: usize) -> Biome {
        Biome::from_u8(self.biome[i])
    }
    pub fn is_land(&self, i: usize) -> bool {
        !self.biome_at(i).is_water()
    }
    /// Recalcule les biomes après une modification (terraformation, météorite).
    pub fn recompute_biomes(&mut self) {
        for i in 0..self.elevation.len() {
            self.biome[i] = classify(
                self.elevation[i],
                self.sea_level,
                self.temperature[i],
                self.moisture[i],
                self.river[i],
                self.biome[i] == Biome::Lake as u8,
            ) as u8;
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct GenParams {
    pub width: usize,
    pub height: usize,
    /// Part d'océan 0..1.
    pub ocean: f32,
    /// Décalage global de température en °C (-10 = monde froid, +10 = chaud).
    pub climate: f32,
}

impl Default for GenParams {
    fn default() -> Self {
        GenParams { width: 512, height: 512, ocean: 0.58, climate: 0.0 }
    }
}

struct Plate {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    continental: bool,
    base: f32,
}

pub fn generate(seed: u64, p: GenParams) -> Terrain {
    let (w, h) = (p.width, p.height);
    let n = w * h;
    let mut rng = ChaCha8Rng::seed_from_u64(seed);
    let noise = OpenSimplex::new(rng.r#gen());
    let warp = OpenSimplex::new(rng.r#gen());

    // --- 1. Plaques tectoniques -------------------------------------------
    let nplates = rng.gen_range(8..=14);
    let continental_share = (1.0 - p.ocean).clamp(0.15, 0.85) + 0.05;
    let plates: Vec<Plate> = (0..nplates)
        .map(|_| {
            let continental = rng.r#gen::<f32>() < continental_share;
            let a = rng.gen_range(0.0..std::f32::consts::TAU);
            Plate {
                x: rng.gen_range(0.05..0.95) * w as f32,
                y: rng.gen_range(0.05..0.95) * h as f32,
                vx: a.cos(),
                vy: a.sin(),
                continental,
                base: if continental { rng.gen_range(0.55..0.65) } else { rng.gen_range(0.18..0.28) },
            }
        })
        .collect();

    let mut elevation = vec![0.0f32; n];
    let mut plate_of = vec![0u8; n];
    let scale = 1.0 / w.max(h) as f64;
    for y in 0..h {
        for x in 0..w {
            // Coordonnées déformées pour des frontières de plaques irrégulières.
            let fx = x as f64 * scale;
            let fy = y as f64 * scale;
            let dx = warp.get([fx * 4.0, fy * 4.0]) * 0.09 + warp.get([fx * 11.0, fy * 11.0]) * 0.025;
            let dy = warp.get([fx * 4.0 + 31.7, fy * 4.0 - 12.3]) * 0.09
                + warp.get([fx * 11.0 + 5.1, fy * 11.0 + 9.9]) * 0.025;
            let px = x as f32 + (dx * w as f64) as f32;
            let py = y as f32 + (dy * h as f64) as f32;
            let (mut d1, mut d2, mut i1, mut i2) = (f32::MAX, f32::MAX, 0usize, 0usize);
            for (k, pl) in plates.iter().enumerate() {
                let d = (pl.x - px).powi(2) + (pl.y - py).powi(2);
                if d < d1 {
                    d2 = d1;
                    i2 = i1;
                    d1 = d;
                    i1 = k;
                } else if d < d2 {
                    d2 = d;
                    i2 = k;
                }
            }
            let a = &plates[i1];
            let b = &plates[i2];
            let (d1, d2) = (d1.sqrt(), d2.sqrt());
            // Distance à la frontière (approximation par la médiatrice).
            let border = (d2 - d1) * 0.5;
            let mut e = a.base;
            // Interaction aux frontières : compression = montagnes, écartement = rift.
            let nx = b.x - a.x;
            let ny = b.y - a.y;
            let len = (nx * nx + ny * ny).sqrt().max(1e-3);
            let (nx, ny) = (nx / len, ny / len);
            let conv = (a.vx - b.vx) * nx + (a.vy - b.vy) * ny; // >0 : les plaques se rapprochent
            let width_f = w as f32 / 38.0;
            let influence = (-(border / width_f).powi(2)).exp();
            if conv > 0.0 {
                let strength = if a.continental && b.continental {
                    0.3
                } else if a.continental {
                    0.24
                } else if b.continental {
                    -0.08 // fosse océanique côté plaque plongeante
                } else {
                    0.18 // arc volcanique insulaire
                };
                e += strength * conv * influence;
            } else {
                e += 0.10 * conv * influence;
            }
            // Transition douce entre plaques de types différents (plateau continental).
            let blend = (border / (w as f32 / 30.0)).clamp(0.0, 1.0);
            e = e * (0.5 + 0.5 * blend) + ((a.base + b.base) * 0.5) * (0.5 - 0.5 * blend);
            let i = y * w + x;
            elevation[i] = e;
            plate_of[i] = i1 as u8;
        }
    }

    // --- 2. Relief fractal -------------------------------------------------
    for y in 0..h {
        for x in 0..w {
            let fx = x as f64 * scale;
            let fy = y as f64 * scale;
            let mut amp = 1.0;
            let mut freq = 3.0;
            let mut sum = 0.0;
            let mut norm = 0.0;
            for _ in 0..7 {
                sum += noise.get([fx * freq, fy * freq]) * amp;
                norm += amp;
                amp *= 0.5;
                freq *= 2.0;
            }
            let v = (sum / norm) as f32;
            // Crêtes : bruit « ridged » pour des montagnes plus nettes.
            let ridge = 1.0 - (noise.get([fx * 6.0 + 100.0, fy * 6.0]) as f32).abs();
            let i = y * w + x;
            let mountain = ((elevation[i] - 0.6).max(0.0) * 3.0).min(1.0);
            elevation[i] += v * 0.22 + ridge * ridge * 0.12 * mountain;
            // Bords de carte plongés dans l'océan pour éviter des continents coupés.
            let wob = warp.get([fx * 9.0 + 3.3, fy * 9.0 - 8.1]) as f32 * 0.35;
            let ex = (x.min(w - 1 - x) as f32 / (w as f32 * 0.13) + wob).clamp(0.0, 1.0);
            let ey = (y.min(h - 1 - y) as f32 / (h as f32 * 0.13) + wob).clamp(0.0, 1.0);
            let e = ex.min(ey);
            let edge = e * e * (3.0 - 2.0 * e);
            elevation[i] = elevation[i] * edge;
        }
    }
    normalize(&mut elevation);

    // --- 3. Érosion hydraulique (gouttes) -----------------------------------
    erode(&mut elevation, w, h, &mut rng, (n / 4).max(10_000));
    normalize(&mut elevation);

    // --- 4. Niveau de la mer selon la part d'océan voulue -------------------
    let mut sorted = elevation.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(Ordering::Equal));
    let sea_level = sorted[((n as f32 * p.ocean.clamp(0.1, 0.9)) as usize).min(n - 1)];
    // Les terres sont surtout basses, les hauts sommets rares : on courbe l'altitude.
    for e in elevation.iter_mut() {
        if *e > sea_level {
            let alt = (*e - sea_level) / (1.0 - sea_level);
            *e = sea_level + alt.powf(1.8) * (1.0 - sea_level);
        }
    }

    // --- 5. Climat : température -------------------------------------------
    let mut temperature = vec![0.0f32; n];
    // Latitude légèrement déformée pour éviter des bandes de climat trop droites.
    let lat_of = |x: usize, y: usize| -> f32 {
        let d = warp.get([x as f64 * scale * 2.5 + 40.0, y as f64 * scale * 2.5]) as f32 * 0.07;
        (((y as f32 / (h - 1) as f32) + d) - 0.5).abs().min(0.5) * 2.0
    };
    for y in 0..h {
        for x in 0..w {
            // Équateur au milieu, pôles en haut et en bas.
            let lat = lat_of(x, y);
            let base = 30.0 - 44.0 * lat.powf(1.5) + p.climate;
            let i = y * w + x;
            let alt = ((elevation[i] - sea_level) / (1.0 - sea_level)).max(0.0);
            let jitter = noise.get([x as f64 * scale * 4.0 + 50.0, y as f64 * scale * 4.0]) as f32 * 4.0;
            temperature[i] = base - alt * 38.0 + jitter;
        }
    }

    // --- 6. Humidité : vents dominants + ombre pluviométrique ---------------
    let mut moisture = vec![0.0f32; n];
    for y in 0..h {
        let lat = ((y as f32 / (h - 1) as f32) - 0.5).abs() * 2.0;
        // Alizés (vers l'ouest) près de l'équateur, vents d'ouest aux latitudes moyennes.
        let east_to_west = lat < 0.33 || lat > 0.75;
        // Ceinture désertique vers 25-35° de latitude : air sec qui descend.
        let belt = 1.0 - 0.38 * (-((lat - 0.36) / 0.09).powi(2)).exp();
        let mut carried = 0.6f32;
        let mut prev_alt = 0.0f32;
        for k in 0..w {
            let x = if east_to_west { w - 1 - k } else { k };
            let i = y * w + x;
            let alt = elevation[i] - sea_level;
            if alt <= 0.0 {
                carried = (carried + 0.08).min(1.0);
                moisture[i] = carried;
                prev_alt = 0.0;
            } else {
                let rise = (alt - prev_alt).max(0.0);
                let rain = (0.005 + rise * 5.0).min(0.5) * carried;
                moisture[i] = (carried * 0.95 + rain * 4.0 + 0.08).min(1.0) * belt;
                carried = (carried - rain).max(0.05);
                prev_alt = alt;
            }
        }
    }
    blur(&mut moisture, w, h, (w / 90).max(3) as i32);
    for i in 0..n {
        let x = (i % w) as f64 * scale;
        let y = (i / w) as f64 * scale;
        moisture[i] = (moisture[i] + noise.get([x * 5.0, y * 5.0 + 77.0]) as f32 * 0.2 + noise.get([x * 17.0, y * 17.0 + 7.0]) as f32 * 0.06).clamp(0.0, 1.0);
    }

    // --- 7. Lacs (remplissage des cuvettes) et rivières ---------------------
    let filled = priority_flood(&elevation, w, h, sea_level);
    let mut lake = vec![false; n];
    for i in 0..n {
        if elevation[i] > sea_level && filled[i] > elevation[i] + 0.002 {
            lake[i] = true;
        }
    }
    let river = flow_accumulation(&filled, &moisture, w, h, sea_level);

    // Les berges des rivières sont plus humides.
    for i in 0..n {
        if river[i] > 0.0 {
            moisture[i] = (moisture[i] + 0.25).min(1.0);
        }
    }

    // --- 8. Biomes ----------------------------------------------------------
    let mut biome = vec![0u8; n];
    for i in 0..n {
        biome[i] = classify(elevation[i], sea_level, temperature[i], moisture[i], river[i], lake[i]) as u8;
    }
    // Plages : terre basse au contact de l'océan.
    let mut beach = vec![false; n];
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let i = y * w + x;
            if biome[i] == Biome::Snow as u8 || Biome::from_u8(biome[i]).is_water() || Biome::from_u8(biome[i]) == Biome::Mountain {
                continue;
            }
            if elevation[i] - sea_level < 0.012 {
                for (dx, dy) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1)] {
                    let j = ((y as i32 + dy) as usize) * w + (x as i32 + dx) as usize;
                    let b = Biome::from_u8(biome[j]);
                    if matches!(b, Biome::Coast | Biome::Ocean) {
                        beach[i] = true;
                    }
                }
            }
        }
    }
    for i in 0..n {
        if beach[i] && temperature[i] > 2.0 {
            biome[i] = Biome::Beach as u8;
        }
    }

    Terrain { width: w, height: h, elevation, sea_level, temperature, moisture, river, biome, plate: plate_of }
}

pub fn classify(e: f32, sea: f32, t: f32, m: f32, river: f32, lake: bool) -> Biome {
    if lake {
        return Biome::Lake;
    }
    if e < sea {
        let depth = sea - e;
        return if depth > 0.12 {
            Biome::DeepOcean
        } else if depth > 0.03 {
            Biome::Ocean
        } else {
            Biome::Coast
        };
    }
    let alt = (e - sea) / (1.0 - sea);
    if t < -8.0 {
        return Biome::Snow;
    }
    if alt > 0.55 {
        return if t < 0.0 { Biome::Snow } else { Biome::Mountain };
    }
    if t < -1.0 {
        return Biome::Tundra;
    }
    if t < 6.0 {
        return if m > 0.35 { Biome::Taiga } else { Biome::Tundra };
    }
    if m > 0.82 && alt < 0.08 && river <= 0.0 {
        return Biome::Swamp;
    }
    if t > 21.0 {
        return if m < 0.2 {
            Biome::Desert
        } else if m < 0.5 {
            Biome::Savanna
        } else {
            Biome::Jungle
        };
    }
    if m < 0.15 {
        Biome::Desert
    } else if m < 0.42 {
        Biome::Grassland
    } else {
        Biome::TemperateForest
    }
}

fn normalize(v: &mut [f32]) {
    let (mut lo, mut hi) = (f32::MAX, f32::MIN);
    for &x in v.iter() {
        lo = lo.min(x);
        hi = hi.max(x);
    }
    let r = (hi - lo).max(1e-6);
    for x in v.iter_mut() {
        *x = (*x - lo) / r;
    }
}

fn blur(v: &mut Vec<f32>, w: usize, h: usize, radius: i32) {
    let mut tmp = v.clone();
    for y in 0..h {
        for x in 0..w {
            let mut s = 0.0;
            let mut c = 0.0;
            for k in -radius..=radius {
                let xx = (x as i32 + k).clamp(0, w as i32 - 1) as usize;
                s += v[y * w + xx];
                c += 1.0;
            }
            tmp[y * w + x] = s / c;
        }
    }
    for y in 0..h {
        for x in 0..w {
            let mut s = 0.0;
            let mut c = 0.0;
            for k in -radius..=radius {
                let yy = (y as i32 + k).clamp(0, h as i32 - 1) as usize;
                s += tmp[yy * w + x];
                c += 1.0;
            }
            v[y * w + x] = s / c;
        }
    }
}

/// Érosion hydraulique par gouttes : chaque goutte descend la pente, arrache
/// du sédiment quand elle accélère et le dépose quand elle ralentit.
fn erode(map: &mut [f32], w: usize, h: usize, rng: &mut ChaCha8Rng, drops: usize) {
    let inertia = 0.05f32;
    let capacity_k = 4.0f32;
    let min_cap = 0.01f32;
    let erode_k = 0.3f32;
    let deposit_k = 0.3f32;
    let evaporate = 0.02f32;
    let gravity = 4.0f32;
    let max_steps = 40;

    let height_grad = |map: &[f32], x: f32, y: f32| -> (f32, f32, f32) {
        let cx = x as usize;
        let cy = y as usize;
        let u = x - cx as f32;
        let v = y - cy as f32;
        let i = cy * w + cx;
        let nw = map[i];
        let ne = map[i + 1];
        let sw = map[i + w];
        let se = map[i + w + 1];
        let gx = (ne - nw) * (1.0 - v) + (se - sw) * v;
        let gy = (sw - nw) * (1.0 - u) + (se - ne) * u;
        let hgt = nw * (1.0 - u) * (1.0 - v) + ne * u * (1.0 - v) + sw * (1.0 - u) * v + se * u * v;
        (hgt, gx, gy)
    };

    for _ in 0..drops {
        let mut x = rng.gen_range(1.0..(w - 2) as f32);
        let mut y = rng.gen_range(1.0..(h - 2) as f32);
        let (mut dx, mut dy) = (0.0f32, 0.0f32);
        let mut speed = 1.0f32;
        let mut water = 1.0f32;
        let mut sediment = 0.0f32;
        for _ in 0..max_steps {
            let cx = x as usize;
            let cy = y as usize;
            let u = x - cx as f32;
            let v = y - cy as f32;
            let (hgt, gx, gy) = height_grad(map, x, y);
            dx = dx * inertia - gx * (1.0 - inertia);
            dy = dy * inertia - gy * (1.0 - inertia);
            let len = (dx * dx + dy * dy).sqrt();
            if len < 1e-6 {
                break;
            }
            dx /= len;
            dy /= len;
            x += dx;
            y += dy;
            if x < 1.0 || y < 1.0 || x >= (w - 2) as f32 || y >= (h - 2) as f32 {
                break;
            }
            let (nh, _, _) = height_grad(map, x, y);
            let dh = nh - hgt;
            let cap = (-dh * speed * water * capacity_k).max(min_cap);
            let i = cy * w + cx;
            if sediment > cap || dh > 0.0 {
                let amount = if dh > 0.0 { dh.min(sediment) } else { (sediment - cap) * deposit_k };
                sediment -= amount;
                map[i] += amount * (1.0 - u) * (1.0 - v);
                map[i + 1] += amount * u * (1.0 - v);
                map[i + w] += amount * (1.0 - u) * v;
                map[i + w + 1] += amount * u * v;
            } else {
                let amount = ((cap - sediment) * erode_k).min(-dh) * 0.5;
                for (j, wgt) in [(i, (1.0 - u) * (1.0 - v)), (i + 1, u * (1.0 - v)), (i + w, (1.0 - u) * v), (i + w + 1, u * v)] {
                    let take = amount * wgt;
                    map[j] -= take;
                    sediment += take;
                }
            }
            speed = (speed * speed + dh.abs() * gravity).sqrt();
            water *= 1.0 - evaporate;
        }
    }
}

#[derive(PartialEq)]
struct Cell(f32, usize);
impl Eq for Cell {}
impl PartialOrd for Cell {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Cell {
    fn cmp(&self, o: &Self) -> Ordering {
        // Tas min sur l'altitude.
        o.0.partial_cmp(&self.0).unwrap_or(Ordering::Equal)
    }
}

/// Remplit les cuvettes (algorithme « priority flood ») : l'eau qui ne peut
/// s'écouler forme un lac jusqu'au niveau de son déversoir.
fn priority_flood(e: &[f32], w: usize, h: usize, sea: f32) -> Vec<f32> {
    let n = w * h;
    let mut out = e.to_vec();
    let mut done = vec![false; n];
    let mut heap = BinaryHeap::new();
    for i in 0..n {
        let (x, y) = (i % w, i / w);
        if x == 0 || y == 0 || x == w - 1 || y == h - 1 || e[i] < sea {
            done[i] = true;
            heap.push(Cell(e[i].max(0.0), i));
        }
    }
    while let Some(Cell(level, i)) = heap.pop() {
        let (x, y) = ((i % w) as i32, (i / w) as i32);
        for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1), (-1, -1), (1, 1), (-1, 1), (1, -1)] {
            let (nx, ny) = (x + dx, y + dy);
            if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                continue;
            }
            let j = ny as usize * w + nx as usize;
            if done[j] {
                continue;
            }
            done[j] = true;
            // Petite pente artificielle pour que l'eau trouve toujours un chemin.
            out[j] = out[j].max(level + 1e-5);
            heap.push(Cell(out[j], j));
        }
    }
    out
}

/// Accumulation du ruissellement : chaque tuile envoie son eau de pluie vers
/// sa voisine la plus basse ; les tuiles qui collectent beaucoup deviennent des rivières.
fn flow_accumulation(filled: &[f32], rain: &[f32], w: usize, h: usize, sea: f32) -> Vec<f32> {
    let n = w * h;
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&a, &b| filled[b].partial_cmp(&filled[a]).unwrap_or(Ordering::Equal));
    let mut acc: Vec<f32> = rain.iter().map(|r| 0.2 + r).collect();
    for &i in &order {
        if filled[i] < sea {
            continue;
        }
        let (x, y) = ((i % w) as i32, (i / w) as i32);
        let mut best = None;
        let mut best_h = filled[i];
        for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1), (-1, -1), (1, 1), (-1, 1), (1, -1)] {
            let (nx, ny) = (x + dx, y + dy);
            if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                continue;
            }
            let j = ny as usize * w + nx as usize;
            if filled[j] < best_h {
                best_h = filled[j];
                best = Some(j);
            }
        }
        if let Some(j) = best {
            acc[j] += acc[i];
        }
    }
    let threshold = (n as f32 / 1100.0).max(60.0);
    acc.iter()
        .enumerate()
        .map(|(i, &a)| if a > threshold && filled[i] >= sea { (a / threshold).ln() + 1.0 } else { 0.0 })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_seed_same_map() {
        let p = GenParams { width: 128, height: 128, ..Default::default() };
        let a = generate(42, p);
        let b = generate(42, p);
        assert_eq!(a.biome, b.biome);
    }

    #[test]
    fn has_land_water_and_rivers() {
        let p = GenParams { width: 192, height: 192, ..Default::default() };
        let t = generate(7, p);
        let land = (0..t.biome.len()).filter(|&i| t.is_land(i)).count();
        let frac = land as f32 / t.biome.len() as f32;
        assert!(frac > 0.2 && frac < 0.7, "part de terre {frac}");
        assert!(t.river.iter().any(|&r| r > 0.0));
    }
}

#[cfg(test)]
mod preview {
    use super::*;

    /// Aperçu PPM des biomes : `cargo test --release preview_map -- --ignored`
    #[test]
    #[ignore]
    fn preview_map() {
        let seed: u64 = std::env::var("SEED").ok().and_then(|v| v.parse().ok()).unwrap_or(1);
        let t = generate(seed, GenParams { width: 384, height: 384, ..Default::default() });
        let cols: [[u8; 3]; 15] = [
            [22, 48, 92], [34, 78, 132], [58, 120, 160], [64, 128, 162], [222, 205, 150], [214, 186, 120], [184, 178, 96],
            [128, 170, 86], [70, 128, 64], [40, 104, 52], [72, 108, 86], [150, 158, 132], [236, 240, 246], [128, 116, 104], [86, 110, 72],
        ];
        let mut out = format!("P6 {} {} 255\n", t.width, t.height).into_bytes();
        let mut counts = [0usize; 15];
        for i in 0..t.biome.len() {
            counts[t.biome[i] as usize] += 1;
            let mut c = cols[t.biome[i] as usize];
            if t.river[i] > 0.0 && t.is_land(i) {
                c = [60, 122, 200];
            }
            out.extend_from_slice(&c);
        }
        std::fs::write(std::env::var("OUT").unwrap_or("/tmp/map.ppm".into()), out).unwrap();
        for (b, c) in counts.iter().enumerate() {
            println!("{:<20} {:5.1} %", Biome::from_u8(b as u8).name(), *c as f32 * 100.0 / t.biome.len() as f32);
        }
    }
}
