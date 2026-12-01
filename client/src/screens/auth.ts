import { api, esc } from '../api';

/** Écran de connexion / inscription. */
export function renderAuth(root: HTMLElement, canRegister: boolean, onDone: () => void) {
  let mode: 'login' | 'register' = 'login';
  const draw = () => {
    root.innerHTML = `
      <div class="auth">
        <div class="auth-card">
          <div class="brand"><span class="logo"></span><h1>Genesis</h1></div>
          <p class="tagline">Un monde vivant qui évolue sans toi… et avec toi.</p>
          <div class="tabs">
            <button class="tab ${mode === 'login' ? 'on' : ''}" data-mode="login">Connexion</button>
            <button class="tab ${mode === 'register' ? 'on' : ''}" data-mode="register" ${canRegister ? '' : 'disabled title="Inscriptions fermées"'}>Inscription</button>
          </div>
          <form>
            <label>Pseudo<input name="username" autocomplete="username" autocapitalize="none" required minlength="3" maxlength="24"></label>
            <label>Mot de passe<input name="password" type="password" autocomplete="${mode === 'login' ? 'current-password' : 'new-password'}" required minlength="${mode === 'register' ? 8 : 1}"></label>
            ${mode === 'register' ? '<label>Confirmer le mot de passe<input name="confirm" type="password" autocomplete="new-password" required minlength="8"></label>' : ''}
            <p class="error" hidden></p>
            <button class="primary" type="submit">${mode === 'login' ? 'Se connecter' : 'Créer mon compte'}</button>
          </form>
        </div>
      </div>`;
    root.querySelectorAll<HTMLButtonElement>('.tab').forEach((b) =>
      b.addEventListener('click', () => {
        mode = b.dataset.mode as 'login' | 'register';
        draw();
      }),
    );
    const form = root.querySelector('form')!;
    const errEl = root.querySelector<HTMLParagraphElement>('.error')!;
    form.addEventListener('submit', async (e) => {
      e.preventDefault();
      const fd = new FormData(form);
      const u = String(fd.get('username') || '').trim();
      const p = String(fd.get('password') || '');
      errEl.hidden = true;
      if (mode === 'register' && p !== String(fd.get('confirm') || '')) {
        errEl.textContent = 'Les deux mots de passe ne correspondent pas.';
        errEl.hidden = false;
        return;
      }
      const btn = form.querySelector('button')!;
      btn.disabled = true;
      try {
        if (mode === 'login') await api.login(u, p);
        else await api.register(u, p);
        onDone();
      } catch (err) {
        errEl.innerHTML = esc((err as Error).message);
        errEl.hidden = false;
        btn.disabled = false;
      }
    });
  };
  draw();
}
