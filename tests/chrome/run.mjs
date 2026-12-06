// Banc du chrome Windows (crates/nyx-win/src/chrome) : charge index.html,
// chrome.js, onglets.js et bouclier.js dans Chrome (Playwright) à l'origine du chrome
// (https://nyxui.localhost/, même CSP que protocol::CHROME_CSP), avec un
// `window.ipc` simulé qui enregistre les commandes envoyées à Rust. Rend les
// états des onglets (barre normale, onglet privé, suggestions, menu ⋮,
// vue des onglets, annonce « Onglet fermé », bouclier NyxGuard et sa bulle),
// vérifie les commandes émises, fait une capture de chaque état et exige 0
// erreur de console. Puis la section NyxGuard de la vraie page des
// Paramètres (rendue par Rust : test `settings_page_for_harness`, CSP des
// pages internes) : niveau, listes, sites autorisés, puis l'économie de
// données (catégorie « Navigation »). Catégories, recherche et sélecteur
// de l'animation d'ouverture : tests/chrome/reglages.mjs.
//
// Usage (depuis la racine du dépôt) :
//   NODE_PATH=$(npm root -g) node tests/chrome/run.mjs [dossier des captures]
// Variables : CHROME_PATH (défaut /usr/bin/google-chrome).
import { createRequire } from 'node:module';
import { spawnSync } from 'node:child_process';
import { mkdirSync, readFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const require = createRequire(import.meta.url);
const { chromium } = require('playwright');

const here = dirname(fileURLToPath(import.meta.url));
const root = join(here, '..', '..');
const chromeDir = join(root, 'crates', 'nyx-win', 'src', 'chrome');
const out = resolve(process.argv[2] || join(root, 'target', 'chrome-shots'));
mkdirSync(out, { recursive: true });

// Palette : nyx_core::theme::ROOT, relue dans la source Rust.
const themeRs = readFileSync(join(root, 'crates', 'nyx-core', 'src', 'theme.rs'), 'utf8');
const rootMatch = themeRs.match(/pub const ROOT: &str = "((?:[^"\\]|\\.)*)";/s);
if (!rootMatch) throw new Error('theme::ROOT introuvable');
const TOKENS = rootMatch[1].replace(/\\\n\s*/g, '').replace(/\\"/g, '"');
// CSP du chrome : protocol::CHROME_CSP, relue dans la source Rust.
const protocolRs = readFileSync(join(root, 'crates', 'nyx-win', 'src', 'protocol.rs'), 'utf8');
const cspMatch = protocolRs.match(/const CHROME_CSP: &str = "((?:[^"\\]|\\.)*)";/s);
if (!cspMatch) throw new Error('CHROME_CSP introuvable');
const CSP = cspMatch[1].replace(/\\\n\s*/g, '');

const ORIGIN = 'https://nyxui.localhost/';
const FILES = {
  'index.html': ['text/html; charset=utf-8', readFileSync(join(chromeDir, 'index.html'), 'utf8').replace('{{TOKENS}}', TOKENS)],
  'chrome.css': ['text/css; charset=utf-8', readFileSync(join(chromeDir, 'chrome.css'), 'utf8')],
  'chrome.js': ['text/javascript; charset=utf-8', readFileSync(join(chromeDir, 'chrome.js'), 'utf8')],
  'onglets.css': ['text/css; charset=utf-8', readFileSync(join(chromeDir, 'onglets.css'), 'utf8')],
  'onglets.js': ['text/javascript; charset=utf-8', readFileSync(join(chromeDir, 'onglets.js'), 'utf8')],
  'bouclier.css': ['text/css; charset=utf-8', readFileSync(join(chromeDir, 'bouclier.css'), 'utf8')],
  'bouclier.js': ['text/javascript; charset=utf-8', readFileSync(join(chromeDir, 'bouclier.js'), 'utf8')],
  // Importer depuis un autre navigateur (banc dédié : tests/chrome/import.mjs).
  'import.css': ['text/css; charset=utf-8', readFileSync(join(chromeDir, 'import.css'), 'utf8')],
  'import.js': ['text/javascript; charset=utf-8', readFileSync(join(chromeDir, 'import.js'), 'utf8')],
  // Animation d'ouverture (banc dédié : tests/chrome/splash.mjs).
  'splash.js': ['text/javascript; charset=utf-8', readFileSync(join(root, 'assets', 'splash', 'splash.js'), 'utf8')],
  'ouverture.js': ['text/javascript; charset=utf-8', readFileSync(join(chromeDir, 'ouverture.js'), 'utf8')],
  // Messages de Nyx (banc dédié : tests/chrome/messages.mjs).
  'messages.css': ['text/css; charset=utf-8', readFileSync(join(chromeDir, 'messages.css'), 'utf8')],
  'messages.js': ['text/javascript; charset=utf-8', readFileSync(join(chromeDir, 'messages.js'), 'utf8')],
};

let failures = 0;
const check = (ok, what) => {
  console.log(`${ok ? 'ok  ' : 'ÉCHEC'} ${what}`);
  if (!ok) failures++;
};

const TABS = [
  { id: 1, title: 'Rust — Le langage', active: true, loading: false, private: false },
  { id: 2, title: 'Les méduses, horloges de la mer — Le Monde', active: false, loading: true, private: false },
  { id: 3, title: 'Banque en ligne', active: false, loading: false, private: true },
  { id: 4, title: 'Nouvel onglet', active: false, loading: false, private: false },
];
const BASE = {
  tabs: TABS, url: 'https://www.rust-lang.org/', loading: false, canGoBack: true, canGoForward: false,
  bookmarked: true, canBookmark: true, prompt: null, overlay: null, menu: null,
  capsuleCmd: 'wsl -d NyxCapsule -e true', update: null, hasUpdate: false, private: false, canReopen: true,
};
const MENU = {
  tabs: [
    { cmd: 'newPrivateTab', label: 'Nouvel onglet privé', enabled: true },
    { cmd: 'reopenClosed', label: "Rouvrir l'onglet fermé", enabled: true },
    { cmd: 'tabGrid', label: 'Vue des onglets', enabled: true },
  ],
  items: [
    { cmd: 'viewSource', label: 'Voir le code source', enabled: true },
    { cmd: 'console', label: 'Console (lecture seule)', enabled: true },
    { cmd: 'allowSite', label: 'Autoriser ce site (3 bloquées)', enabled: true },
    { cmd: 'sendTab', label: 'Envoyer à…', enabled: true },
  ],
  zoom: [
    { cmd: 'zoomOut', label: '−', enabled: true },
    { cmd: 'zoomReset', label: '100 %', enabled: false },
    { cmd: 'zoomIn', label: '+', enabled: true },
  ],
  zoomPercent: 100,
  footer: [
    { cmd: 'settings', label: 'Paramètres', enabled: true },
    { cmd: 'diagnostic', label: 'Aide et diagnostic', enabled: true },
  ],
};

const browser = await chromium.launch({ executablePath: process.env.CHROME_PATH || '/usr/bin/google-chrome' });
const context = await browser.newContext({ viewport: { width: 1280, height: 800 }, deviceScaleFactor: 1 });
const page = await context.newPage();
const errors = [];
page.on('console', (m) => { if (m.type() === 'error' || m.type() === 'warning') errors.push(`${m.type()}: ${m.text()}`); });
page.on('pageerror', (e) => errors.push(`exception : ${e.message}`));
await page.route('**/*', (route) => {
  const u = route.request().url();
  if (!u.startsWith(ORIGIN)) return route.abort();
  const file = FILES[u.slice(ORIGIN.length).split('?')[0] || 'index.html'];
  if (!file) return route.fulfill({ status: 404, body: '' });
  return route.fulfill({ status: 200, headers: { 'content-type': file[0], 'content-security-policy': CSP }, body: file[1] });
});
// Canal natif simulé : chaque commande est gardée pour les vérifications.
await page.addInitScript(() => {
  window.__sent = [];
  window.ipc = { postMessage: (s) => window.__sent.push(JSON.parse(s)) };
});
await page.goto(ORIGIN + 'index.html');
await page.waitForFunction(() => window.nyx && window.nyxOnglets && window.nyxBouclier && window.__sent.some((m) => m.cmd === 'ready'));

const sent = () => page.evaluate(() => window.__sent.splice(0));
const update = (s) => page.evaluate((st) => window.nyx.update(st), s);
const shot = async (name, clip) => {
  const path = join(out, name);
  await page.screenshot({ path, clip });
  console.log(`     capture : ${path}`);
};
const BAR = { x: 0, y: 0, width: 1280, height: 120 };

// ── 1. Barre normale, onglet privé dans la barre ────────────────────────
await update(BASE);
check(await page.locator('.tab.private .mask').count() === 1, 'onglet privé : masque à la place du point');
check(await page.locator('.tab:not(.private) .dot').count() === 3, 'onglets normaux : point');
check(await page.evaluate(() => !document.body.classList.contains('private')), 'onglet actif normal : pas de teinte');
check(await page.locator('#url-mask').isHidden(), 'masque de la barre caché');
await shot('1-barre-normale.png', BAR);

// ── 2. Onglet privé actif : teinte + masque dans la barre d'adresse ─────
await update({ ...BASE, url: 'https://banque.example/', private: true,
  tabs: TABS.map((t) => ({ ...t, active: t.id === 3 })) });
check(await page.evaluate(() => document.body.classList.contains('private')), 'onglet privé actif : teinte');
check(await page.locator('#url-mask').isVisible(), 'masque visible dans la barre');
check(await page.locator('#url').getAttribute('placeholder') === 'Recherche privée', 'texte d’aide « Recherche privée »');
await shot('2-onglet-prive.png', BAR);

// ── 3. Suggestions : regroupement, numéro, clavier, souris ──────────────
await update(BASE);
await sent();
await page.click('#url');
await page.keyboard.press('Control+A');
await page.keyboard.type('rus', { delay: 20 });
await page.waitForTimeout(60);
check(!(await sent()).some((m) => m.cmd === 'suggest'), 'rien envoyé avant 120 ms (regroupement)');
await page.waitForTimeout(150);
let msgs = await sent();
const ask = msgs.filter((m) => m.cmd === 'suggest');
check(ask.length === 1 && ask[0].text === 'rus' && Number.isInteger(ask[0].seq) && ask[0].left > 0 && ask[0].width > 200,
  `une seule requête « rus » avec numéro et position (${JSON.stringify(ask[0])})`);
const seq = ask[0].seq;
const ROWS = [
  { kind: 'bookmark', title: 'Rust', url: 'https://www.rust-lang.org/', value: 'https://www.rust-lang.org/' },
  { kind: 'history', title: 'The Rust Programming Language', url: 'https://doc.rust-lang.org/book/', value: 'https://doc.rust-lang.org/book/' },
  { kind: 'history', title: 'rustup.rs — The Rust toolchain installer', url: 'https://rustup.rs/', value: 'https://rustup.rs/' },
  { kind: 'history', title: 'Rust Playground', url: 'https://play.rust-lang.org/', value: 'https://play.rust-lang.org/' },
  { kind: 'search', title: 'rust ownership', url: '', value: 'rust ownership' },
  { kind: 'search', title: 'rust async book', url: '', value: 'rust async book' },
];
await page.evaluate((v) => window.nyxOnglets.suggestions(v), { seq: seq - 1, rows: ROWS });
check(await page.locator('#suggest').isHidden(), 'réponse périmée (autre numéro) ignorée');
await page.evaluate((v) => window.nyxOnglets.suggestions(v), { seq, rows: ROWS.concat(ROWS) });
check(await page.locator('.sg-row').count() === 6, 'au plus 6 lignes');
const box = await page.locator('#suggest').boundingBox();
const field = await page.locator('#url').boundingBox();
check(box && Math.abs(box.y - 80) < 1 && Math.abs(box.height - (8 + 6 * 36)) < 1, `liste sous la barre, 6 × 36 + 8 px (${JSON.stringify(box)})`);
check(box && Math.abs(box.x - field.x) < 1, 'liste alignée sur le champ');
await page.keyboard.press('ArrowDown');
await page.keyboard.press('ArrowDown');
check(await page.inputValue('#url') === ROWS[1].value, '↓↓ : deuxième ligne recopiée');
check(await page.locator('.sg-row.on').count() === 1, 'une ligne en surbrillance');
await shot('3-suggestions.png', { x: 0, y: 0, width: 1280, height: 320 });
await page.keyboard.press('ArrowUp');
await page.keyboard.press('ArrowUp');
check(await page.inputValue('#url') === 'rus', '↑↑ : retour au texte tapé');
await page.keyboard.press('Escape');
check(await page.locator('#suggest').isHidden(), 'Échap ferme la liste');
check(await page.evaluate(() => document.activeElement.id) === 'url', 'Échap : le champ garde le focus (liste d’abord)');
msgs = await sent();
check(msgs.some((m) => m.cmd === 'suggestClose'), 'fermeture signalée à Rust');
await page.keyboard.type('t', { delay: 10 });
await page.waitForTimeout(180);
const again = (await sent()).filter((m) => m.cmd === 'suggest');
check(again.length === 1 && again[0].seq > seq && again[0].text === 'rust', 'nouvelle requête, numéro supérieur');
await page.evaluate((v) => window.nyxOnglets.suggestions(v), { seq: again[0].seq, rows: ROWS });
await page.locator('.sg-row').nth(4).click();
msgs = await sent();
check(msgs.some((m) => m.cmd === 'navigate' && m.text === 'rust ownership'), 'clic sur une recherche : navigation');
check(await page.locator('#suggest').isHidden(), 'liste fermée après le choix');

// ── 4. Menu ⋮ avec le groupe « Onglets » ────────────────────────────────
await update({ ...BASE, menu: MENU });
check(await page.locator('#menu .menu-item').first().textContent() === 'Nouvel onglet privé', 'menu : « Nouvel onglet privé » en tête');
check(await page.locator('#menu .menu-sep').count() === 2, 'menu : séparateur après le groupe Onglets');
const menuBox = await page.locator('#menu').boundingBox();
const expected = 12 + (3 + 4 + 1 + 2) * 32 + 2 * 9;
check(menuBox && Math.abs(menuBox.height - expected) < 1, `hauteur du menu = menu::height (${menuBox && menuBox.height} / ${expected})`);
await page.locator('#menu [data-cmd="reopenClosed"]').click();
check((await sent()).some((m) => m.cmd === 'menuItem' && m.item === 'reopenClosed'), 'menu : « Rouvrir l’onglet fermé » envoyé');
check(await page.locator('#menu .menu-item').last().textContent() === 'Aide et diagnostic', 'menu : « Aide et diagnostic » sous Paramètres');
await page.locator('#menu [data-cmd="diagnostic"]').click();
check((await sent()).some((m) => m.cmd === 'menuItem' && m.item === 'diagnostic'), 'menu : « Aide et diagnostic » envoyé');
await shot('4-menu.png', { x: 900, y: 0, width: 380, height: 460 });
await update(BASE);

// ── 5. Vue des onglets ──────────────────────────────────────────────────
const thumb = await page.evaluate(() => {
  const c = document.createElement('canvas');
  c.width = 320; c.height = 200;
  const g = c.getContext('2d');
  const grad = g.createLinearGradient(0, 0, 320, 200);
  grad.addColorStop(0, '#f6f4ef'); grad.addColorStop(1, '#d9d3c4');
  g.fillStyle = grad; g.fillRect(0, 0, 320, 200);
  g.fillStyle = '#20222c'; g.font = 'bold 22px Georgia'; g.fillText('Les méduses', 18, 44);
  g.fillStyle = '#8a8f9e';
  for (let i = 0; i < 6; i++) g.fillRect(18, 64 + i * 18, 280 - (i % 3) * 40, 7);
  return c.toDataURL('image/png');
});
const GRID = {
  tabs: [
    { id: 1, title: 'Rust — Le langage', url: 'https://www.rust-lang.org/', active: true, asleep: false, thumb },
    { id: 2, title: 'Les méduses, horloges de la mer — Le Monde', url: 'https://www.lemonde.fr/sciences/', active: false, asleep: false, thumb },
    { id: 4, title: 'Nouvel onglet', url: '', active: false, asleep: false, thumb: null },
    { id: 5, title: 'Météo Paris', url: 'https://meteo.example/paris', active: false, asleep: true, thumb: null },
  ],
  private: [{ id: 3, title: 'Banque en ligne', url: 'https://banque.example/', active: false, asleep: false, thumb: null }],
  closed: [
    { index: 0, title: 'Le Monde — Sciences', url: 'https://www.lemonde.fr/sciences/' },
    { index: 1, title: 'Wikipédia — Méduse', url: 'https://fr.wikipedia.org/wiki/M%C3%A9duse' },
  ],
};
await page.evaluate((g) => window.nyxOnglets.grid(g), GRID);
await update({ ...BASE, overlay: { kind: 'tabGrid' } });
check(await page.locator('#grid').isVisible(), 'grille visible (panneau tabGrid)');
check(await page.locator('#grid-normal .card-tab').count() === 4, 'quatre onglets normaux');
check(await page.locator('#grid-private .card-tab.private').count() === 1, 'section privée à part');
check(await page.locator('#grid-private img').count() === 0, 'aucune vignette dans la section privée');
check(await page.locator('#grid-normal img').count() === 2, 'vignettes des onglets normaux');
check(await page.locator('#grid-count').textContent() === '5 ouverts', 'compteur « 5 ouverts »');
check(await page.evaluate(() => document.activeElement.classList.contains('active')), 'focus sur l’onglet actif');
// Une vignette qui n'est pas un PNG en data: est refusée.
await page.evaluate((g) => window.nyxOnglets.grid({ ...g, tabs: [{ ...g.tabs[0], thumb: 'https://evil.example/x.png' }] }), GRID);
check(await page.locator('#grid-normal img').count() === 0, 'vignette non data:image/png ignorée');
await page.evaluate((g) => window.nyxOnglets.grid(g), GRID);
await shot('5-vue-des-onglets.png');
await page.locator('#grid-normal .card-tab').nth(1).click();
check((await sent()).some((m) => m.cmd === 'selectTab' && m.id === 2), 'clic sur une carte : selectTab');
await page.locator('#grid-normal .card-tab').nth(2).locator('.card-close').click();
msgs = await sent();
check(msgs.some((m) => m.cmd === 'closeTab' && m.id === 4) && !msgs.some((m) => m.cmd === 'selectTab'), '× : closeTab sans sélection');
await page.locator('.recent-row').nth(1).click();
check((await sent()).some((m) => m.cmd === 'reopenClosed' && m.index === 1), '« Fermé récemment » : reopenClosed');
await page.click('#grid-new-private');
check((await sent()).some((m) => m.cmd === 'newPrivateTab'), 'bouton « Nouvel onglet privé »');
await page.keyboard.press('Escape');
check((await sent()).some((m) => m.cmd === 'closeOverlay'), 'Échap ferme la grille');

// ── 6. Annonce « Onglet fermé — Rouvrir » ───────────────────────────────
await page.evaluate(() => window.nyxOnglets.closed());
check(await page.locator('#snack').isVisible(), 'annonce visible (grille)');
await shot('6-annonce-grille.png');
await update(BASE);
check(await page.locator('#grid').isHidden(), 'grille fermée');
await page.evaluate(() => window.nyxOnglets.closed());
await shot('7-annonce.png', BAR);
await page.click('#snack-undo');
check((await sent()).some((m) => m.cmd === 'reopenClosed' && m.index === 0), '« Rouvrir » : reopenClosed 0');
check(await page.locator('#snack').isHidden(), 'annonce retirée après « Rouvrir »');
await page.evaluate(() => window.nyxOnglets.closed());
await update({ ...BASE, canReopen: false });
check(await page.locator('#snack').isHidden(), 'plus rien à rouvrir : annonce retirée');
await page.evaluate(() => window.nyxOnglets.closed());
await page.waitForTimeout(5200);
check(await page.locator('#snack').isHidden(), 'annonce retirée après 5 s');
await page.click('#grid-btn');
check((await sent()).some((m) => m.cmd === 'tabGrid'), 'bouton de la barre d’onglets : tabGrid');

// ── 8. Appareils liés : ajouter un téléphone (une étape par écran) ──────
const QR_SVG = '<?xml version="1.0"?><svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 29 29">' +
  '<rect width="29" height="29" fill="#fff"/><path d="M1 1h7v7H1zM21 1h7v7h-7zM1 21h7v7H1zM12 12h5v5h-5z"/></svg>';
const PAIR = {
  kind: 'pairing', stage: 'waiting', qr: QR_SVG, manualCode: '482193', addrs: ['192.168.1.20:47420'],
  expiresAt: Date.now() + 120_000, code: '', device: '', error: '', nobodyCame: false,
};
await update({ ...BASE, overlay: PAIR });
check(await page.locator('#pair').isVisible(), 'panneau d’appairage visible');
check(await page.locator('#pair-qr').isVisible(), 'attente : QR visible');
check(await page.locator('#pair-manual-code').textContent() === '482 193', 'attente : code à saisir « 482 193 »');
check((await page.locator('#pair-addr').textContent()).includes('192.168.1.20:47420'), 'attente : adresse IP et port du PC');
check(/Expire dans [12]:\d\d/.test(await page.locator('#pair-timer').textContent()), 'attente : compte à rebours de 2 min');
check(await page.locator('#pair-code').isHidden(), 'attente : aucun code à comparer');
check(await page.locator('#pair-ok').isHidden() && await page.locator('#pair-cancel').isVisible(), 'attente : Annuler seul');
await shot('8-appairage-qr.png');

await update({ ...BASE, overlay: { ...PAIR, stage: 'confirm', code: '123456', device: 'Pixel 8' } });
check(await page.locator('#pair-title').textContent() === 'Vérifiez le code', 'saisie : « Vérifiez le code »');
check(await page.locator('#pair-sub').textContent() === 'Vérifiez que le téléphone affiche :', 'saisie : consigne');
check(await page.locator('#pair-code').textContent() === '123 456', 'saisie : code de vérification « 123 456 »');
check(await page.locator('#pair-qr').isHidden() && await page.locator('#pair-manual').isHidden(), 'saisie : QR et code à saisir masqués');
check(await page.locator('#pair-ok').isHidden(), 'saisie : rien à valider sur le PC (le téléphone confirme)');
check(await page.locator('#pair-cancel').textContent() === 'Annuler', 'saisie : Annuler disponible');
await shot('9-appairage-verification.png');
await sent();
await page.click('#pair-cancel');
msgs = await sent();
check(msgs.some((m) => m.cmd === 'closeOverlay') && !msgs.some((m) => m.cmd === 'pairAnswer'), 'Annuler : closeOverlay (pas de pairAnswer)');

await update({ ...BASE, overlay: { ...PAIR, stage: 'done', qr: '', manualCode: '', device: 'Pixel 8' } });
check(await page.locator('#pair-title').textContent() === 'Associé ✓', 'fin : « Associé ✓ »');
check((await page.locator('#pair-sub').textContent()).includes('Pixel 8'), 'fin : nom du téléphone');
check(await page.locator('#pair-ok').textContent() === 'Fermer' && await page.locator('#pair-cancel').isHidden(), 'fin : Fermer');
check(await page.locator('#pair-timer').isHidden(), 'fin : plus de compte à rebours');
await shot('10-appairage-associe.png');

await update({ ...BASE, overlay: { ...PAIR, stage: 'done', qr: '', manualCode: '', nobodyCame: true,
  error: 'Délai de 2 minutes dépassé : l’appairage a été annulé.' } });
check(await page.locator('#pair-title').textContent() === 'Appairage non terminé', 'expiré : titre');
check((await page.locator('#pair-hint').textContent()).includes('Autoriser Nyx dans le pare-feu'), 'expiré sans visiteur : piste pare-feu');
check((await page.locator('#pair-hint').textContent()).includes('Type de profil réseau'), 'expiré sans visiteur : profil « Privé »');
await shot('11-appairage-pare-feu.png');
await page.keyboard.press('Escape');
check((await sent()).some((m) => m.cmd === 'closeOverlay'), 'Échap ferme le panneau');
await update(BASE);
check(await page.locator('#pair').isHidden(), 'panneau fermé');
// ── 9. Bouclier NyxGuard : compteur, bulle, commandes ───────────────────
await update(BASE);
check(await page.locator('#shield').isHidden(), 'page sans bouclier (interne) : masqué');
const SHIELD = { blocked: 12, allowed: false, host: 'rust-lang.org', open: false };
await update({ ...BASE, shield: SHIELD });
check(await page.locator('#shield').isVisible(), 'bouclier visible à côté de la barre d’adresse');
check(await page.locator('#shield-count').textContent() === '12', 'compteur « 12 »');
check((await page.locator('#shield').getAttribute('aria-label')) === 'NyxGuard : 12 éléments bloqués', 'libellé accessible');
const sb = await page.locator('#shield').boundingBox();
const ub = await page.locator('#url').boundingBox();
check(sb && ub && sb.x + sb.width <= ub.x + 1 && sb.x + sb.width > ub.x - 40, 'bouclier juste avant le champ d’adresse');
await shot('12-bouclier.png', BAR);
await sent();
await page.click('#shield');
msgs = await sent();
const opened = msgs.find((m) => m.cmd === 'shield');
check(opened && opened.open === true && opened.left > 0, `clic : ouverture demandée avec la position (${JSON.stringify(opened)})`);
await update({ ...BASE, shield: { ...SHIELD, open: true } });
const pb = await page.locator('#shield-pop').boundingBox();
check(pb && Math.abs(pb.width - 272) < 1 && Math.abs(pb.height - 156) < 1 && Math.abs(pb.y - 80) < 1,
  `bulle 272 × 156 sous la barre = bouclier::pop_rect (${JSON.stringify(pb)})`);
check(pb && Math.abs(pb.x - opened.left) < 1, 'bulle alignée sur le bouclier');
check(await page.locator('#shield-n').textContent() === '12 éléments bloqués sur cette page', 'compteur de la bulle');
check(await page.locator('#shield-allow').textContent() === 'Autoriser ce site', '« Autoriser ce site »');
check(await page.evaluate(() => document.activeElement.id) === 'shield-allow', 'focus sur la première action');
await shot('13-bouclier-bulle.png', { x: 0, y: 0, width: 640, height: 260 });
await page.click('#shield-report');
check((await sent()).some((m) => m.cmd === 'shieldAction' && m.action === 'report'), '« Signaler un problème » envoyé');
await page.click('#shield-allow');
check((await sent()).some((m) => m.cmd === 'shieldAction' && m.action === 'allowSite'), '« Autoriser ce site » envoyé');
await page.click('#shield-settings');
check((await sent()).some((m) => m.cmd === 'shieldAction' && m.action === 'settings'), '« Réglages » envoyé');
await page.focus('#shield-allow');
await page.keyboard.press('Escape');
msgs = await sent();
check(msgs.some((m) => m.cmd === 'shield' && m.open === false), 'Échap ferme la bulle');
await update({ ...BASE, shield: { ...SHIELD, allowed: true, blocked: 0, open: true } });
check(await page.locator('#shield-allow').textContent() === 'Réactiver NyxGuard', 'site autorisé : « Réactiver NyxGuard »');
check(await page.evaluate(() => document.getElementById('shield').classList.contains('off')), 'site autorisé : bouclier éteint');
check(await page.locator('#shield-count').textContent() === '', 'site autorisé : pas de compteur');
await shot('14-bouclier-autorise.png', { x: 0, y: 0, width: 640, height: 260 });
await sent();
await page.mouse.click(900, 600);
check((await sent()).some((m) => m.cmd === 'shield' && m.open === false), 'clic à côté : bulle fermée');
await update({ ...BASE, shield: { ...SHIELD, blocked: 4321 } });
check(await page.locator('#shield-count').textContent() === '999+', 'grand compteur borné « 999+ »');
await update({ ...BASE, shield: null });
check(await page.locator('#shield').isHidden() && await page.locator('#shield-pop').isHidden(), 'plus de bouclier : bulle masquée');

check(errors.length === 0, `0 erreur de console${errors.length ? ' : ' + errors.join(' | ') : ''}`);

// ── 10. Paramètres › NyxGuard (page rendue par Rust) ────────────────────
const settingsFile = join(out, 'settings.html');
const built = spawnSync('cargo', ['test', '-q', '-p', 'nyx-win', 'settings_page_for_harness'], {
  cwd: root, env: { ...process.env, NYX_SETTINGS_OUT: settingsFile }, stdio: ['ignore', 'ignore', 'inherit'],
});
check(built.status === 0, 'page des Paramètres rendue par Rust');
const pageCsp = protocolRs.match(/pub const PAGE_CSP: &str = "((?:[^"\\]|\\.)*)";/s)[1].replace(/\\\n\s*/g, '');
const settings = await context.newPage();
const serrors = [];
settings.on('console', (m) => { if (m.type() === 'error' || m.type() === 'warning') serrors.push(`${m.type()}: ${m.text()}`); });
settings.on('pageerror', (e) => serrors.push(`exception : ${e.message}`));
await settings.route('**/*', (route) => {
  const u = route.request().url();
  if (!u.startsWith('https://nyx.localhost/settings')) return route.abort();
  return route.fulfill({ status: 200, headers: { 'content-type': 'text/html; charset=utf-8', 'content-security-policy': pageCsp },
    body: readFileSync(settingsFile, 'utf8') });
});
// Canal natif WebView2 simulé (window.chrome.webview) : actions gardées.
await settings.addInitScript(() => {
  window.__actions = [];
  window.chrome = window.chrome || {};
  window.chrome.webview = { postMessage: (s) => window.__actions.push(JSON.parse(s).url) };
});
await settings.goto('https://nyx.localhost/settings#nyxguard');
const actions = () => settings.evaluate(() => window.__actions.splice(0));
const sec = settings.locator('#nyxguard');
check(await sec.isVisible(), 'section NyxGuard présente');
check((await sec.locator('#ng-status').textContent()).startsWith('Listes à jour le '), '« Listes à jour le … »');
check((await sec.locator('#ng-error').textContent()) === 'Dernière mise à jour impossible : urlhaus', 'échec de la dernière passe affiché');
check(await sec.getByText('Pubs bloquées sur cette page : 23').count() === 1, 'compteur de la page');
check(await sec.getByText('Au total : 18\u202f342').count() === 1, 'compteur total');
check(await sec.getByText('Sites autorisés : 2').count() === 1, '« Sites autorisés : 2 »');
await sec.locator('label.ng-level').nth(1).click();
check((await actions()).includes('nyx://bouclier/niveau?v=strict'), 'niveau Strict demandé');
await sec.locator('#ng-update').click();
check((await actions()).includes('nyx://bouclier/listes'), '« Mettre à jour les listes »');
await sec.locator('.ng-site button').first().click();
check((await actions()).includes('nyx://bouclier/site?h=lemonde.fr'), 'retrait d’un site autorisé');
await sec.getByText('Tout réactiver').click();
check((await actions()).includes('nyx://bouclier/sites/tout'), '« Tout réactiver »');
await sec.locator('[data-action="nyx://bouclier/http?h=vieux-site.example"]').click();
check((await actions()).includes('nyx://bouclier/http?h=vieux-site.example'), 'HTTPS d’abord rétabli pour un site');
await settings.evaluate(() => window.nyxGuardStatus({ text: 'Mise à jour des listes…', error: '', updating: true }));
check(await sec.locator('#ng-update').isDisabled() && await sec.locator('#ng-error').isHidden(), 'état poussé par Nyx : bouton grisé pendant la mise à jour');
check((await sec.locator('#ng-status').textContent()) === 'Mise à jour des listes…', 'état « Mise à jour des listes… »');
await settings.evaluate(() => window.nyxGuardStatus({ text: 'Listes à jour le 4 décembre 2026', error: '', updating: false }));
check(!(await sec.locator('#ng-update').isDisabled()), 'bouton rendu après la mise à jour');
check(await settings.locator('#pays').count() === 1 && await sec.locator('a[href="#pays"]').count() === 1, 'lien vers « Pays bloqués »');
await settings.setViewportSize({ width: 760, height: 1500 });
await sec.scrollIntoViewIfNeeded();
const secBox = await sec.boundingBox();
const secShot = join(out, '15-parametres-nyxguard.png');
await settings.screenshot({ path: secShot, clip: { x: secBox.x, y: secBox.y, width: secBox.width, height: Math.min(secBox.height, 1400) } });
console.log(`     capture : ${secShot}`);
// Économie de données : rangée dans « Navigation » (bouclier::datasaver_row).
await settings.click('#cat-navigation .cat-head');
const saver = settings.locator('[data-s~="navigation.economie"] .toggle');
await saver.waitFor({ state: 'visible' });
await saver.click();
check((await actions()).includes('nyx://bouclier/economie?on=1'), 'économie de données activée (catégorie Navigation)');
check(await sec.locator('[data-toggle*="economie"]').count() === 0, 'plus dans la section NyxGuard');
check(serrors.length === 0, `Paramètres : 0 erreur de console${serrors.length ? ' : ' + serrors.join(' | ') : ''}`);

await browser.close();
console.log(failures ? `\n${failures} échec(s)` : '\nTout est vert.');
process.exit(failures ? 1 : 0);
