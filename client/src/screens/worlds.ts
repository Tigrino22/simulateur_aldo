import { api, esc, timeAgo, type User, type WorldEntry } from '../api';

const SIZE_LABEL: Record<number, string> = { 256: 'Petite', 384: 'Moyenne', 512: 'Grande' };

/** Liste des mondes du joueur + création d'un nouveau monde. */
export async function renderWorlds(root: HTMLElement, user: User, open: (id: number) => void, logout: () => void) {
  root.innerHTML = `<div class="page"><p class="muted">Chargement…</p></div>`;
  let data: { worlds: WorldEntry[]; max: number };
  try {
    data = await api.worlds();
  } catch (e) {
    root.innerHTML = `<div class="page"><p class="error">${esc((e as Error).message)}</p></div>`;
    return;
  }
  const cards = data.worlds
    .map(
      (w) => `
      <article class="world-card">
        <div class="world-thumb" style="--h:${(w.world.seed % 360 + 360) % 360}"></div>
        <div class="world-info">
          <h3>${esc(w.world.name)}</h3>
          <p class="muted">${SIZE_LABEL[w.world.size] ?? w.world.size} · graine ${w.world.seed}</p>
          <p>${w.lastSave ? `An ${w.lastSave.year} · ${w.lastSave.population} habitants · sauvegardé ${timeAgo(w.lastSave.at)}` : 'Jamais sauvegardé'}</p>
          <p class="muted">${w.running ? '● tourne en continu' : '○ arrêté'} · ${w.saves} sauvegarde(s)</p>
        </div>
        <div class="world-actions">
          <button class="primary" data-open="${w.world.id}">Entrer</button>
          <button class="ghost" data-rename="${w.world.id}">Renommer</button>
          <button class="ghost danger" data-delete="${w.world.id}">Supprimer</button>
        </div>
      </article>`,
    )
    .join('');
  const canCreate = data.worlds.length < data.max;
  root.innerHTML = `
    <div class="page">
      <header class="page-head">
        <div class="brand"><span class="logo"></span><h1>Genesis</h1></div>
        <div class="who">Connecté : <b>${esc(user.username)}</b> <button class="ghost" id="logout">Déconnexion</button></div>
      </header>
      <h2>Mes mondes</h2>
      <div class="world-list">${cards || '<p class="muted">Aucun monde pour l’instant. Crée le premier !</p>'}</div>
      <h2>Nouveau monde</h2>
      ${
        canCreate
          ? `<form class="new-world">
        <label>Nom<input name="name" required maxlength="40" placeholder="Terre des origines"></label>
        <label>Taille
          <select name="size"><option value="256">Petite (256²) — rapide</option><option value="384" selected>Moyenne (384²)</option><option value="512">Grande (512²)</option></select>
        </label>
        <label>Part d'océan <span class="val" data-for="ocean">58 %</span><input name="ocean" type="range" min="0.3" max="0.8" step="0.01" value="0.58"></label>
        <label>Climat <span class="val" data-for="climate">tempéré</span><input name="climate" type="range" min="-10" max="10" step="1" value="0"></label>
        <label>Taux de mutation <span class="val" data-for="mutation">×1</span><input name="mutation" type="range" min="0.25" max="4" step="0.25" value="1"></label>
        <label>Graine (facultatif)<input name="seed" maxlength="40" placeholder="laisser vide = hasard"></label>
        <p class="error" hidden></p>
        <button class="primary" type="submit">Créer le monde</button>
      </form>`
          : `<p class="muted">Tu as atteint le maximum de ${data.max} mondes. Supprime-en un pour en créer un autre.</p>`
      }
    </div>`;

  root.querySelector('#logout')!.addEventListener('click', async () => {
    await api.logout().catch(() => {});
    logout();
  });
  root.querySelectorAll<HTMLButtonElement>('[data-open]').forEach((b) => b.addEventListener('click', () => open(Number(b.dataset.open))));
  root.querySelectorAll<HTMLButtonElement>('[data-rename]').forEach((b) =>
    b.addEventListener('click', async () => {
      const name = prompt('Nouveau nom du monde ?');
      if (name) {
        await api.renameWorld(Number(b.dataset.rename), name);
        renderWorlds(root, user, open, logout);
      }
    }),
  );
  root.querySelectorAll<HTMLButtonElement>('[data-delete]').forEach((b) =>
    b.addEventListener('click', async () => {
      if (!confirm('Supprimer définitivement ce monde et toutes ses sauvegardes ?')) return;
      await api.deleteWorld(Number(b.dataset.delete));
      renderWorlds(root, user, open, logout);
    }),
  );

  const form = root.querySelector<HTMLFormElement>('.new-world');
  if (!form) return;
  const label = (name: string, v: number) => {
    if (name === 'ocean') return `${Math.round(v * 100)} %`;
    if (name === 'mutation') return `×${v}`;
    if (v <= -6) return 'glaciaire';
    if (v < -1) return 'froid';
    if (v <= 1) return 'tempéré';
    if (v < 6) return 'chaud';
    return 'torride';
  };
  form.querySelectorAll<HTMLInputElement>('input[type=range]').forEach((inp) => {
    inp.addEventListener('input', () => {
      form.querySelector(`[data-for=${inp.name}]`)!.textContent = label(inp.name, Number(inp.value));
    });
  });
  form.addEventListener('submit', async (e) => {
    e.preventDefault();
    const fd = new FormData(form);
    const btn = form.querySelector('button')!;
    const errEl = form.querySelector<HTMLParagraphElement>('.error')!;
    btn.disabled = true;
    btn.textContent = 'Génération du monde…';
    try {
      const r = await api.createWorld({
        name: String(fd.get('name')),
        size: Number(fd.get('size')),
        ocean: Number(fd.get('ocean')),
        climate: Number(fd.get('climate')),
        mutation: Number(fd.get('mutation')),
        seed: String(fd.get('seed') || ''),
      });
      open(r.world.id);
    } catch (err) {
      errEl.textContent = (err as Error).message;
      errEl.hidden = false;
      btn.disabled = false;
      btn.textContent = 'Créer le monde';
    }
  });
}
