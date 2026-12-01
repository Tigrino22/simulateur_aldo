import './style.css';
import { api, type User } from './api';
import { renderAuth } from './screens/auth';
import { renderWorlds } from './screens/worlds';
import { Game } from './game/game';

const root = document.getElementById('app')!;
let game: Game | null = null;
let user: User | null = null;

async function route() {
  game?.destroy();
  game = null;
  let canRegister = true;
  try {
    const me = await api.me();
    user = me.user;
    canRegister = me.canRegister;
  } catch {
    user = null;
  }
  if (!user) {
    renderAuth(root, canRegister, () => {
      location.hash = '#/';
      route();
    });
    return;
  }
  const m = location.hash.match(/^#\/monde\/(\d+)/);
  if (m) {
    const id = Number(m[1]);
    let name = 'Monde';
    try {
      const list = await api.worlds();
      const w = list.worlds.find((x) => x.world.id === id);
      if (!w) throw new Error();
      name = w.world.name;
    } catch {
      location.hash = '#/';
      return;
    }
    game = new Game(root, id, name, () => {
      location.hash = '#/';
    });
    try {
      await game.start();
    } catch (e) {
      root.innerHTML = `<div class="page"><p class="error">Impossible d’ouvrir ce monde : ${(e as Error).message}</p><p><a href="#/">← Retour</a></p></div>`;
    }
    return;
  }
  renderWorlds(
    root,
    user,
    (id) => {
      location.hash = `#/monde/${id}`;
    },
    () => {
      location.hash = '#/';
      route();
    },
  );
}

window.addEventListener('hashchange', route);
route();
