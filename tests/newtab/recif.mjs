// Banc de la page Nouvel onglet (assets/newtab.html + assets/newtab/*.js),
// centré sur le thème 3D « Récif lumineux » (theme-recif.js) :
//  1. tous les thèmes enregistrés démarrent et dessinent sans erreur
//     (console, WebGL) — PC puis téléphone ;
//  2. Récif : enregistré (sélecteur), dessine, réagit au toucher, au focus
//     de la recherche (carrousel), à la frappe (impulsions), à l'envoi
//     (aspiration puis renaissance) ; la recherche part bien vers
//     DuckDuckGo avec la requête ; palette WuOS sombre puis claire relue à
//     chaud ; arrêt sans objet GL restant ni écouteur oublié ; image fixe
//     si les animations sont réduites ;
//  3. populations (Banc, Récif varié, Abysses, Grand large, toutes les
//     espèces) : budget de particules tenu, chaque espèce dessinée sans
//     erreur, réactions propres (leurre, hippocampe), choix conservé.
// Exige 0 erreur de console. Captures dans le dossier donné.
//
// Usage (depuis la racine du dépôt) :
//   NODE_PATH=$(npm root -g) node tests/newtab/recif.mjs [dossier des captures]
// Variables : CHROME_PATH (défaut /usr/bin/google-chrome).
import { createRequire } from 'node:module';
import { mkdirSync, readFileSync, readdirSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const require = createRequire(import.meta.url);
const { chromium } = require('playwright');

const here = dirname(fileURLToPath(import.meta.url));
const root = join(here, '..', '..');
const out = resolve(process.argv[2] || join(root, 'target', 'newtab-shots'));
mkdirSync(out, { recursive: true });

const themeRs = readFileSync(join(root, 'crates', 'nyx-core', 'src', 'theme.rs'), 'utf8');
const TOKENS = themeRs.match(/pub const ROOT: &str = "((?:[^"\\]|\\.)*)";/s)[1].replace(/\\\n\s*/g, '').replace(/\\"/g, '"');
// Palettes WuOS d'exemple, telles que les rend nyx_core::theme::render_tokens
// (« Rose » sombre, « Aurore » claire).
const ROSE = '<style id="nyx-tokens">:root{color-scheme:dark;--nyx-void:#1a0e18;--nyx-bg:#1a0e18;--nyx-deep:#261522;--nyx-surface:#261522;--nyx-raised:#261522;--nyx-border:#3a2434;--nyx-star:#facade;--nyx-moon:#fccebd;--nyx-nebula:#ffb38a;--nyx-aurora:#ff6fa8;--nyx-twilight:#f07a6d;--nyx-text:#f8e8f0;--nyx-dim:#f8e8f0;--nyx-ghost:#b08aa0;--nyx-on-accent:#1a0e18;--nyx-danger:#e04050;--nyx-vignette:rgba(26,14,24,0.55);--nyx-themed:1;--nyx-light:0;--nyx-bg2:#0d0710;--nyx-art-a:#ff6fa8;--nyx-art-b:#ffb38a;--nyx-art-mid:#ff9199;--nyx-art-hi:#ff9ac2;--nyx-art-shadow:#af4d76;--nyx-art-leaf:#8bba80;--nyx-art-line:#3a2434;--nyx-art-glow:#ffc5dc}:root,:root body{background:var(--nyx-bg)}</style>';
const AURORE = '<style id="nyx-tokens">:root{color-scheme:light;--nyx-void:#f6f1ea;--nyx-bg:#f6f1ea;--nyx-deep:#fffbf5;--nyx-surface:#fffbf5;--nyx-raised:#fffbf5;--nyx-border:#ddd2c4;--nyx-star:#563123;--nyx-moon:#2b506d;--nyx-nebula:#2b7bb9;--nyx-aurora:#d9572b;--nyx-twilight:#865e85;--nyx-text:#2a2420;--nyx-dim:#2a2420;--nyx-ghost:#8a7d70;--nyx-on-accent:#f6f1ea;--nyx-danger:#e04050;--nyx-vignette:rgba(246,241,234,0.35);--nyx-themed:1;--nyx-light:1;--nyx-bg2:#e8eef4;--nyx-art-a:#d9572b;--nyx-art-b:#2b7bb9;--nyx-art-mid:#826972;--nyx-art-hi:#e4896b;--nyx-art-shadow:#b64d29;--nyx-art-leaf:#359485;--nyx-art-line:#ddd2c4;--nyx-art-glow:#9c4527;--nyx-glass:rgba(251,246,240,0.659);--nyx-glass-bar:rgba(251,246,240,0.6);--nyx-glass-edge:rgba(42,36,32,0.141);--nyx-glass-sheen:rgba(255,255,255,0.549);--nyx-glass-sheen-hi:rgba(255,255,255,0.702);--nyx-glass-shade:rgba(42,36,32,0.122);--nyx-glass-shade-hi:rgba(42,36,32,0.18);--nyx-glass-focus:rgba(217,87,43,0.549);--nyx-glass-ring:rgba(217,87,43,0.2);--nyx-glass-glow:rgba(217,87,43,0.122);--nyx-placeholder:rgba(42,36,32,0.8);--nyx-hint:rgba(42,36,32,0.851);--nyx-kbd-bg:rgba(42,36,32,0.051);--nyx-kbd-edge:rgba(42,36,32,0.18);--nyx-kbd-text:#2a2420;--nyx-wordmark-hi:#2a3137}:root,:root body{background:var(--nyx-bg)}</style>';

const ORIGIN = 'https://nyx.localhost/';
const PAGE = readFileSync(join(root, 'assets', 'newtab.html'), 'utf8').replace('{{TOKENS}}', TOKENS);
const SCRIPTS = Object.fromEntries(readdirSync(join(root, 'assets', 'newtab'))
  .filter((n) => n.endsWith('.js'))
  .map((n) => [n, readFileSync(join(root, 'assets', 'newtab', n), 'utf8')]));

let failures = 0;
const check = (ok, what) => {
  console.log(`${ok ? 'ok  ' : 'ÉCHEC'} ${what}`);
  if (!ok) failures++;
};

const browser = await chromium.launch({
  executablePath: process.env.CHROME_PATH || '/usr/bin/google-chrome',
  args: ['--enable-unsafe-swiftshader', '--use-angle=swiftshader', '--ignore-gpu-blocklist'],
});

/** Page Nouvel onglet servie à l'origine des coquilles ; DuckDuckGo simulé. */
async function open(opts) {
  const ctx = await browser.newContext(opts);
  const page = await ctx.newPage();
  const errors = [];
  page.on('console', (m) => { if (m.type() === 'error') errors.push(m.text()); });
  page.on('pageerror', (e) => errors.push(`exception : ${e.message}`));
  const searches = [];
  await ctx.route('**/*', (route) => {
    const url = new URL(route.request().url());
    if (url.origin + '/' === ORIGIN) {
      if (url.pathname === '/' || url.pathname === '/newtab.html') return route.fulfill({ contentType: 'text/html; charset=utf-8', body: PAGE });
      const m = /^\/newtab\/([\w.-]+\.js)$/.exec(url.pathname);
      if (m && SCRIPTS[m[1]]) return route.fulfill({ contentType: 'text/javascript; charset=utf-8', body: SCRIPTS[m[1]] });
      return route.fulfill({ status: 404, body: '' });
    }
    if (url.hostname === 'duckduckgo.com') {
      searches.push(url.searchParams.get('q'));
      return route.fulfill({ contentType: 'text/html', body: '<title>ddg</title>' });
    }
    return route.abort();
  });
  await page.goto(ORIGIN);
  await page.waitForFunction(() => window.NyxNT && NyxNT.current());
  return { ctx, page, errors, searches };
}

const glError = (page) => page.evaluate(() => { const gl = NyxNT.gl(); return gl ? gl.getError() : -1; });
const frames = (page) => page.evaluate(() => NyxNT.stage3d.frames);
const sceneState = (page) => page.evaluate(() => {
  const s = NyxNT.stage3d.scene;
  return s && { focusK: s.focusK, suck: s.suck, phase: s.suckPhase, keys: s.keys, listening: !!s.on,
    pulses: Array.from(s.uPul).filter((_, i) => i % 4 === 3 && s.uPul[i] < 3).length };
});

// ── 1. Tous les thèmes, PC puis téléphone ─────────────────────────────────
for (const [label, opts] of [
  ['pc', { viewport: { width: 1400, height: 860 } }],
  ['téléphone', { viewport: { width: 400, height: 860 }, deviceScaleFactor: 2, isMobile: true, hasTouch: true }],
]) {
  const { ctx, page, errors } = await open(opts);
  const ids = await page.evaluate(() => NyxNT.themes().map((t) => t.id));
  check(ids.includes('recif'), `${label} : Récif proposé dans le sélecteur (${ids.length} thèmes)`);
  for (const id of ids) {
    await page.evaluate((i) => NyxNT.use(i), id);
    await page.waitForTimeout(500);
    const cur = await page.evaluate(() => NyxNT.current());
    check(cur === id && (await glError(page)) === 0, `${label} : ${id} démarre et dessine sans erreur WebGL`);
  }
  check(errors.length === 0, `${label} : 0 erreur de console sur tous les thèmes ${errors.slice(0, 3).join(' | ')}`);
  await ctx.close();
}

// ── 2. Récif en détail (PC) ───────────────────────────────────────────────
{
  const { ctx, page, errors, searches } = await open({ viewport: { width: 1400, height: 860 } });
  const tile = await page.evaluate(() => {
    NyxNT.use('recif');
    document.getElementById('picker-bubble').click();
    const b = document.querySelector('.picker-tile[data-id="recif"]');
    return b && b.textContent;
  });
  check(tile && tile.includes('Récif lumineux'), 'vignette « Récif lumineux » dans le panneau');
  await page.keyboard.press('Escape');   // « Annuler » : retour au thème enregistré
  await page.evaluate(() => NyxNT.use('recif'));
  await page.evaluate(() => document.activeElement && document.activeElement.blur());
  const f0 = await frames(page);
  await page.waitForTimeout(1200);
  check((await frames(page)) > f0 + 10, 'la boucle tourne');
  const live = await page.evaluate(() => NyxNT.stage3d.live);
  check(live > 0, `objets GL vivants : ${live}`);
  await page.screenshot({ path: join(out, 'recif-repos.png') });

  // Toucher : onde + tourbillon.
  await page.mouse.move(700, 600); await page.mouse.down();
  await page.waitForTimeout(900);
  const rip = await page.evaluate(() => NyxNT.stage3d.scene.rip[3]);
  await page.screenshot({ path: join(out, 'recif-toucher.png') });
  await page.mouse.up();
  check(rip < 1.5, 'toucher : onde de lumière lancée');

  // Focus déjà posé quand le thème démarre (autofocus de la page) : le banc
  // reste libre jusqu'au premier geste.
  await page.evaluate(() => { document.querySelector('.search input[name="q"]').focus(); NyxNT.use('meduses'); NyxNT.use('recif'); });
  await page.waitForTimeout(800);
  let st = await sceneState(page);
  check(st.focusK < .05, 'focus automatique : le banc reste libre');
  await page.evaluate(() => document.activeElement.blur());

  // Focus de la recherche : carrousel autour de la barre.
  await page.click('.search input[name="q"]');
  await page.waitForTimeout(1800);
  st = await sceneState(page);
  check(st.focusK > .8, `focus : le banc rejoint la barre (focusK ${st.focusK.toFixed(2)})`);
  await page.screenshot({ path: join(out, 'recif-focus.png') });

  // Frappe : une impulsion par lettre.
  await page.keyboard.type('nyx', { delay: 120 });
  st = await sceneState(page);
  check(st.keys === 3 && st.pulses >= 1, `frappe : ${st.keys} impulsions (${st.pulses} visibles)`);
  await page.screenshot({ path: join(out, 'recif-frappe.png') });

  // Palette WuOS à chaud : sombre puis claire.
  for (const [name, css] of [['Rose', ROSE], ['Aurore (claire)', AURORE]]) {
    await page.evaluate((c) => window.nyxApplyTokens(c), css);
    await page.waitForTimeout(400);
    const light = await page.evaluate(() => NyxNT.stage3d.runtime.C.light);
    check((await glError(page)) === 0, `palette ${name} relue à chaud (clair = ${light})`);
    await page.screenshot({ path: join(out, `recif-${name.split(' ')[0].toLowerCase()}.png`) });
  }
  await page.evaluate((c) => window.nyxApplyTokens(c), TOKENS);

  // Envoi : aspiration observée sans retenir la recherche.
  await page.evaluate(() => {
    window.__suck = [];
    const f = document.querySelector('.search');
    f.addEventListener('submit', () => {
      const s = NyxNT.stage3d.scene;
      setTimeout(() => window.__suck.push(s.suck), 350);
    });
  });
  await Promise.all([page.waitForURL(/duckduckgo\.com/), page.keyboard.press('Enter')]);
  check(searches.includes('nyx'), `envoi : la recherche part vers DuckDuckGo (q=${searches.join(',')})`);
  check(errors.length === 0, `Récif : 0 erreur de console ${errors.slice(0, 3).join(' | ')}`);
  await ctx.close();
}

// ── 3. Aspiration complète (envoi retenu par la page de test) + arrêt ─────
{
  const { ctx, page, errors } = await open({ viewport: { width: 400, height: 860 }, deviceScaleFactor: 2, isMobile: true, hasTouch: true });
  await page.evaluate(() => {
    NyxNT.use('recif');
    document.querySelector('.search').addEventListener('submit', (e) => e.preventDefault());
  });
  await page.waitForTimeout(600);
  await page.screenshot({ path: join(out, 'recif-tel-repos.png') });
  await page.tap('.search input[name="q"]');
  await page.keyboard.type('poissons', { delay: 80 });
  await page.waitForTimeout(700);
  await page.screenshot({ path: join(out, 'recif-tel-frappe.png') });
  await page.keyboard.press('Enter');
  await page.waitForTimeout(700);
  let st = await sceneState(page);
  check(st.phase === 'in' && st.suck > .3, `envoi : le banc est aspiré (${st.phase}, ${st.suck.toFixed(2)})`);
  await page.screenshot({ path: join(out, 'recif-tel-envoi.png') });
  await page.waitForTimeout(3200);
  st = await sceneState(page);
  check(st.phase === '' && st.suck === 0, 'envoi : le banc s\'est reformé');
  await page.evaluate(() => document.activeElement.blur());
  await page.waitForTimeout(1500);
  st = await sceneState(page);
  check(st.focusK < .3, `blur : le banc retourne nager (focusK ${st.focusK.toFixed(2)})`);

  // Arrêt : tout est rendu, plus aucun écouteur.
  const scene = await page.evaluateHandle(() => NyxNT.stage3d.scene);
  await page.evaluate(() => NyxNT.use('meduses'));
  const left = await page.evaluate((s) => ({ on: s.on, input: s.input }), scene);
  check(left.on === null && left.input === null, 'arrêt : écouteurs de la recherche retirés');
  await page.evaluate(() => NyxNT.use('nebula'));
  check((await page.evaluate(() => NyxNT.stage3d.live)) === 0, 'arrêt : aucun objet GL restant');
  await page.tap('.search input[name="q"]'); await page.keyboard.type('ab');
  check(errors.length === 0, `téléphone : 0 erreur de console ${errors.slice(0, 3).join(' | ')}`);
  await ctx.close();
}

// ── 4. Populations : budget tenu, chaque espèce dessinée, réactions ──────
for (const [label, opts] of [
  ['pc', { viewport: { width: 1400, height: 860 } }],
  ['téléphone', { viewport: { width: 400, height: 860 }, deviceScaleFactor: 2, isMobile: true, hasTouch: true }],
]) {
  const { ctx, page, errors } = await open(opts);
  await page.evaluate(() => NyxNT.use('recif'));
  const all = await page.evaluate(() => {
    const p = { sardine: true };
    for (const s of NyxNT.recif.species()) if (!s.school) p[s.id] = s.def;
    return p;
  });
  for (const pop of ['banc', 'recif', 'abysses', 'large', all]) {
    const name = typeof pop === 'string' ? pop : 'toutes les espèces';
    const r = await page.evaluate((p) => {
      const n = NyxNT.recif.set(p), s = NyxNT.stage3d.scene;
      return { n, total: s.budget().total, max: NyxNT.recif.budget, ns: s.ns };
    }, pop);
    await page.waitForTimeout(500);
    const ok = r.total <= r.max && (await glError(page)) === 0;
    check(ok, `${label} : population « ${name} » : ${r.total} particules ≤ ${r.max}, banc de ${r.ns} (${Object.entries(r.n).filter(([, v]) => v).map(([k, v]) => k + ' ' + v).join(', ')})`);
  }
  // Réactions propres : le leurre s'allume à chaque lettre, l'hippocampe se retourne vers la barre.
  await page.evaluate((p) => NyxNT.recif.set(p), all);
  if (label === 'pc') await page.click('.search input[name="q"]'); else await page.tap('.search input[name="q"]');
  await page.waitForTimeout(1500);
  await page.keyboard.type('abc', { delay: 150 });
  await page.waitForTimeout(400);
  const re = await page.evaluate(() => {
    const s = NyxNT.stage3d.scene;
    return { lure: Math.max(...s.sp.lanterne.ag.map((g) => g.fl)), look: Math.max(...s.sp.hippo.ag.map((g) => g.lk)),
      lit: Math.max(...Object.keys(s.sp).filter((k) => k !== 'sardine').flatMap((k) => s.sp[k].ag.map((g) => g.ex))) };
  });
  check(re.lure > .3, `${label} : les leurres s'allument à la frappe (${re.lure.toFixed(2)})`);
  check(re.look > 0, `${label} : l'hippocampe se retourne vers la barre (${re.look.toFixed(2)} s)`);
  check(re.lit > .1, `${label} : les espèces s'illuminent au passage de l'impulsion (${re.lit.toFixed(2)})`);
  // Choix conservé d'une ouverture à l'autre.
  await page.evaluate(() => NyxNT.recif.set('abysses'));
  await page.reload(); await page.waitForFunction(() => window.NyxNT && NyxNT.current());
  await page.evaluate(() => NyxNT.use('recif'));
  const kept = await page.evaluate(() => ({ lanterne: NyxNT.stage3d.scene.n.lanterne, deep: NyxNT.stage3d.scene.deep }));
  check(kept.lanterne === 3 && kept.deep, `${label} : population « abysses » retrouvée au rechargement`);
  check(errors.length === 0, `${label} : populations sans erreur de console ${errors.slice(0, 3).join(' | ')}`);
  await ctx.close();
}

// ── 5. Mouvement réduit : image fixe ──────────────────────────────────────
{
  const { ctx, page, errors } = await open({ viewport: { width: 1400, height: 860 }, reducedMotion: 'reduce' });
  await page.evaluate(() => NyxNT.use('recif'));
  await page.waitForTimeout(300);
  const f0 = await frames(page);
  await page.waitForTimeout(1000);
  check((await frames(page)) === f0, `mouvement réduit : aucune image après la première (${f0})`);
  await page.screenshot({ path: join(out, 'recif-fixe.png') });
  check(errors.length === 0, `mouvement réduit : 0 erreur de console ${errors.slice(0, 3).join(' | ')}`);
  await ctx.close();
}

await browser.close();
console.log(failures ? `\n${failures} échec(s)` : '\ntout est vert');
process.exit(failures ? 1 : 0);
