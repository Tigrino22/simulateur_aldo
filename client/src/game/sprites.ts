// Petits personnages et animaux en pixel art 16×16, dessinés par le code
// (assets 100 % originaux). Toutes les variantes vivent dans un seul atlas,
// ce qui permet de les afficher par milliers avec un ParticleContainer.

import { Rectangle, Texture } from 'pixi.js';

const CELL = 16;
const OUTLINE: RGB = [29, 19, 12];

type RGB = [number, number, number];

export const SKINS: RGB[] = [
  [247, 224, 199],
  [233, 196, 160],
  [208, 160, 118],
  [170, 118, 80],
  [122, 80, 52],
  [84, 54, 36],
];
const HAIRS: RGB[] = [
  [36, 28, 24], // noir
  [74, 48, 30], // brun foncé
  [118, 78, 44], // châtain
  [150, 70, 36], // roux
  [214, 178, 104], // blond
  [196, 196, 200], // gris (anciens)
];
// Pelages variés pour distinguer les espèces au premier coup d'œil.
const HERB_RGB: RGB[] = [
  [150, 104, 62], // fauve
  [112, 74, 44], // brun
  [196, 170, 128], // crème
  [128, 120, 112], // gris
  [170, 84, 48], // roux
  [74, 56, 44], // sombre
  [210, 200, 186], // blanc cassé
  [140, 128, 70], // olive
];
const CARN_RGB: RGB[] = [
  [96, 96, 102], // loup gris
  [60, 54, 52], // noir
  [176, 112, 52], // fauve rayé
  [150, 140, 128], // gris clair
  [120, 66, 40], // roux sombre
  [208, 196, 172], // pâle
];
const CLOTH_BUCKETS = 12; // + 1 pour les nomades (peaux de bêtes)
const HERB_COLORS = 8;
const CARN_COLORS = 6;

function hslRgb(h: number, s: number, l: number): RGB {
  const a = s * Math.min(l, 1 - l);
  const f = (n: number) => {
    const k = (n + h * 12) % 12;
    return Math.round((l - a * Math.max(-1, Math.min(k - 3, 9 - k, 1))) * 255);
  };
  return [f(0), f(8), f(4)];
}

const shade = (c: RGB, k: number): RGB => [Math.min(255, c[0] * k), Math.min(255, c[1] * k), Math.min(255, c[2] * k)];

/** Petite toile de pixels avec contour automatique. */
class Pix {
  data = new Uint8ClampedArray(CELL * CELL * 4);
  set(x: number, y: number, c: RGB) {
    if (x < 0 || y < 0 || x >= CELL || y >= CELL) return;
    const p = (y * CELL + x) * 4;
    this.data[p] = c[0];
    this.data[p + 1] = c[1];
    this.data[p + 2] = c[2];
    this.data[p + 3] = 255;
  }
  rect(x0: number, y0: number, x1: number, y1: number, c: RGB) {
    for (let y = y0; y <= y1; y++) for (let x = x0; x <= x1; x++) this.set(x, y, c);
  }
  opaque(x: number, y: number) {
    if (x < 0 || y < 0 || x >= CELL || y >= CELL) return false;
    return this.data[(y * CELL + x) * 4 + 3] === 255;
  }
  outline() {
    const add: [number, number][] = [];
    for (let y = 0; y < CELL; y++)
      for (let x = 0; x < CELL; x++)
        if (!this.opaque(x, y) && (this.opaque(x - 1, y) || this.opaque(x + 1, y) || this.opaque(x, y - 1) || this.opaque(x, y + 1))) add.push([x, y]);
    for (const [x, y] of add) {
      const p = (y * CELL + x) * 4;
      this.data[p] = OUTLINE[0];
      this.data[p + 1] = OUTLINE[1];
      this.data[p + 2] = OUTLINE[2];
      this.data[p + 3] = 230;
    }
  }
}

function drawHuman(px: Pix, skin: RGB, hair: RGB, cloth: RGB, female: boolean, frame: number, nomad: boolean) {
  const clothD = shade(cloth, 0.72);
  const skinD = shade(skin, 0.82);
  const legs: RGB = nomad ? [92, 64, 40] : shade(cloth, 0.45);
  const feet: RGB = [58, 40, 26];
  // Jambes (deux poses de marche).
  if (frame === 0) {
    px.rect(6, 12, 7, 13, legs);
    px.rect(9, 12, 10, 13, legs);
    px.rect(6, 14, 7, 14, feet);
    px.rect(9, 14, 10, 14, feet);
  } else {
    px.rect(5, 12, 6, 13, legs);
    px.rect(10, 12, 11, 12, legs);
    px.rect(5, 14, 6, 14, feet);
    px.rect(10, 13, 11, 13, feet);
  }
  // Corps : tunique ou robe.
  px.rect(5, 7, 11, 11, cloth);
  px.rect(11, 7, 11, 11, clothD);
  if (female) {
    px.rect(4, 11, 12, 12, cloth);
    px.rect(12, 11, 12, 12, clothD);
  } else {
    px.rect(5, 10, 11, 10, nomad ? [70, 46, 28] : shade(cloth, 0.55)); // ceinture
  }
  // Bras qui se balancent.
  const la = frame === 0 ? 0 : 1;
  px.rect(4, 7, 4, 9 - la, cloth);
  px.set(4, 10 - la, skin);
  px.rect(12, 7, 12, 8 + la, clothD);
  px.set(12, 9 + la, skinD);
  // Tête.
  px.rect(6, 2, 10, 6, skin);
  px.rect(10, 3, 10, 6, skinD);
  px.set(7, 4, [30, 20, 14]);
  px.set(9, 4, [30, 20, 14]);
  // Cheveux.
  px.rect(6, 1, 10, 2, hair);
  px.set(6, 3, hair);
  px.set(10, 3, hair);
  if (female) {
    px.rect(5, 2, 5, 8, hair);
    px.rect(11, 2, 11, 8, hair);
    px.rect(6, 1, 10, 1, shade(hair, 1.15));
  }
  px.outline();
}

function drawAnimal(px: Pix, body: RGB, carnivore: boolean, frame: number) {
  const dark = shade(body, 0.68);
  const light = shade(body, 1.25);
  const hoof: RGB = [40, 30, 22];
  if (!carnivore) {
    // Herbivore : long cou, oreilles, petits bois.
    px.rect(3, 7, 10, 10, body);
    px.rect(3, 7, 10, 7, dark);
    px.rect(4, 10, 9, 10, light);
    px.rect(10, 4, 11, 8, body);
    px.rect(11, 3, 13, 5, body);
    px.set(13, 5, dark);
    px.set(12, 4, [20, 14, 10]);
    px.set(11, 2, dark);
    px.set(10, 1, [120, 96, 70]);
    px.set(12, 1, [120, 96, 70]);
    px.set(11, 0, [120, 96, 70]);
    px.set(2, 7, light); // queue claire
    const l = frame === 0 ? [4, 6, 8, 10] : [3, 6, 9, 10];
    const h = frame === 0 ? [13, 13, 13, 13] : [13, 12, 13, 12];
    l.forEach((x, i) => {
      px.rect(x, 11, x, h[i] - 1, dark);
      px.set(x, h[i], hoof);
    });
  } else {
    // Prédateur : corps bas, museau pointu, oreilles dressées, queue touffue.
    px.rect(3, 8, 11, 10, body);
    px.rect(3, 8, 11, 8, dark);
    px.rect(5, 10, 10, 10, light);
    px.rect(11, 6, 13, 9, body);
    px.rect(14, 8, 14, 8, dark);
    px.set(12, 7, [230, 200, 60]); // œil
    px.set(11, 5, dark);
    px.set(13, 5, dark);
    px.rect(14, 9, 14, 9, [240, 236, 226]); // croc
    px.rect(0, 6, 2, 7, body);
    px.set(0, 5, light);
    px.set(2, 8, body);
    const l = frame === 0 ? [4, 6, 9, 11] : [3, 6, 10, 11];
    const h = frame === 0 ? [13, 13, 13, 13] : [12, 13, 13, 12];
    l.forEach((x, i) => {
      px.rect(x, 11, x, h[i] - 1, dark);
      px.set(x, h[i], hoof);
    });
  }
  px.outline();
}

export class SpriteAtlas {
  readonly base: Texture;
  private human: Texture[] = [];
  private herb: Texture[] = [];
  private carn: Texture[] = [];
  private cols: number;

  constructor() {
    const humanCount = (CLOTH_BUCKETS + 1) * SKINS.length * HAIRS.length * 2 * 2;
    const animalCount = (HERB_COLORS + CARN_COLORS) * 2;
    const total = humanCount + animalCount;
    this.cols = Math.ceil(Math.sqrt(total));
    const rows = Math.ceil(total / this.cols);
    const canvas = document.createElement('canvas');
    canvas.width = this.cols * CELL;
    canvas.height = rows * CELL;
    const ctx = canvas.getContext('2d')!;
    let k = 0;
    const put = (px: Pix) => {
      const img = new ImageData(px.data, CELL, CELL);
      ctx.putImageData(img, (k % this.cols) * CELL, Math.floor(k / this.cols) * CELL);
      return k++;
    };
    const idx: number[] = [];
    for (let c = 0; c <= CLOTH_BUCKETS; c++) {
      const nomad = c === CLOTH_BUCKETS;
      const cloth: RGB = nomad ? [132, 96, 60] : hslRgb(c / CLOTH_BUCKETS, 0.48, 0.47);
      for (let s = 0; s < SKINS.length; s++)
        for (let h = 0; h < HAIRS.length; h++)
          for (let f = 0; f < 2; f++)
            for (let fr = 0; fr < 2; fr++) {
              const px = new Pix();
              drawHuman(px, SKINS[s], HAIRS[h], cloth, f === 1, fr, nomad);
              idx.push(put(px));
            }
    }
    const herbIdx: number[] = [];
    for (let c = 0; c < HERB_COLORS; c++) {
      const body = HERB_RGB[c];
      for (let fr = 0; fr < 2; fr++) {
        const px = new Pix();
        drawAnimal(px, body, false, fr);
        herbIdx.push(put(px));
      }
    }
    const carnIdx: number[] = [];
    for (let c = 0; c < CARN_COLORS; c++) {
      const body = CARN_RGB[c];
      for (let fr = 0; fr < 2; fr++) {
        const px = new Pix();
        drawAnimal(px, body, true, fr);
        carnIdx.push(put(px));
      }
    }
    this.base = Texture.from(canvas);
    this.base.source.scaleMode = 'nearest';
    const sub = (i: number) =>
      new Texture({ source: this.base.source, frame: new Rectangle((i % this.cols) * CELL, Math.floor(i / this.cols) * CELL, CELL, CELL) });
    this.human = idx.map(sub);
    this.herb = herbIdx.map(sub);
    this.carn = carnIdx.map(sub);
  }

  /** skin, hair : gènes 0..255 ; cloth : teinte 0..254, 255 = nomade. */
  humanFrame(skin: number, hair: number, cloth: number, female: boolean, elder: boolean, frame: number): Texture {
    const c = cloth === 255 ? CLOTH_BUCKETS : Math.min(CLOTH_BUCKETS - 1, Math.floor((cloth / 255) * CLOTH_BUCKETS));
    const s = Math.min(SKINS.length - 1, Math.floor((skin / 256) * SKINS.length));
    // Les peaux sombres ont plus souvent des cheveux sombres.
    let h = elder ? HAIRS.length - 1 : Math.min(4, Math.floor((hair / 256) * 5));
    if (!elder && s >= 3 && h > 1) h = 1;
    return this.human[((((c * SKINS.length + s) * HAIRS.length + h) * 2 + (female ? 1 : 0)) * 2) + frame];
  }

  animalFrame(species: number, carnivore: boolean, frame: number): Texture {
    if (carnivore) return this.carn[(species % CARN_COLORS) * 2 + frame];
    return this.herb[(species % HERB_COLORS) * 2 + frame];
  }
}
