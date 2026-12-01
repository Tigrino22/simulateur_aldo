// Rendu du terrain : couleurs de biomes fondues entre elles, relief éclairé
// par la carte d'altitude, profondeur des océans, rivières.

export interface MapData {
  width: number;
  height: number;
  seaLevel: number;
  elevation: Uint8Array;
  biome: Uint8Array;
  river: Uint8Array;
  temperature: Uint8Array; // (°C + 40) * 3
}

export const BIOME_NAMES = [
  'Océan profond', 'Océan', 'Mer côtière', 'Lac', 'Plage', 'Désert', 'Savane', 'Prairie',
  'Forêt tempérée', 'Jungle', 'Taïga', 'Toundra', 'Neiges éternelles', 'Montagne', 'Marais',
];

// Palette originale, un peu « peinte ».
const BIOME_RGB: [number, number, number][] = [
  [22, 48, 92], // océan profond
  [34, 78, 132], // océan
  [58, 120, 160], // côte
  [64, 128, 162], // lac
  [222, 205, 150], // plage
  [214, 186, 120], // désert
  [184, 178, 96], // savane
  [128, 170, 86], // prairie
  [70, 128, 64], // forêt tempérée
  [40, 104, 52], // jungle
  [72, 108, 86], // taïga
  [150, 158, 132], // toundra
  [236, 240, 246], // neige
  [128, 116, 104], // montagne
  [86, 110, 72], // marais
];

export function parseMap(buf: ArrayBuffer): MapData {
  const dv = new DataView(buf);
  const width = dv.getUint16(0, true);
  const height = dv.getUint16(2, true);
  const seaLevel = dv.getUint8(4) / 255;
  const n = width * height;
  const o = 5;
  return {
    width,
    height,
    seaLevel,
    elevation: new Uint8Array(buf, o, n),
    biome: new Uint8Array(buf, o + n, n),
    river: new Uint8Array(buf, o + 2 * n, n),
    temperature: new Uint8Array(buf, o + 3 * n, n),
  };
}

export const isWaterBiome = (b: number) => b <= 3;

/** Dessine la carte dans un canvas `scale` fois plus grand que la grille. */
export function renderTerrain(map: MapData, scale: number): HTMLCanvasElement {
  const { width: w, height: h } = map;
  const W = w * scale;
  const H = h * scale;
  const canvas = document.createElement('canvas');
  canvas.width = W;
  canvas.height = H;
  const ctx = canvas.getContext('2d')!;
  const img = ctx.createImageData(W, H);
  const px = img.data;
  const elev = map.elevation;
  const sea = map.seaLevel * 255;

  // Ombrage par tuile (lumière du nord-ouest), interpolé ensuite pixel par pixel.
  const shadeT = new Float32Array(w * h);
  const e = (x: number, y: number) => elev[Math.min(h - 1, Math.max(0, y)) * w + Math.min(w - 1, Math.max(0, x))];
  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) {
      const i = y * w + x;
      const water = isWaterBiome(map.biome[i]);
      const dx = (e(x + 1, y) - e(x - 1, y)) * 0.5 + (e(x + 1, y + 1) - e(x - 1, y - 1)) * 0.25;
      const dy = (e(x, y + 1) - e(x, y - 1)) * 0.5 + (e(x + 1, y + 1) - e(x - 1, y - 1)) * 0.25;
      let sh = 1 + (-dx - dy) * (water ? 0.006 : 0.045);
      if (!water) sh *= 0.94 + Math.max(0, (elev[i] - sea) / (255 - sea)) * 0.22;
      shadeT[i] = Math.max(0.6, Math.min(1.4, sh));
    }
  }

  for (let Y = 0; Y < H; Y++) {
    const fy = (Y + 0.5) / scale - 0.5;
    const y0 = Math.floor(fy);
    const ty = fy - y0;
    for (let X = 0; X < W; X++) {
      const fx = (X + 0.5) / scale - 0.5;
      const x0 = Math.floor(fx);
      const tx = fx - x0;
      // Couleur : mélange bilinéaire des 4 tuiles voisines.
      let r = 0, g = 0, b = 0, shade = 0;
      for (let k = 0; k < 4; k++) {
        const xx = Math.min(w - 1, Math.max(0, x0 + (k & 1)));
        const yy = Math.min(h - 1, Math.max(0, y0 + (k >> 1)));
        const wgt = (k & 1 ? tx : 1 - tx) * (k >> 1 ? ty : 1 - ty);
        const i = yy * w + xx;
        const bi = map.biome[i];
        let c = BIOME_RGB[bi];
        const el = elev[i];
        if (isWaterBiome(bi) && bi !== 3) {
          // Profondeur : plus sombre au large.
          const d = Math.min(1, (sea - el) / 90);
          c = [
            58 - 38 * d,
            124 - 78 * d,
            164 - 72 * d,
          ];
        }
        r += c[0] * wgt;
        g += c[1] * wgt;
        b += c[2] * wgt;
        shade += shadeT[i] * wgt;
      }
      // Grain discret pour casser l'aspect lisse.
      const noise = (((X * 73856093) ^ (Y * 19349663)) & 15) - 7.5;
      const p = (Y * W + X) * 4;
      px[p] = Math.min(255, r * shade + noise * 0.6);
      px[p + 1] = Math.min(255, g * shade + noise * 0.6);
      px[p + 2] = Math.min(255, b * shade + noise * 0.4);
      px[p + 3] = 255;
    }
  }
  ctx.putImageData(img, 0, 0);

  // Rivières : traits bleus dont l'épaisseur suit le débit.
  ctx.lineCap = 'round';
  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) {
      const i = y * w + x;
      const f = map.river[i];
      if (!f || isWaterBiome(map.biome[i])) continue;
      // Relie la tuile à sa voisine la plus basse qui est aussi rivière ou eau.
      let best = -1;
      let bestE = 999;
      for (let dy = -1; dy <= 1; dy++) {
        for (let dx = -1; dx <= 1; dx++) {
          if (!dx && !dy) continue;
          const nx = x + dx, ny = y + dy;
          if (nx < 0 || ny < 0 || nx >= w || ny >= h) continue;
          const j = ny * w + nx;
          if ((map.river[j] || isWaterBiome(map.biome[j])) && elev[j] <= bestE) {
            bestE = elev[j];
            best = j;
          }
        }
      }
      const width = Math.min(scale * 1.1, 0.5 + (f / 40) * scale * 0.35);
      ctx.strokeStyle = `rgba(60,122,170,${Math.min(0.95, 0.55 + f / 200)})`;
      ctx.lineWidth = width;
      ctx.beginPath();
      ctx.moveTo((x + 0.5) * scale, (y + 0.5) * scale);
      if (best >= 0) ctx.lineTo(((best % w) + 0.5) * scale, (Math.floor(best / w) + 0.5) * scale);
      else ctx.lineTo((x + 0.5) * scale + 0.1, (y + 0.5) * scale);
      ctx.stroke();
    }
  }
  return canvas;
}

/** Reflets sur l'eau : points clairs qu'on fait scintiller. */
export function renderWaterGlints(map: MapData, scale: number): HTMLCanvasElement {
  const { width: w, height: h } = map;
  const canvas = document.createElement('canvas');
  canvas.width = w * scale;
  canvas.height = h * scale;
  const ctx = canvas.getContext('2d')!;
  ctx.fillStyle = 'rgba(220,240,255,0.55)';
  let seed = 1234567;
  const rnd = () => ((seed = (seed * 1103515245 + 12345) & 0x7fffffff) / 0x7fffffff);
  for (let i = 0; i < w * h; i++) {
    if (!isWaterBiome(map.biome[i]) || rnd() > 0.035) continue;
    const x = (i % w) * scale + rnd() * scale;
    const y = Math.floor(i / w) * scale + rnd() * scale;
    ctx.fillRect(x, y, scale * (0.6 + rnd()), Math.max(1, scale * 0.18));
  }
  return canvas;
}

/** Couche de végétation et de champs (mise à jour toutes les quelques secondes). */
export function paintVegetation(ctx: CanvasRenderingContext2D, map: MapData, veg: Uint8Array) {
  const { width: w, height: h } = map;
  const img = ctx.createImageData(w, h);
  const px = img.data;
  for (let i = 0; i < w * h; i++) {
    const b = map.biome[i];
    if (isWaterBiome(b)) continue;
    const v = veg[i];
    const farm = v & 0x80;
    const amount = (v & 0x7f) / 127;
    const p = i * 4;
    if (farm) {
      // Champs cultivés : doré, en bandes.
      const stripe = ((i % w) + Math.floor(i / w)) % 3 === 0 ? 0.75 : 1;
      px[p] = 205 * stripe;
      px[p + 1] = 178 * stripe;
      px[p + 2] = 92 * stripe;
      px[p + 3] = 120;
    } else if (amount < 0.12 && b !== 5 && b !== 12 && b !== 13 && b !== 4) {
      // Terre épuisée (surpâturage, cueillette intensive).
      px[p] = 140;
      px[p + 1] = 112;
      px[p + 2] = 74;
      px[p + 3] = 90 * (1 - amount / 0.12);
    } else {
      px[p] = 34;
      px[p + 1] = 92;
      px[p + 2] = 38;
      px[p + 3] = Math.max(0, (amount - 0.45)) * 110;
    }
  }
  ctx.putImageData(img, 0, 0);
}

/** Neige saisonnière : là où la température de la saison passe sous zéro. */
export function paintSnow(ctx: CanvasRenderingContext2D, map: MapData, seasonPhase: number) {
  const { width: w, height: h } = map;
  const img = ctx.createImageData(w, h);
  const px = img.data;
  for (let y = 0; y < h; y++) {
    const yy = y / h;
    const hemi = yy < 0.5 ? 1 : -1;
    const lat = Math.abs(yy - 0.5) * 2;
    const offset = Math.sin(seasonPhase * Math.PI * 2) * 9 * lat * hemi;
    for (let x = 0; x < w; x++) {
      const i = y * w + x;
      if (isWaterBiome(map.biome[i]) && map.biome[i] !== 3) continue;
      const t = map.temperature[i] / 3 - 40 + offset;
      if (t < 0) {
        const p = i * 4;
        px[p] = 245;
        px[p + 1] = 248;
        px[p + 2] = 255;
        px[p + 3] = Math.min(200, -t * 40);
      }
    }
  }
  ctx.putImageData(img, 0, 0);
}
