import { Application, Container, Graphics, Particle, ParticleContainer, Sprite, Text, Texture } from 'pixi.js';
import { api, esc, timeAgo, type GameEvent, type Snapshot } from '../api';
import { SpriteAtlas } from './sprites';
import { paintSnow, paintVegetation, parseMap, renderTerrain, renderWaterGlints, type MapData } from './terrain';

type Tool = 'inspect' | 'spawn' | 'herbivores' | 'predators' | 'bless' | 'meteor';
type Overlay = 'villages' | 'cultures' | 'religions' | 'none';

const TOOLS: { id: Tool; icon: string; label: string; hint: string }[] = [
  { id: 'inspect', icon: '🔍', label: 'Observer', hint: 'Touchez un humain, un village ou le sol pour l’examiner.' },
  { id: 'spawn', icon: '🧑‍🤝‍🧑', label: 'Peupler', hint: 'Faites apparaître un groupe d’humains avec sa propre langue.' },
  { id: 'herbivores', icon: '🦌', label: 'Herbivores', hint: 'Une nouvelle espèce d’herbivores.' },
  { id: 'predators', icon: '🐺', label: 'Prédateurs', hint: 'Une nouvelle espèce de prédateurs.' },
  { id: 'bless', icon: '🌧️', label: 'Pluie bénie', hint: 'Rend la terre fertile. Les témoins peuvent y voir un miracle.' },
  { id: 'meteor', icon: '☄️', label: 'Météorite', hint: 'Creuse un cratère. Terrifiant pour les peuples voisins.' },
];

const SPEEDS = [0, 1, 2, 5, 10, 25];

const KIND_ICON: Record<string, string> = {
  monde: '🌍', peuple: '🧑‍🤝‍🧑', village: '🏘️', culture: '🎭', religion: '⛩️', technologie: '💡', 'âge': '🏛️',
  mutation: '🧬', espèce: '🐾', extinction: '💀', chef: '👑', mort: '⚰️', catastrophe: '☄️', pouvoir: '✨', sauvegarde: '💾',
};

interface Ent {
  p: Particle;
  x0: number;
  y0: number;
  x1: number;
  y1: number;
  seen: number;
  /** Variante de sprite (sans l'image d'animation). */
  look: number;
  sc: number;
  moving: boolean;
}

interface VillageInfo {
  id: number;
  name: string;
  x: number;
  y: number;
  pop: number;
  food: number;
  houses: number;
  hue: number;
  radius: number;
  age: number;
  culture: number | null;
  religion: number | null;
}

interface Meta {
  type: 'meta';
  tick: number;
  year: number;
  season: string;
  speed: number;
  population: number;
  animals: number;
  generation: number;
  age: string;
  mapVersion: number;
  villages: VillageInfo[];
  species: { id: number; name: string; count: number; carnivore: boolean; hue: number }[];
  religions: { id: number; name: string; followers: number; hue: number; deity: string }[];
  cultures: { id: number; name: string; hue: number; description: string }[];
  languages: number;
  events: GameEvent[];
}

interface StatPoint {
  year: number;
  humans: number;
  animals: number;
  villages: number;
  species: number;
  religions: number;
  max_age: number;
}

function hsl(h: number, s: number, l: number): number {
  const a = s * Math.min(l, 1 - l);
  const f = (n: number) => {
    const k = (n + h * 12) % 12;
    return l - a * Math.max(-1, Math.min(k - 3, 9 - k, 1));
  };
  return (Math.round(f(0) * 255) << 16) | (Math.round(f(8) * 255) << 8) | Math.round(f(4) * 255);
}

const hex = (c: number) => '#' + c.toString(16).padStart(6, '0');


export class Game {
  private root: HTMLElement;
  private worldId: number;
  private worldName: string;
  private onExit: () => void;
  private app = new Application();
  private world = new Container();
  private map!: MapData;
  private S = 3; // pixels par tuile
  private terrainSprite?: Sprite;
  private vegCanvas = document.createElement('canvas');
  private vegSprite?: Sprite;
  private snowCanvas = document.createElement('canvas');
  private snowSprite?: Sprite;
  private glints?: Sprite;
  private territories = new Graphics();
  private housesLayer = new Container();
  private labelsLayer = new Container();
  private marks = new Graphics();
  private humansPC!: ParticleContainer;
  private animalsPC!: ParticleContainer;
  private atlas!: SpriteAtlas;
  private animPhase = 0;
  private animAt = 0;
  private humans = new Map<number, Ent>();
  private animals = new Map<number, Ent>();
  private humanFlags = new Map<number, number>();
  private lastEntityAt = 0;
  private ws?: WebSocket;
  private closed = false;
  private meta?: Meta;
  private history: StatPoint[] = [];
  private events = new Map<number, GameEvent>();
  private tool: Tool = 'inspect';
  private overlay: Overlay = 'villages';
  private villageGfx = new Map<number, { g: Graphics; label: Text; key: string; pop: number }>();
  private followId: number | null = null;
  private selected: { kind: 'human' | 'village'; id: number } | null = null;
  private tab = 'inspect';
  private snowPhase = -1;
  private lastSnowAt = 0;
  private mapVersion = 0;
  private retry = 0;
  private inspectTimer = 0;
  private pointers = new Map<number, { x: number; y: number }>();
  private drag = { active: false, moved: false, sx: 0, sy: 0, wx: 0, wy: 0, pinch: 0, scale: 1 };

  constructor(root: HTMLElement, worldId: number, worldName: string, onExit: () => void) {
    this.root = root;
    this.worldId = worldId;
    this.worldName = worldName;
    this.onExit = onExit;
  }

  async start() {
    this.root.innerHTML = this.layoutHtml();
    this.bindUi();
    const host = this.root.querySelector<HTMLDivElement>('#stage')!;
    await this.app.init({ resizeTo: host, background: '#0d1a2b', antialias: true, autoDensity: true, resolution: Math.min(window.devicePixelRatio || 1, 2) });
    host.appendChild(this.app.canvas);
    this.atlas = new SpriteAtlas();
    const dyn = { position: true, color: false, vertex: true, uvs: true, rotation: false };
    this.humansPC = new ParticleContainer({ texture: this.atlas.base, dynamicProperties: dyn });
    this.animalsPC = new ParticleContainer({ texture: this.atlas.base, dynamicProperties: dyn });
    this.app.stage.addChild(this.world);
    await this.loadMap();
    this.app.ticker.add(() => this.frame());
    this.bindPointer();
    this.connect();
    this.loadChronicle();
  }

  destroy() {
    this.closed = true;
    this.ws?.close();
    window.removeEventListener('keydown', this.onKey);
    this.app.destroy(true, { children: true, texture: true });
  }

  // ---------------------------------------------------------------- Interface

  private layoutHtml() {
    return `
    <div class="game">
      <header class="topbar">
        <button class="ghost icon" id="back" title="Mes mondes">←</button>
        <div class="title"><b>${esc(this.worldName)}</b><span id="date" class="muted">…</span></div>
        <div class="stats-inline" id="inline"></div>
        <div class="speeds" id="speeds">
          ${SPEEDS.map((s) => `<button data-speed="${s}">${s === 0 ? '⏸' : '×' + s}</button>`).join('')}
        </div>
        <button class="primary small" id="quicksave">💾 Sauvegarder</button>
      </header>
      <div id="stage" class="stage"></div>
      <div class="hint" id="hint"></div>
      <nav class="toolbar" id="tools">
        ${TOOLS.map((t) => `<button data-tool="${t.id}" class="${t.id === this.tool ? 'on' : ''}" title="${t.hint}"><span>${t.icon}</span><small>${t.label}</small></button>`).join('')}
        <select id="overlay" title="Calque de la carte">
          <option value="villages">Calque : villages</option>
          <option value="cultures">Calque : cultures</option>
          <option value="religions">Calque : religions</option>
          <option value="none">Calque : aucun</option>
        </select>
      </nav>
      <aside class="panel" id="panel">
        <button class="panel-toggle" id="panel-toggle" aria-label="Afficher le panneau">▤</button>
        <div class="panel-tabs">
          <button data-tab="inspect" class="on">Examiner</button>
          <button data-tab="chronicle">Chronique</button>
          <button data-tab="peoples">Peuples</button>
          <button data-tab="stats">Évolution</button>
          <button data-tab="saves">Sauvegardes</button>
        </div>
        <div class="panel-body" id="panel-body"></div>
      </aside>
      <div class="toast" id="toast" hidden></div>
    </div>`;
  }

  private $(sel: string) {
    return this.root.querySelector<HTMLElement>(sel)!;
  }

  private toast(msg: string) {
    const t = this.$('#toast');
    t.textContent = msg;
    t.hidden = false;
    clearTimeout((t as any)._h);
    (t as any)._h = setTimeout(() => (t.hidden = true), 3200);
  }

  private onKey = (e: KeyboardEvent) => {
    if ((e.target as HTMLElement).tagName === 'INPUT') return;
    if (e.key === ' ') {
      this.send({ cmd: 'speed', value: this.meta?.speed ? 0 : 1 });
      e.preventDefault();
    }
    const n = Number(e.key);
    if (n >= 1 && n <= TOOLS.length) this.setTool(TOOLS[n - 1].id);
  };

  private bindUi() {
    this.$('#back').addEventListener('click', () => this.onExit());
    this.root.querySelectorAll<HTMLButtonElement>('[data-speed]').forEach((b) =>
      b.addEventListener('click', () => this.send({ cmd: 'speed', value: Number(b.dataset.speed) })),
    );
    this.root.querySelectorAll<HTMLButtonElement>('[data-tool]').forEach((b) => b.addEventListener('click', () => this.setTool(b.dataset.tool as Tool)));
    this.root.querySelectorAll<HTMLButtonElement>('[data-tab]').forEach((b) =>
      b.addEventListener('click', () => {
        this.tab = b.dataset.tab!;
        this.root.querySelectorAll('[data-tab]').forEach((x) => x.classList.toggle('on', x === b));
        this.$('#panel').classList.add('open');
        this.renderPanel();
      }),
    );
    this.$('#panel-toggle').addEventListener('click', () => this.$('#panel').classList.toggle('open'));
    const touched = () => (this.panelTouchedAt = performance.now());
    this.$('#panel-body').addEventListener('touchstart', touched, { passive: true });
    this.$('#panel-body').addEventListener('scroll', touched, { passive: true });
    const ov = this.$('#overlay') as HTMLSelectElement;
    ov.addEventListener('change', () => {
      this.overlay = ov.value as Overlay;
      this.villageGfx.forEach((v) => (v.key = ''));
    });
    this.$('#quicksave').addEventListener('click', () => this.quickSave());
    window.addEventListener('keydown', this.onKey);
    this.renderPanel();
    this.setTool('inspect');
  }

  private setTool(t: Tool) {
    this.tool = t;
    this.root.querySelectorAll('[data-tool]').forEach((b) => b.classList.toggle('on', (b as HTMLElement).dataset.tool === t));
    this.$('#hint').textContent = TOOLS.find((x) => x.id === t)!.hint;
  }

  private async quickSave() {
    const y = this.meta?.year ?? 0;
    const name = `An ${y}`;
    try {
      await api.save(this.worldId, name);
      this.toast(`Monde sauvegardé (« ${name} »).`);
      if (this.tab === 'saves') this.renderPanel();
    } catch (e) {
      this.toast((e as Error).message);
    }
  }

  // ---------------------------------------------------------------- Carte

  private async loadMap() {
    const buf = await api.map(this.worldId);
    this.map = parseMap(buf);
    const size = Math.max(this.map.width, this.map.height);
    this.S = size <= 256 ? 4 : size <= 384 ? 3 : 2;
    const S = this.S;
    const terrain = renderTerrain(this.map, S);
    if (this.terrainSprite) {
      this.terrainSprite.texture.destroy(true);
      this.terrainSprite.texture = Texture.from(terrain);
      return;
    }
    this.terrainSprite = new Sprite(Texture.from(terrain));
    this.glints = new Sprite(Texture.from(renderWaterGlints(this.map, S)));
    this.glints.alpha = 0.4;
    this.vegCanvas.width = this.map.width;
    this.vegCanvas.height = this.map.height;
    this.vegSprite = new Sprite(Texture.from(this.vegCanvas));
    this.vegSprite.scale.set(S);
    this.snowCanvas.width = this.map.width;
    this.snowCanvas.height = this.map.height;
    this.snowSprite = new Sprite(Texture.from(this.snowCanvas));
    this.snowSprite.scale.set(S);
    this.world.addChild(this.terrainSprite, this.glints, this.vegSprite, this.snowSprite, this.territories, this.housesLayer, this.animalsPC, this.humansPC, this.marks, this.labelsLayer);
    // Vue initiale : toute la carte.
    this.fitView();
  }

  private fitView() {
    const sw = this.app.screen.width;
    const sh = this.app.screen.height;
    const W = this.map.width * this.S;
    const H = this.map.height * this.S;
    const sc = Math.min(sw / W, sh / H) * 0.98;
    this.world.scale.set(sc);
    this.world.position.set((sw - W * sc) / 2, (sh - H * sc) / 2);
  }

  private centerOn(x: number, y: number, zoom?: number) {
    if (zoom) this.world.scale.set(zoom);
    const sc = this.world.scale.x;
    this.world.position.set(this.app.screen.width / 2 - x * this.S * sc, this.app.screen.height / 2 - y * this.S * sc);
  }

  private bindPointer() {
    const el = this.app.canvas;
    el.style.touchAction = 'none';
    el.addEventListener('pointerdown', (e) => {
      el.setPointerCapture(e.pointerId);
      this.pointers.set(e.pointerId, { x: e.offsetX, y: e.offsetY });
      if (this.pointers.size === 1) {
        this.drag = { ...this.drag, active: true, moved: false, sx: e.offsetX, sy: e.offsetY, wx: this.world.x, wy: this.world.y };
      } else if (this.pointers.size === 2) {
        const [a, b] = [...this.pointers.values()];
        this.drag.pinch = Math.hypot(a.x - b.x, a.y - b.y);
        this.drag.scale = this.world.scale.x;
        this.drag.moved = true;
      }
    });
    el.addEventListener('pointermove', (e) => {
      if (!this.pointers.has(e.pointerId)) return;
      this.pointers.set(e.pointerId, { x: e.offsetX, y: e.offsetY });
      if (this.pointers.size === 2) {
        const [a, b] = [...this.pointers.values()];
        const d = Math.hypot(a.x - b.x, a.y - b.y);
        this.zoomAt((a.x + b.x) / 2, (a.y + b.y) / 2, (this.drag.scale * d) / Math.max(1, this.drag.pinch));
        return;
      }
      if (!this.drag.active) return;
      const dx = e.offsetX - this.drag.sx;
      const dy = e.offsetY - this.drag.sy;
      if (Math.abs(dx) + Math.abs(dy) > 5) {
        this.drag.moved = true;
        this.followId = null;
      }
      if (this.drag.moved) this.world.position.set(this.drag.wx + dx, this.drag.wy + dy);
    });
    const up = (e: PointerEvent) => {
      const wasSingle = this.pointers.size === 1;
      this.pointers.delete(e.pointerId);
      if (this.pointers.size === 1) {
        const [p] = [...this.pointers.values()];
        this.drag = { ...this.drag, sx: p.x, sy: p.y, wx: this.world.x, wy: this.world.y };
      }
      if (wasSingle && this.drag.active && !this.drag.moved) this.click(e.offsetX, e.offsetY);
      if (this.pointers.size === 0) this.drag.active = false;
    };
    el.addEventListener('pointerup', up);
    el.addEventListener('pointercancel', (e) => {
      this.pointers.delete(e.pointerId);
      this.drag.active = false;
    });
    el.addEventListener(
      'wheel',
      (e) => {
        e.preventDefault();
        this.zoomAt(e.offsetX, e.offsetY, this.world.scale.x * Math.exp(-e.deltaY * 0.0015));
      },
      { passive: false },
    );
  }

  private zoomAt(sx: number, sy: number, scale: number) {
    const min = Math.min(this.app.screen.width / (this.map.width * this.S), this.app.screen.height / (this.map.height * this.S)) * 0.5;
    scale = Math.max(min, Math.min(12, scale));
    const wx = (sx - this.world.x) / this.world.scale.x;
    const wy = (sy - this.world.y) / this.world.scale.y;
    this.world.scale.set(scale);
    this.world.position.set(sx - wx * scale, sy - wy * scale);
  }

  private screenToTile(sx: number, sy: number) {
    return { x: (sx - this.world.x) / this.world.scale.x / this.S, y: (sy - this.world.y) / this.world.scale.y / this.S };
  }

  private click(sx: number, sy: number) {
    const { x, y } = this.screenToTile(sx, sy);
    if (x < 0 || y < 0 || x >= this.map.width || y >= this.map.height) return;
    switch (this.tool) {
      case 'spawn':
        this.send({ cmd: 'spawn', x, y, count: 10 });
        break;
      case 'herbivores':
        this.send({ cmd: 'animals', x, y, carnivore: false });
        break;
      case 'predators':
        this.send({ cmd: 'animals', x, y, carnivore: true });
        break;
      case 'bless':
        this.send({ cmd: 'bless', x, y });
        break;
      case 'meteor':
        this.send({ cmd: 'meteor', x, y });
        this.shake = 18;
        break;
      default:
        this.inspectAt(x, y);
    }
  }

  private shake = 0;
  private panelTouchedAt = 0;
  private peoplesAt = 0;

  private inspectAt(x: number, y: number) {
    // Humain le plus proche (à moins d'une tuile et demie, adapté au zoom).
    const reach = Math.max(1.2, 6 / (this.world.scale.x * this.S));
    let best: number | null = null;
    let bd = reach * reach;
    for (const [id, e] of this.humans) {
      const d = (e.p.x / this.S - x) ** 2 + (e.p.y / this.S - y) ** 2;
      if (d < bd) {
        bd = d;
        best = id;
      }
    }
    if (best !== null) {
      this.select('human', best);
      return;
    }
    const v = this.meta?.villages.find((v) => (v.x - x) ** 2 + (v.y - y) ** 2 < Math.max(9, v.radius * v.radius * 0.6));
    if (v) {
      this.select('village', v.id);
      return;
    }
    this.selected = null;
    this.send({ cmd: 'inspect', kind: 'tile', x, y });
    this.openTab('inspect');
  }

  private select(kind: 'human' | 'village', id: number) {
    this.selected = { kind, id };
    this.send({ cmd: 'inspect', kind, id });
    this.openTab('inspect');
  }

  private openTab(tab: string) {
    this.tab = tab;
    this.root.querySelectorAll('[data-tab]').forEach((x) => x.classList.toggle('on', (x as HTMLElement).dataset.tab === tab));
    this.$('#panel').classList.add('open');
  }

  // ---------------------------------------------------------------- Réseau

  private send(msg: unknown) {
    if (this.ws?.readyState === WebSocket.OPEN) this.ws.send(JSON.stringify(msg));
  }

  private connect() {
    const proto = location.protocol === 'https:' ? 'wss' : 'ws';
    const ws = new WebSocket(`${proto}://${location.host}/ws/worlds/${this.worldId}`);
    ws.binaryType = 'arraybuffer';
    this.ws = ws;
    ws.onopen = () => {
      this.retry = 0;
    };
    ws.onmessage = (m) => {
      if (typeof m.data === 'string') this.onJson(JSON.parse(m.data));
      else this.onBinary(m.data as ArrayBuffer);
    };
    ws.onclose = () => {
      if (this.closed) return;
      this.retry++;
      this.toast('Connexion perdue, reconnexion…');
      setTimeout(() => this.connect(), Math.min(10000, 500 * 2 ** this.retry));
    };
  }

  private onBinary(buf: ArrayBuffer) {
    const kind = new Uint8Array(buf, 0, 1)[0];
    if (kind === 1) this.onEntities(buf);
    else if (kind === 3) {
      const ctx = this.vegCanvas.getContext('2d')!;
      paintVegetation(ctx, this.map, new Uint8Array(buf, 1));
      this.vegSprite?.texture.source.update();
    }
  }

  private humanTexture(look: number, frame: number) {
    const skin = look & 0xff;
    const hair = (look >> 8) & 0xff;
    const cloth = (look >> 16) & 0xff;
    const flags = (look >>> 24) & 0xff;
    return this.atlas.humanFrame(skin, hair, cloth, (flags & 1) !== 0, (flags & 32) !== 0, frame);
  }

  private onEntities(buf: ArrayBuffer) {
    const dv = new DataView(buf);
    const nh = dv.getUint32(5, true);
    const na = dv.getUint32(9, true);
    let o = 13;
    const S = this.S;
    const stamp = performance.now();
    this.lastEntityAt = stamp;
    this.humanFlags.clear();
    // Un personnage mesure environ une tuile et demie.
    const base = (S * 1.5) / 16;
    for (let i = 0; i < nh; i++) {
      const id = dv.getUint32(o, true);
      const x = (dv.getUint16(o + 4, true) / 32) * S;
      const y = (dv.getUint16(o + 6, true) / 32) * S;
      const skin = dv.getUint8(o + 8);
      const flags = dv.getUint8(o + 9);
      const hair = dv.getUint8(o + 10);
      const cloth = dv.getUint8(o + 11);
      o += 14;
      this.humanFlags.set(id, flags);
      const look = (skin | (hair << 8) | (cloth << 16) | ((flags & 33) << 24)) >>> 0;
      const sc = flags & 2 ? base * 0.65 : base;
      let e = this.humans.get(id);
      if (!e) {
        const p = new Particle({ texture: this.humanTexture(look, 0), x, y, anchorX: 0.5, anchorY: 0.9, scaleX: sc, scaleY: sc });
        this.humansPC.addParticle(p);
        e = { p, x0: x, y0: y, x1: x, y1: y, seen: stamp, look, sc, moving: false };
        this.humans.set(id, e);
      } else {
        e.x0 = e.p.x;
        e.y0 = e.p.y;
        e.x1 = x;
        e.y1 = y;
        e.seen = stamp;
        if (e.look !== look) {
          e.look = look;
          e.p.texture = this.humanTexture(look, 0);
        }
        e.sc = sc;
      }
      e.moving = Math.abs(e.x1 - e.x0) + Math.abs(e.y1 - e.y0) > S * 0.05;
      const dir = e.x1 < e.x0 - 0.01 ? -1 : e.x1 > e.x0 + 0.01 ? 1 : Math.sign(e.p.scaleX) || 1;
      e.p.scaleX = dir * sc;
      e.p.scaleY = sc;
    }
    for (const [id, e] of this.humans) {
      if (e.seen !== stamp) {
        this.humansPC.removeParticle(e.p);
        this.humans.delete(id);
      }
    }
    for (let i = 0; i < na; i++) {
      const id = dv.getUint32(o, true);
      const x = (dv.getUint16(o + 4, true) / 32) * S;
      const y = (dv.getUint16(o + 6, true) / 32) * S;
      const sp = dv.getUint16(o + 8, true);
      const sz = dv.getUint8(o + 11);
      o += 12;
      const carn = (sz & 0x80) !== 0;
      const size = (sz & 0x7f) / 127;
      const sc = base * (carn ? 0.5 + size * 0.4 : 0.38 + size * 0.35);
      const look = (sp << 1) | (carn ? 1 : 0);
      let e = this.animals.get(id);
      if (!e) {
        const p = new Particle({ texture: this.atlas.animalFrame(sp, carn, 0), x, y, anchorX: 0.5, anchorY: 0.85, scaleX: sc, scaleY: sc });
        this.animalsPC.addParticle(p);
        e = { p, x0: x, y0: y, x1: x, y1: y, seen: stamp, look, sc, moving: false };
        this.animals.set(id, e);
      } else {
        e.x0 = e.p.x;
        e.y0 = e.p.y;
        e.x1 = x;
        e.y1 = y;
        e.seen = stamp;
        if (e.look !== look) {
          e.look = look;
          e.p.texture = this.atlas.animalFrame(sp, carn, 0);
        }
      }
      e.moving = Math.abs(e.x1 - e.x0) + Math.abs(e.y1 - e.y0) > S * 0.05;
      // Les animaux regardent dans le sens de la marche (dessinés tournés vers la droite).
      const dir = e.x1 < e.x0 - 0.01 ? -1 : e.x1 > e.x0 + 0.01 ? 1 : Math.sign(e.p.scaleX) || 1;
      e.p.scaleX = dir * sc;
      e.p.scaleY = sc;
    }
    for (const [id, e] of this.animals) {
      if (e.seen !== stamp) {
        this.animalsPC.removeParticle(e.p);
        this.animals.delete(id);
      }
    }
  }

  private onJson(msg: any) {
    switch (msg.type) {
      case 'meta':
        this.onMeta(msg as Meta);
        break;
      case 'history':
        this.history = (msg.history as StatPoint[]).slice().reverse();
        if (this.tab === 'stats') this.renderPanel();
        break;
      case 'human':
      case 'village':
      case 'tile':
        if (this.tab === 'inspect') this.renderInspect(msg);
        break;
    }
  }

  private async loadChronicle() {
    try {
      const r = await api.chronicle(this.worldId);
      for (const e of r.events) this.events.set(e.seq, e);
      if (this.tab === 'chronicle') this.renderPanel();
    } catch {
      /* le flux temps réel prendra le relais */
    }
  }

  private onMeta(m: Meta) {
    const first = !this.meta;
    this.meta = m;
    let fresh: GameEvent[] = [];
    for (const e of m.events) {
      if (!this.events.has(e.seq)) {
        this.events.set(e.seq, e);
        if (!first) fresh.push(e);
      }
    }
    if (this.events.size > 800) {
      const keys = [...this.events.keys()].sort((a, b) => a - b);
      for (const k of keys.slice(0, keys.length - 800)) this.events.delete(k);
    }
    const important = fresh.filter((e) => ['religion', 'technologie', 'âge', 'catastrophe', 'mutation', 'culture'].includes(e.kind) || (e.kind === 'village' && e.text.startsWith('Premier')));
    if (important.length) this.toast(important[important.length - 1].text);
    if (m.mapVersion !== this.mapVersion) {
      if (this.mapVersion) this.loadMap();
      this.mapVersion = m.mapVersion;
    }
    this.$('#date').textContent = `An ${m.year} · ${m.season} · ${m.age}`;
    this.$('#inline').innerHTML = `
      <span title="Humains">🧑 ${m.population}</span>
      <span title="Villages">🏘️ ${m.villages.length}</span>
      <span title="Espèces animales vivantes">🐾 ${m.species.length}</span>
      <span title="Religions vivantes">⛩️ ${m.religions.length}</span>
      <span title="Génération la plus avancée">🧬 G${m.generation}</span>`;
    this.root.querySelectorAll<HTMLButtonElement>('[data-speed]').forEach((b) => b.classList.toggle('on', Number(b.dataset.speed) === m.speed));
    this.drawVillages();
    // Les listes ne sont rafraîchies que si le joueur n'est pas en train de les manipuler.
    const busy = this.$('#panel').matches(':hover') || performance.now() - this.panelTouchedAt < 4000;
    if (!busy) {
      if (this.tab === 'chronicle' && fresh.length) this.renderPanel();
      if (this.tab === 'peoples' && performance.now() - this.peoplesAt > 4000) {
        this.peoplesAt = performance.now();
        this.renderPanel();
      }
    }
    // Rafraîchit la fiche ouverte toutes les 2 secondes.
    if (this.selected && this.tab === 'inspect' && performance.now() - this.inspectTimer > 2000) {
      this.inspectTimer = performance.now();
      this.send({ cmd: 'inspect', kind: this.selected.kind, id: this.selected.id });
    }
  }

  // ---------------------------------------------------------------- Rendu

  private villageColor(v: VillageInfo): number {
    const m = this.meta!;
    if (this.overlay === 'cultures') {
      const c = m.cultures.find((c) => c.id === v.culture);
      return c ? hsl(c.hue, 0.65, 0.5) : 0x999999;
    }
    if (this.overlay === 'religions') {
      const r = m.religions.find((r) => r.id === v.religion);
      return r ? hsl(r.hue, 0.7, 0.55) : 0x777777;
    }
    return hsl(v.hue, 0.55, 0.55);
  }

  private drawVillages() {
    const m = this.meta!;
    const S = this.S;
    this.territories.clear();
    const alive = new Set<number>();
    for (const v of m.villages) {
      alive.add(v.id);
      const color = this.villageColor(v);
      if (this.overlay !== 'none') {
        this.territories.circle(v.x * S, v.y * S, v.radius * S * 1.25).fill({ color, alpha: 0.16 }).stroke({ color, alpha: 0.6, width: 1.2 });
      }
      const key = `${Math.min(v.houses, 40)}-${v.age}`;
      let vg = this.villageGfx.get(v.id);
      if (!vg) {
        const g = new Graphics();
        const label = new Text({ text: '', style: { fontFamily: 'Georgia, serif', fontSize: 28, fill: 0xfff6e0, stroke: { color: 0x1b140c, width: 5 }, fontWeight: '600' } });
        label.anchor.set(0.5, 1);
        label.scale.set(0.25);
        this.housesLayer.addChild(g);
        this.labelsLayer.addChild(label);
        vg = { g, label, key: '', pop: 0 };
        this.villageGfx.set(v.id, vg);
      }
      if (vg.key !== key) {
        vg.key = key;
        this.drawHouses(vg.g, v);
      }
      vg.pop = v.pop;
      if (vg.label.text !== `${v.name} · ${v.pop}`) vg.label.text = `${v.name} · ${v.pop}`;
      vg.label.position.set(v.x * S, (v.y - v.radius * 0.5 - 1) * S);
    }
    for (const [id, vg] of this.villageGfx) {
      if (!alive.has(id)) {
        vg.g.destroy();
        vg.label.destroy();
        this.villageGfx.delete(id);
      }
    }
  }

  /** Maisons dessinées à la main : leur style suit l'âge technologique du village. */
  private drawHouses(g: Graphics, v: VillageInfo) {
    g.clear();
    const S = this.S;
    let seed = v.id * 2654435761;
    const rnd = () => ((seed = (seed * 1103515245 + 12345) >>> 0) / 4294967296);
    const n = Math.min(v.houses, 40);
    const roofs = [0x7a5a35, 0x8a6236, 0x9b4a2c, 0x8e3b2a, 0x5b4b6a, 0x7a3428, 0x55565c, 0x3c4048, 0x2f3540];
    const walls = [0x9c7b50, 0xb89466, 0xd2b48c, 0xcdb896, 0xd8cfc0, 0xe0d4bc, 0x9a8f86, 0xbfc4c8, 0xdfe6ea];
    const age = Math.min(8, v.age);
    for (let i = 0; i < n; i++) {
      const a = i * 2.399 + rnd() * 0.5;
      const r = Math.sqrt(i + 0.5) * 1.15 + rnd() * 0.4;
      const x = (v.x + Math.cos(a) * r) * S;
      const y = (v.y + Math.sin(a) * r) * S;
      const w = S * (0.9 + rnd() * 0.4) * (age >= 6 ? 1.3 : 1);
      if (age === 0) {
        // Huttes rondes.
        g.circle(x, y, w * 0.55).fill(0x8a6a40).stroke({ color: 0x3a2a18, width: 0.6 });
        g.circle(x, y - w * 0.1, w * 0.25).fill(0x6a4a28);
      } else {
        g.rect(x - w / 2, y - w * 0.3, w, w * 0.6).fill(walls[age]).stroke({ color: 0x2a2018, width: 0.5 });
        g.poly([x - w * 0.62, y - w * 0.28, x, y - w * 0.85, x + w * 0.62, y - w * 0.28]).fill(roofs[age]).stroke({ color: 0x2a2018, width: 0.5 });
      }
    }
    // Place centrale / feu de camp.
    g.circle(v.x * S, v.y * S, S * 0.45).fill(age >= 7 ? 0xfff2a8 : 0xffa040);
  }

  private frame() {
    if (!this.map) return;
    const now = performance.now();
    const k = Math.min(1, (now - this.lastEntityAt) / 210);
    // Animation de marche : deux images, en alternance.
    const flip = now - this.animAt > 180;
    if (flip) {
      this.animAt = now;
      this.animPhase ^= 1;
    }
    for (const [id, e] of this.humans) {
      e.p.x = e.x0 + (e.x1 - e.x0) * k;
      e.p.y = e.y0 + (e.y1 - e.y0) * k;
      if (flip) e.p.texture = this.humanTexture(e.look, e.moving && k < 1 ? this.animPhase ^ (id & 1) : 0);
    }
    for (const [id, e] of this.animals) {
      e.p.x = e.x0 + (e.x1 - e.x0) * k;
      e.p.y = e.y0 + (e.y1 - e.y0) * k;
      if (flip) e.p.texture = this.atlas.animalFrame(e.look >> 1, (e.look & 1) === 1, e.moving && k < 1 ? this.animPhase ^ (id & 1) : 0);
    }
    // Les humains rapetissent moins quand on dézoome, pour rester visibles.
    const z = this.world.scale.x;
    this.labelsLayer.visible = true;
    const minPop = z * this.S > 6 ? 0 : z * this.S > 3 ? 8 : z * this.S > 1.8 ? 25 : 60;
    const ls = Math.max(0.12, Math.min(0.6, 0.45 / ((z * this.S) / 3)));
    for (const vg of this.villageGfx.values()) {
      vg.label.scale.set(ls);
      vg.label.visible = vg.pop >= minPop;
    }
    this.animalsPC.alpha = z * this.S > 0.9 ? 1 : 0.6;

    // Chefs et sélection.
    this.marks.clear();
    const S = this.S;
    for (const [id, f] of this.humanFlags) {
      if (f & 8) {
        const e = this.humans.get(id);
        if (e) {
          // Petite couronne au-dessus de la tête du chef.
          const cx = e.p.x;
          const cy = e.p.y - e.sc * 15.5;
          const w = e.sc * 3;
          this.marks.poly([cx - w, cy, cx - w, cy - w, cx - w / 2, cy - w / 2, cx, cy - w * 1.2, cx + w / 2, cy - w / 2, cx + w, cy - w, cx + w, cy]).fill(0xffd34d).stroke({ color: 0x5a3a08, width: e.sc * 0.6 });
        }
      }
    }
    if (this.selected?.kind === 'human') {
      const e = this.humans.get(this.selected.id);
      if (e) {
        const pulse = 1 + Math.sin(now / 200) * 0.15;
        this.marks.ellipse(e.p.x, e.p.y, S * 0.9 * pulse, S * 0.45 * pulse).stroke({ color: 0xffffff, width: 1, alpha: 0.9 });
        if (this.followId === this.selected.id) this.centerOn(e.p.x / S, e.p.y / S);
      }
    }
    // Scintillement de l'eau.
    if (this.glints) {
      this.glints.alpha = 0.25 + Math.sin(now / 900) * 0.15;
      this.glints.x = Math.sin(now / 2300) * this.S * 0.4;
    }
    // Neige saisonnière.
    if (this.meta && now - this.lastSnowAt > 1500) {
      const phase = (this.meta.tick % 48) / 48;
      const q = Math.round(phase * 8) / 8;
      if (q !== this.snowPhase) {
        this.snowPhase = q;
        this.lastSnowAt = now;
        paintSnow(this.snowCanvas.getContext('2d')!, this.map, q);
        this.snowSprite?.texture.source.update();
      }
    }
    if (this.shake > 0) {
      this.app.stage.position.set((Math.random() - 0.5) * this.shake, (Math.random() - 0.5) * this.shake);
      this.shake *= 0.88;
      if (this.shake < 0.5) {
        this.shake = 0;
        this.app.stage.position.set(0, 0);
      }
    }
  }

  // ---------------------------------------------------------------- Panneau

  private renderPanel() {
    const body = this.$('#panel-body');
    const keep = body.scrollTop;
    requestAnimationFrame(() => (body.scrollTop = keep));
    if (this.tab === 'inspect') {
      if (!body.dataset.filled) body.innerHTML = `<p class="muted">Choisis l’outil 🔍 puis touche un humain, un village ou le sol.<br><br>Pour commencer, prends l’outil 🧑‍🤝‍🧑 <b>Peupler</b> et touche une terre verte près d’une rivière.</p>`;
      return;
    }
    body.dataset.filled = '';
    if (this.tab === 'chronicle') return this.renderChronicle(body);
    if (this.tab === 'peoples') return this.renderPeoples(body);
    if (this.tab === 'stats') return this.renderStats(body);
    if (this.tab === 'saves') return this.renderSaves(body);
  }

  private renderChronicle(body: HTMLElement) {
    const list = [...this.events.values()].sort((a, b) => b.seq - a.seq).slice(0, 300);
    body.innerHTML = `<ol class="chronicle">${list
      .map(
        (e) => `<li data-x="${e.x}" data-y="${e.y}"><span class="ico">${KIND_ICON[e.kind] ?? '•'}</span><div><small>An ${Math.floor(e.tick / 48)}</small><p>${esc(e.text)}</p></div></li>`,
      )
      .join('')}</ol>`;
    body.querySelectorAll<HTMLLIElement>('li').forEach((li) =>
      li.addEventListener('click', () => {
        const x = Number(li.dataset.x);
        const y = Number(li.dataset.y);
        if (x || y) this.centerOn(x, y, Math.max(this.world.scale.x, 3 / this.S * 1.5));
      }),
    );
  }

  private renderPeoples(body: HTMLElement) {
    const m = this.meta;
    if (!m) return;
    const vill = [...m.villages].sort((a, b) => b.pop - a.pop);
    body.innerHTML = `
      <h3>Villages (${m.villages.length})</h3>
      <ul class="rows">${vill.slice(0, 40).map((v) => `<li data-v="${v.id}"><span class="sw" style="background:${hex(hsl(v.hue, 0.55, 0.55))}"></span>${esc(v.name)}<b>${v.pop}</b></li>`).join('') || '<li class="muted">Aucun village</li>'}</ul>
      <h3>Cultures (${m.cultures.length})</h3>
      <ul class="rows">${m.cultures.map((c) => `<li><span class="sw" style="background:${hex(hsl(c.hue, 0.65, 0.5))}"></span><span>${esc(c.description)}</span></li>`).join('') || '<li class="muted">Pas encore de culture</li>'}</ul>
      <h3>Religions (${m.religions.length})</h3>
      <ul class="rows">${m.religions.map((r) => `<li><span class="sw" style="background:${hex(hsl(r.hue, 0.7, 0.55))}"></span>${esc(r.name)} <small class="muted">(${esc(r.deity)})</small><b>${r.followers}</b></li>`).join('') || '<li class="muted">Aucune religion</li>'}</ul>
      <h3>Espèces animales (${m.species.length})</h3>
      <ul class="rows">${[...m.species].sort((a, b) => b.count - a.count).map((s) => `<li>${s.carnivore ? '🐺' : '🦌'} ${esc(s.name)}<b>${s.count}</b></li>`).join('')}</ul>
      <p class="muted">${m.languages} langue(s) parlée(s) ou disparue(s).</p>`;
    body.querySelectorAll<HTMLLIElement>('[data-v]').forEach((li) =>
      li.addEventListener('click', () => {
        const v = m.villages.find((x) => x.id === Number(li.dataset.v));
        if (v) {
          this.centerOn(v.x, v.y, Math.max(this.world.scale.x, 1.2));
          this.select('village', v.id);
        }
      }),
    );
  }

  private renderStats(body: HTMLElement) {
    body.innerHTML = `<h3>Population au fil des années</h3><canvas id="chart" width="600" height="260"></canvas>
      <div class="legend"><span style="--c:#f2b36d">Humains</span><span style="--c:#7cc46d">Animaux ÷10</span><span style="--c:#79a7ff">Villages ×10</span></div>`;
    const c = body.querySelector<HTMLCanvasElement>('#chart')!;
    const g = c.getContext('2d')!;
    const h = this.history;
    if (h.length < 2) {
      g.fillStyle = '#9aa';
      g.font = '16px sans-serif';
      g.fillText('Les courbes apparaissent après quelques années.', 20, 130);
      return;
    }
    const series: [string, (p: StatPoint) => number][] = [
      ['#f2b36d', (p) => p.humans],
      ['#7cc46d', (p) => p.animals / 10],
      ['#79a7ff', (p) => p.villages * 10],
    ];
    const max = Math.max(10, ...h.flatMap((p) => series.map((s) => s[1](p))));
    const x0 = h[0].year;
    const x1 = h[h.length - 1].year || 1;
    g.strokeStyle = 'rgba(255,255,255,0.12)';
    for (let i = 0; i <= 4; i++) {
      g.beginPath();
      g.moveTo(0, 20 + i * 55);
      g.lineTo(600, 20 + i * 55);
      g.stroke();
    }
    g.fillStyle = 'rgba(255,255,255,0.5)';
    g.font = '12px sans-serif';
    g.fillText(String(Math.round(max)), 4, 16);
    g.fillText(`an ${x0}`, 4, 255);
    g.fillText(`an ${x1}`, 540, 255);
    for (const [color, f] of series) {
      g.strokeStyle = color;
      g.lineWidth = 2;
      g.beginPath();
      h.forEach((p, i) => {
        const x = ((p.year - x0) / Math.max(1, x1 - x0)) * 590 + 5;
        const y = 240 - (f(p) / max) * 220;
        if (i) g.lineTo(x, y);
        else g.moveTo(x, y);
      });
      g.stroke();
    }
  }

  private async renderSaves(body: HTMLElement) {
    body.innerHTML = `
      <h3>Sauvegarder le monde</h3>
      <form class="save-form"><input name="name" maxlength="60" placeholder="Nom de la sauvegarde (ex. : avant la météorite)"><button class="primary small">💾 Sauvegarder</button></form>
      <p class="muted">Le serveur sauvegarde aussi automatiquement toutes les quelques minutes, et à chaque arrêt.</p>
      <h3>Points de sauvegarde</h3><ul class="saves"><li class="muted">Chargement…</li></ul>`;
    const form = body.querySelector('form')!;
    form.addEventListener('submit', async (e) => {
      e.preventDefault();
      const name = String(new FormData(form).get('name') || '') || `An ${this.meta?.year ?? 0}`;
      try {
        await api.save(this.worldId, name);
        this.toast('Sauvegarde créée.');
        this.renderSaves(body);
      } catch (err) {
        this.toast((err as Error).message);
      }
    });
    let snaps: Snapshot[] = [];
    try {
      snaps = (await api.snapshots(this.worldId)).snapshots;
    } catch (e) {
      body.querySelector('.saves')!.innerHTML = `<li class="error">${esc((e as Error).message)}</li>`;
      return;
    }
    if (this.tab !== 'saves') return;
    body.querySelector('.saves')!.innerHTML =
      snaps
        .map(
          (s) => `<li>
          <div><b>${esc(s.name)}</b><small class="muted">An ${s.year} · ${s.population} hab. · ${timeAgo(s.at)} · ${(s.bytes / 1048576).toFixed(1)} Mo</small></div>
          <div class="row-actions">
            <button class="ghost small" data-restore="${s.id}" title="Revenir à ce moment">↺ Restaurer</button>
            <a class="ghost small btn" href="/api/worlds/${this.worldId}/snapshots/${s.id}/download" title="Télécharger une copie">⤓</a>
            ${s.kind === 'manual' ? `<button class="ghost small danger" data-del="${s.id}" title="Supprimer">✕</button>` : ''}
          </div></li>`,
        )
        .join('') || '<li class="muted">Aucune sauvegarde pour l’instant.</li>';
    body.querySelectorAll<HTMLButtonElement>('[data-restore]').forEach((b) =>
      b.addEventListener('click', async () => {
        if (!confirm('Revenir à cette sauvegarde ? Ce qui s’est passé depuis sera perdu (sauf si tu le sauvegardes avant).')) return;
        try {
          await api.restore(this.worldId, Number(b.dataset.restore));
          this.toast('Sauvegarde restaurée.');
          this.events.clear();
          this.loadChronicle();
          this.loadMap();
        } catch (err) {
          this.toast((err as Error).message);
        }
      }),
    );
    body.querySelectorAll<HTMLButtonElement>('[data-del]').forEach((b) =>
      b.addEventListener('click', async () => {
        if (!confirm('Supprimer cette sauvegarde ?')) return;
        await api.deleteSnapshot(this.worldId, Number(b.dataset.del)).catch((e) => this.toast(e.message));
        this.renderSaves(body);
      }),
    );
  }

  private renderInspect(d: any) {
    const body = this.$('#panel-body');
    body.dataset.filled = '1';
    const bar = (name: string, v: number) =>
      `<div class="bar"><span>${esc(name)}</span><i><b style="width:${Math.round(v * 100)}%"></b></i></div>`;
    if (d.type === 'tile') {
      body.innerHTML = `<h3>${esc(d.biome)}</h3>
        <ul class="facts"><li>Température (saison) : <b>${d.temperature} °C</b></li><li>Altitude : <b>${d.altitude} m</b></li>
        <li>Humidité : <b>${Math.round(d.moisture * 100)} %</b></li><li>Végétation : <b>${Math.round(d.vegetation * 100)} %</b></li>
        ${d.river ? '<li>💧 Une rivière passe ici.</li>' : ''}</ul>`;
      return;
    }
    if (d.missing) {
      body.innerHTML = `<p class="muted">${d.type === 'human' ? 'Cette personne n’est plus de ce monde.' : 'Ce village a disparu.'}</p>`;
      this.selected = null;
      return;
    }
    if (d.type === 'human') {
      const rel = d.religion ? `<p>⛩️ <b>${esc(d.religion.name)}</b> — ${esc(d.religion.summary)}</p>` : '<p class="muted">Sans religion</p>';
      body.innerHTML = `
        <div class="card-head"><h3>${d.female ? '♀' : '♂'} ${esc(d.name)} ${esc(d.family)}</h3>
          <button class="ghost small" id="follow">${this.followId === d.id ? 'Ne plus suivre' : '🎥 Suivre'}</button></div>
        <p>${d.age} ans · génération ${d.generation} · ${esc(d.action)}${d.pregnant ? ' · enceinte' : ''}</p>
        ${d.traits.length ? `<p class="chips">${d.traits.map((t: string) => `<span>${esc(t)}</span>`).join('')}</p>` : ''}
        <ul class="facts">
          <li>${d.nomad ? 'Nomade' : `Village : <a data-village="${d.villageId}">${esc(d.village)}</a>`}</li>
          <li>Langue : ${esc(d.language ?? '—')}</li>
          <li>Conjoint : ${esc(d.partner ?? 'aucun')} · ${d.children} enfant(s)</li>
          <li>Parents : ${esc(d.mother ?? '?')} & ${esc(d.father ?? '?')}</li>
        </ul>
        ${d.culture ? `<p>🎭 ${esc(d.culture.description)}</p>` : ''}
        ${rel}
        <h4>Santé</h4>${bar('Énergie', d.energy)}${bar('Santé', Math.max(0, d.health))}
        <h4>Génome</h4>${d.genes.map((g: any) => bar(g.name, g.value)).join('')}`;
      body.querySelector('#follow')!.addEventListener('click', () => {
        this.followId = this.followId === d.id ? null : d.id;
        if (this.followId) this.world.scale.set(Math.max(this.world.scale.x, 6 / this.S));
        this.renderInspect(d);
      });
      body.querySelector<HTMLElement>('[data-village]')?.addEventListener('click', () => this.select('village', d.villageId));
      return;
    }
    if (d.type === 'village') {
      const c = d.culture;
      body.innerHTML = `
        <h3>🏘️ ${esc(d.name)}</h3>
        <p>${d.population} habitants dont ${d.children} enfants · fondé en l’an ${d.foundedYear}${d.parent ? ` par des colons de ${esc(d.parent)}` : ''}</p>
        <p><b>${esc(d.age)}</b> · réserves ${d.food}/${d.foodCap} · savoir ${d.knowledge}</p>
        <ul class="facts">
          <li>👑 Chef : ${d.chief ? `<a data-human="${d.chief.id}">${esc(d.chief.name)}</a> (${d.chief.age} ans)` : 'aucun'}</li>
          <li>🗣️ Langue : ${esc(d.language?.name ?? '—')}${d.language?.parent ? ` (dérivée du ${esc(d.language.parent)})` : ''}</li>
        </ul>
        ${d.religion ? `<p>⛩️ <b>${esc(d.religion.name)}</b> — ${esc(d.religion.summary)}<br><small class="muted">Fondée par ${esc(d.religion.founder)} en l’an ${d.religion.foundedYear}${d.religion.parent ? `, branche de ${esc(d.religion.parent)}` : ''} · ${d.religion.followers} fidèles</small></p>` : '<p class="muted">Pas encore de religion.</p>'}
        ${c ? `<h4>🎭 Culture</h4><p>${esc(c.description)}</p>${c.values.map((v: any) => bar(v.name, v.value)).join('')}` : ''}
        <h4>💡 Savoirs</h4><p class="chips">${d.techs.map((t: string) => `<span>${esc(t)}</span>`).join('')}</p>
        <h4>Familles principales</h4><ul class="rows">${d.families.map((f: any) => `<li>${esc(f.name)}<b>${f.count}</b></li>`).join('')}</ul>`;
      body.querySelector<HTMLElement>('[data-human]')?.addEventListener('click', (e) => this.select('human', Number((e.target as HTMLElement).dataset.human)));
    }
  }
}
