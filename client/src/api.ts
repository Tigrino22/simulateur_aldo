// Petites fonctions d'accès à l'API du serveur.

export interface User {
  id: number;
  username: string;
}

export interface WorldRow {
  id: number;
  name: string;
  seed: number;
  size: number;
  ocean: number;
  climate: number;
  mutation: number;
  created_at: number;
}

export interface WorldEntry {
  world: WorldRow;
  lastSave: { year: number; population: number; at: number } | null;
  saves: number;
  running: boolean;
}

export interface Snapshot {
  id: number;
  name: string;
  kind: 'auto' | 'manual';
  at: number;
  year: number;
  population: number;
  bytes: number;
}

export class ApiError extends Error {
  status: number;
  constructor(status: number, msg: string) {
    super(msg);
    this.status = status;
  }
}

async function call<T>(method: string, url: string, body?: unknown): Promise<T> {
  const res = await fetch(url, {
    method,
    credentials: 'same-origin',
    headers: body !== undefined ? { 'Content-Type': 'application/json' } : undefined,
    body: body !== undefined ? JSON.stringify(body) : undefined,
  });
  if (!res.ok) {
    let msg = `Erreur ${res.status}`;
    try {
      const j = await res.json();
      if (j.error) msg = j.error;
    } catch {
      /* réponse non JSON */
    }
    throw new ApiError(res.status, msg);
  }
  return res.json() as Promise<T>;
}

export const api = {
  me: () => call<{ user: User | null; canRegister: boolean }>('GET', '/api/me'),
  login: (username: string, password: string) => call<{ user: User }>('POST', '/api/login', { username, password }),
  register: (username: string, password: string) => call<{ user: User }>('POST', '/api/register', { username, password }),
  logout: () => call<{ ok: boolean }>('POST', '/api/logout'),
  worlds: () => call<{ worlds: WorldEntry[]; max: number }>('GET', '/api/worlds'),
  createWorld: (opts: { name: string; size: number; ocean: number; climate: number; mutation: number; seed: string }) =>
    call<{ world: WorldRow }>('POST', '/api/worlds', opts),
  renameWorld: (id: number, name: string) => call('PATCH', `/api/worlds/${id}`, { name }),
  deleteWorld: (id: number) => call('DELETE', `/api/worlds/${id}`),
  snapshots: (id: number) => call<{ snapshots: Snapshot[] }>('GET', `/api/worlds/${id}/snapshots`),
  save: (id: number, name: string) => call<{ snapshot: Snapshot }>('POST', `/api/worlds/${id}/snapshots`, { name }),
  restore: (id: number, sid: number) => call('POST', `/api/worlds/${id}/snapshots/${sid}/restore`),
  deleteSnapshot: (id: number, sid: number) => call('DELETE', `/api/worlds/${id}/snapshots/${sid}`),
  chronicle: (id: number) => call<{ events: GameEvent[] }>('GET', `/api/worlds/${id}/chronicle`),
  async map(id: number): Promise<ArrayBuffer> {
    const res = await fetch(`/api/worlds/${id}/map`, { credentials: 'same-origin' });
    if (!res.ok) throw new ApiError(res.status, 'Carte indisponible');
    return res.arrayBuffer();
  },
};

export interface GameEvent {
  seq: number;
  tick: number;
  kind: string;
  text: string;
  x: number;
  y: number;
}

export function esc(s: unknown): string {
  return String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]!);
}

export function timeAgo(ts: number): string {
  const d = Date.now() / 1000 - ts;
  if (d < 60) return "à l'instant";
  if (d < 3600) return `il y a ${Math.floor(d / 60)} min`;
  if (d < 86400) return `il y a ${Math.floor(d / 3600)} h`;
  return new Date(ts * 1000).toLocaleDateString('fr-FR', { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' });
}
