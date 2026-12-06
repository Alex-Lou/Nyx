// Banc de l'écran « Importer depuis un autre navigateur » du chrome Windows
// (crates/nyx-win/src/chrome/import.js + import.css), même montage que
// run.mjs : index.html, chrome.js, onglets.js et import.js servis à
// l'origine du chrome avec la CSP de protocol::CHROME_CSP, `window.ipc`
// simulé. Les états (`overlay.view`) ont la forme sérialisée par
// src/browser_import.rs (vérifiée côté Rust par `messages_and_chips`).
// Rend chaque étape (choix, favoris + historique, guide des mots de passe,
// glisser-déposer, import, résumé du fichier, confirmation de suppression,
// résumé final), vérifie les commandes envoyées, capture chaque état et
// exige 0 erreur de console.
//
// Usage (depuis la racine du dépôt) :
//   NODE_PATH=$(npm root -g) node tests/chrome/import.mjs [dossier des captures]
import { createRequire } from 'node:module';
import { mkdirSync, readFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const require = createRequire(import.meta.url);
const { chromium } = require('playwright');

const here = dirname(fileURLToPath(import.meta.url));
const root = join(here, '..', '..');
const chromeDir = join(root, 'crates', 'nyx-win', 'src', 'chrome');
const out = resolve(process.argv[2] || join(root, 'target', 'chrome-shots', 'import'));
mkdirSync(out, { recursive: true });

const themeRs = readFileSync(join(root, 'crates', 'nyx-core', 'src', 'theme.rs'), 'utf8');
const rootMatch = themeRs.match(/pub const ROOT: &str = "((?:[^"\\]|\\.)*)";/s);
if (!rootMatch) throw new Error('theme::ROOT introuvable');
const TOKENS = rootMatch[1].replace(/\\\n\s*/g, '').replace(/\\"/g, '"');
const protocolRs = readFileSync(join(root, 'crates', 'nyx-win', 'src', 'protocol.rs'), 'utf8');
const cspMatch = protocolRs.match(/const CHROME_CSP: &str = "((?:[^"\\]|\\.)*)";/s);
if (!cspMatch) throw new Error('CHROME_CSP introuvable');
const CSP = cspMatch[1].replace(/\\\n\s*/g, '');

const ORIGIN = 'https://nyxui.localhost/';
const file = (name, mime) => [mime, readFileSync(join(chromeDir, name), 'utf8')];
const FILES = {
  'index.html': ['text/html; charset=utf-8', readFileSync(join(chromeDir, 'index.html'), 'utf8').replace('{{TOKENS}}', TOKENS)],
  'chrome.css': file('chrome.css', 'text/css; charset=utf-8'),
  'chrome.js': file('chrome.js', 'text/javascript; charset=utf-8'),
  'onglets.css': file('onglets.css', 'text/css; charset=utf-8'),
  'onglets.js': file('onglets.js', 'text/javascript; charset=utf-8'),
  'bouclier.css': file('bouclier.css', 'text/css; charset=utf-8'),
  'bouclier.js': file('bouclier.js', 'text/javascript; charset=utf-8'),
  'import.css': file('import.css', 'text/css; charset=utf-8'),
  'import.js': file('import.js', 'text/javascript; charset=utf-8'),
  // Animation d'ouverture (banc dédié : tests/chrome/splash.mjs).
  'splash.js': ['text/javascript; charset=utf-8', readFileSync(join(root, 'assets', 'splash', 'splash.js'), 'utf8')],
  'ouverture.js': file('ouverture.js', 'text/javascript; charset=utf-8'),
  // Messages de Nyx (banc dédié : tests/chrome/messages.mjs).
  'messages.css': file('messages.css', 'text/css; charset=utf-8'),
  'messages.js': file('messages.js', 'text/javascript; charset=utf-8'),
};

let failures = 0;
const check = (ok, what) => {
  console.log(`${ok ? 'ok  ' : 'ÉCHEC'} ${what}`);
  if (!ok) failures++;
};

const BASE = {
  tabs: [{ id: 1, title: 'Paramètres', active: true, loading: false, private: false }],
  url: 'nyx://settings', loading: false, canGoBack: false, canGoForward: false, bookmarked: false,
  canBookmark: false, prompt: null, overlay: null, menu: null, capsuleCmd: '', update: null,
  hasUpdate: false, private: false, canReopen: false,
};

// Navigateurs détectés (forme de `browser_import::BrowserView`).
const BROWSERS = [
  { id: 'chrome', name: 'Chrome', initial: 'C', color: '#4285f4', installed: true, passwords: true,
    profiles: [{ label: 'Profil principal', bookmarks: true, history: true },
      { label: 'Travail', bookmarks: true, history: false }] },
  { id: 'brave', name: 'Brave', initial: 'B', color: '#fb542b', installed: true, passwords: true,
    profiles: [{ label: 'Profil principal', bookmarks: true, history: true }] },
  { id: 'edge', name: 'Edge', initial: 'E', color: '#0c8484', installed: true, passwords: true,
    profiles: [{ label: 'Profil principal', bookmarks: false, history: true }] },
  { id: 'opera-gx', name: 'Opera GX', initial: 'GX', color: '#fa1e4e', installed: true, passwords: true, profiles: [] },
  { id: 'firefox', name: 'Firefox', initial: 'F', color: '#ff7139', installed: false, passwords: true,
    profiles: [{ label: 'Profil principal', bookmarks: true, history: true }] },
  { id: 'yandex', name: 'Yandex', initial: 'Y', color: '#fc3f1d', installed: true, passwords: false,
    profiles: [{ label: 'Profil principal', bookmarks: true, history: true }] },
];
const VIEW = { stage: 'choose', browsers: BROWSERS, tasks: [], perMille: 0, cancelling: false, guide: null, results: [], dragging: false };
const overlay = (view, error = '') => ({ ...BASE, overlay: { kind: 'browserImport', view: { ...VIEW, ...view }, error } });

const task = (browser, initial, color, kind, profile, state) => ({ browser, initial, color, kind, profile, ...state });
const TASKS_RUNNING = [
  task('Chrome', 'C', '#4285f4', 'bookmarks', 'Profil principal', { state: 'done', count: 214 }),
  task('Chrome', 'C', '#4285f4', 'history', 'Profil principal', { state: 'running', perMille: 416 }),
  task('Brave', 'B', '#fb542b', 'bookmarks', 'Profil principal', { state: 'pending' }),
  task('Firefox', 'F', '#ff7139', 'bookmarks', 'Profil principal', { state: 'pending' }),
  task('Firefox', 'F', '#ff7139', 'history', 'Profil principal', { state: 'pending' }),
];
const STEPS = [
  'Cliquez sur « Ouvrir Chrome » ci-dessous (ou tapez chrome://password-manager/settings dans Chrome).',
  'Paramètres → « Exporter les mots de passe » → « Télécharger le fichier ». Windows peut demander le code de votre session.',
  'Revenez dans Nyx : « Choisir le fichier CSV », ou déposez le fichier sur cette fenêtre.',
];
const PWVIEW = { file: '', format: '', done: 0, total: 0, perMille: 0, imported: 0, duplicates: 0, conflicts: 0,
  invalid: 0, conflictHosts: [], conflictMore: 0, cancelling: false, cancelled: false, deleted: false };
const guide = (stage, view = {}, extra = {}) => ({
  browser: 'Chrome', initial: 'C', color: '#4285f4', steps: STEPS, open: 'Ouvrir Chrome', index: 1, count: 2,
  stage, view: { ...PWVIEW, ...view }, error: '', ...extra,
});
const DONE_TASKS = [
  task('Chrome', 'C', '#4285f4', 'bookmarks', 'Profil principal', { state: 'done', count: 214 }),
  task('Chrome', 'C', '#4285f4', 'history', 'Profil principal', { state: 'done', count: 4870 }),
  task('Brave', 'B', '#fb542b', 'bookmarks', 'Profil principal', { state: 'done', count: 12 }),
  task('Firefox', 'F', '#ff7139', 'bookmarks', 'Profil principal', { state: 'done', count: 37 }),
  task('Firefox', 'F', '#ff7139', 'history', 'Profil principal',
    { state: 'failed', error: 'historique illisible : copie de places.sqlite impossible' }),
];

const browser = await chromium.launch({ executablePath: process.env.CHROME_PATH || '/usr/bin/google-chrome' });
const context = await browser.newContext({ viewport: { width: 1280, height: 800 }, deviceScaleFactor: 1 });
const page = await context.newPage();
const errors = [];
page.on('console', (m) => { if (m.type() === 'error' || m.type() === 'warning') errors.push(`${m.type()}: ${m.text()}`); });
page.on('pageerror', (e) => errors.push(`exception : ${e.message}`));
await page.route('**/*', (route) => {
  const u = route.request().url();
  if (!u.startsWith(ORIGIN)) return route.abort();
  const f = FILES[u.slice(ORIGIN.length).split('?')[0] || 'index.html'];
  if (!f) return route.fulfill({ status: 404, body: '' });
  return route.fulfill({ status: 200, headers: { 'content-type': f[0], 'content-security-policy': CSP }, body: f[1] });
});
await page.addInitScript(() => {
  window.__sent = [];
  window.ipc = { postMessage: (s) => window.__sent.push(JSON.parse(s)) };
});
await page.goto(ORIGIN + 'index.html');
await page.waitForFunction(() => window.nyx && window.nyxImport && window.__sent.some((m) => m.cmd === 'ready'));

const sent = () => page.evaluate(() => window.__sent.splice(0));
const update = (s) => page.evaluate((st) => window.nyx.update(st), s);
const shot = async (name) => {
  const path = join(out, name);
  await page.screenshot({ path });
  console.log(`     capture : ${path}`);
};
const text = (sel) => page.locator(sel).first().textContent();

// ── 1. Choix des navigateurs ────────────────────────────────────────────
await update(overlay({}));
check(await page.locator('#bimp').isVisible(), 'écran visible');
check(await page.locator('#pwimp').isHidden() && await page.locator('#lock').isHidden(), 'autres panneaux cachés');
check(await page.locator('#bimp .bi-row').count() === BROWSERS.length + 1, 'une ligne par navigateur + « Autre gestionnaire »');
check(await text('#bimp .bi-row[data-browser="opera-gx"] .bi-badge') === 'GX', 'pastille « GX » d’Opera GX');
check(await page.locator('#bimp .bi-row[data-browser="chrome"] .bi-badge').evaluate((e) => getComputedStyle(e).backgroundColor) === 'rgb(66, 133, 244)', 'couleur de Chrome');
check(await page.locator('#bimp .bi-row[data-browser="chrome"] select option').count() === 2, 'Chrome : choix du profil');
check(await page.locator('#bimp .bi-row[data-browser="edge"] input[data-field="bookmarks"]').isDisabled(), 'Edge : pas de favoris → case grisée');
check(await page.locator('#bimp .bi-row[data-browser="opera-gx"] input[data-field="history"]').isDisabled(), 'Opera GX sans profil : historique grisé');
check(await page.locator('#bimp .bi-row[data-browser="yandex"] input[data-field="passwords"]').isDisabled(), 'Yandex : export impossible');
check(await page.locator('#bimp .bi-row[data-browser="chrome"] input[data-field="passwords"]').isChecked(), 'mots de passe proposés pour le premier navigateur');
check(!(await page.locator('#bimp .bi-row[data-browser="brave"] input[data-field="passwords"]').isChecked()), '… et pas pour les autres');
check(await page.evaluate(() => document.activeElement.id) === 'bimp-ok', 'focus sur « Importer »');
await shot('1-choix.png');
// Profil « Travail » (sans historique) : case Historique grisée.
await page.locator('#bimp .bi-row[data-browser="chrome"] select').selectOption('1');
check(await page.locator('#bimp .bi-row[data-browser="chrome"] input[data-field="history"]').isDisabled(), 'profil sans historique : case grisée');
await page.locator('#bimp .bi-row[data-browser="chrome"] select').selectOption('0');
await page.locator('#bimp .bi-row[data-browser="edge"] input[data-field="history"]').uncheck();
await page.locator('#bimp .bi-row[data-browser="other"] input[data-field="passwords"]').check();
// Un nouvel état (même étape) ne remet pas les cases à zéro.
await update(overlay({}, ''));
check(!(await page.locator('#bimp .bi-row[data-browser="edge"] input[data-field="history"]').isChecked()), 'choix gardés entre deux rendus');
await sent();
await page.click('#bimp-ok');
let msgs = await sent();
const start = msgs.find((m) => m.cmd === 'browserImport' && m.action === 'start');
check(Boolean(start) && start.items.length === BROWSERS.length + 1, 'start : un choix par ligne');
const chrome = start && start.items.find((i) => i.browser === 'chrome');
check(chrome && chrome.profile === 0 && chrome.bookmarks && chrome.history && chrome.passwords, 'Chrome : favoris, historique, mots de passe');
const edge = start && start.items.find((i) => i.browser === 'edge');
check(edge && !edge.history, 'Edge : historique décoché');
check(start && start.items.find((i) => i.browser === 'other').passwords, 'Autre gestionnaire : mots de passe');
check(start && start.items.every((i) => Object.keys(i).sort().join() === 'bookmarks,browser,history,passwords,profile'),
  'aucun chemin ni champ inattendu');
await update(overlay({}, 'Cochez au moins un élément à importer'));
check(await text('#bimp-error') === 'Cochez au moins un élément à importer', 'erreur affichée');

// ── 2. Favoris et historique ────────────────────────────────────────────
await update(overlay({ stage: 'running', tasks: TASKS_RUNNING, perMille: 283 }));
check(await page.locator('#bimp .bi-task').count() === 5, 'une ligne par tâche');
check(await text('#bimp .bi-task:nth-child(1) .bi-task-state') === '214 favoris ajoutés', 'tâche finie : compte');
check(await text('#bimp .bi-task:nth-child(2) .bi-task-state') === '42 %', 'tâche en cours : pourcentage');
check(await page.locator('#bimp-total').getAttribute('aria-valuenow') === '28', 'barre globale');
check(await text('#bimp-alt') === 'Annuler' && await page.locator('#bimp-ok').isHidden(), 'seul « Annuler »');
await page.waitForTimeout(300);
await shot('2-favoris-historique.png');
// Mise à jour sur place (pas de reconstruction : la barre glisse).
const before = await page.locator('#bimp .bi-task:nth-child(2)').evaluate((e) => { e.dataset.mark = '1'; return true; });
await update(overlay({ stage: 'running', tasks: TASKS_RUNNING.map((t, i) => (i === 1 ? { ...t, perMille: 833 } : t)), perMille: 366 }));
check(before && await page.locator('#bimp .bi-task:nth-child(2)').getAttribute('data-mark') === '1', 'lignes mises à jour sur place');
check(await page.locator('#bimp .bi-task:nth-child(2) .bi-bar').getAttribute('aria-valuenow') === '83', 'barre de la tâche avancée');
await page.keyboard.press('Escape');
check((await sent()).some((m) => m.cmd === 'browserImport' && m.action === 'cancel'), 'Échap pendant l’import : cancel');

// ── 3. Guide des mots de passe ──────────────────────────────────────────
await update(overlay({ stage: 'passwords', tasks: DONE_TASKS, perMille: 1000, guide: guide('choose') }));
check(await text('#bimp-title') === 'Mots de passe — Chrome', 'titre du guide');
check(await text('#bimp-step') === '1 sur 2', 'rang du navigateur');
check(await page.locator('#bimp .bi-steps li').count() === 3, 'trois étapes numérotées');
check(await text('#bimp-ok') === 'Ouvrir Chrome', 'bouton « Ouvrir Chrome »');
check(await page.locator('#bimp .bi-drop').isVisible(), 'zone de dépôt');
await shot('3-guide-chrome.png');
await page.click('#bimp-ok');
await page.click('#bimp .bi-drop button');
await page.click('#bimp-alt');
msgs = (await sent()).filter((m) => m.cmd === 'browserImport').map((m) => m.action);
check(msgs.join() === 'open,pick,skip', `open, pick, skip (${msgs.join()})`);
await update(overlay({ stage: 'passwords', guide: guide('choose'), dragging: true }));
check(await page.locator('#bimp .bi-drop.over').isVisible() && (await text('#bimp .bi-drop span')) === 'Lâchez le fichier ici',
  'fichier glissé : zone en surbrillance');
await shot('4-glisser-deposer.png');
await update(overlay({ stage: 'passwords', guide: guide('choose', {}, { error: 'Ce fichier n\'est pas un export de mots de passe reconnu (colonnes adresse et mot de passe absentes)' }) }));
check((await text('#bimp-error')).startsWith('Ce fichier n\'est pas'), 'erreur du guide affichée');
// Firefox, pas installé ici : pas de bouton « Ouvrir ».
await update(overlay({ stage: 'passwords', guide: guide('choose', {}, { browser: 'Firefox', initial: 'F', color: '#ff7139', open: '', index: 2 }) }));
check(await page.locator('#bimp-ok').isHidden() && await text('#bimp-alt') === 'Passer', 'non installé : pas de « Ouvrir », dernier : « Passer »');

const running = { file: 'Chrome Passwords.csv', format: 'Chrome, Brave, Edge, Opera ou Vivaldi', done: 150, total: 412,
  perMille: 364, imported: 140, duplicates: 10 };
await update(overlay({ stage: 'passwords', guide: guide('running', running) }));
check(await page.locator('#bimp-pwbar').getAttribute('aria-valuenow') === '36', 'barre des mots de passe');
check((await page.locator('#bimp-body').textContent()).includes('150 sur 412 · 140 importés · 10 déjà présents'), 'comptes pendant l’import');
await page.waitForTimeout(300);
await shot('5-mots-de-passe-en-cours.png');
const done = { ...running, done: 412, perMille: 1000, imported: 389, duplicates: 18, conflicts: 2, invalid: 3,
  conflictHosts: ['banque.example', 'github.com'] };
await update(overlay({ stage: 'passwords', guide: guide('done', done) }));
check(await page.locator('#bimp .bi-check').isVisible(), 'coche de fin');
const countsText = await page.locator('#bimp .bi-counts').textContent();
check(['389Importés', '18Déjà présents', '2Conflits', '3Ignorés'].every((s) => countsText.includes(s)), 'comptes importés / doublons / conflits / ignorés');
check((await page.locator('#bimp .bi-warn').textContent()).includes('en clair'), 'avertissement : mots de passe en clair');
check(await text('#bimp-ok') === 'Supprimer le fichier' && await page.locator('#bimp-ok.danger').count() === 1, 'suppression proposée (danger)');
check(await text('#bimp-alt') === 'Navigateur suivant', '« Navigateur suivant »');
await page.waitForTimeout(600);
await shot('6-mots-de-passe-termine.png');
await page.click('#bimp-ok');
check((await sent()).some((m) => m.action === 'delete'), 'delete envoyé');
await update(overlay({ stage: 'passwords', guide: guide('confirmDelete', done) }));
check(await text('#bimp-ok') === 'Écraser et supprimer' && (await text('#bimp .bi-warn')).includes('écrasé puis supprimé'), 'confirmation claire');
await shot('7-confirmer-suppression.png');
await page.keyboard.press('Escape');
check((await sent()).some((m) => m.action === 'back'), 'Échap : retour');
await update(overlay({ stage: 'passwords', guide: guide('confirmDelete', done) }));
await page.click('#bimp-ok');
check((await sent()).some((m) => m.action === 'deleteConfirmed'), 'deleteConfirmed envoyé');
await update(overlay({ stage: 'passwords', guide: guide('done', { ...done, deleted: true }) }));
check(await page.locator('#bimp-ok').isHidden() && (await text('#bimp .bi-warn')) === 'Fichier exporté écrasé puis supprimé.', 'fichier supprimé : bouton retiré');
await page.click('#bimp-alt');
check((await sent()).some((m) => m.action === 'next'), 'next envoyé');

// ── 4. Résumé final ─────────────────────────────────────────────────────
await update(overlay({ stage: 'summary', tasks: DONE_TASKS, perMille: 1000,
  results: [{ browser: 'Chrome', summary: '389 importés, 18 déjà présents, 2 conflits (existant conservé), 3 ignorés' },
    { browser: 'Autre gestionnaire', summary: null }] }));
check(await text('#bimp-title') === 'Import terminé', 'résumé');
check(await page.locator('#bimp .bi-task').count() === 5 && await page.locator('#bimp .bi-task .bi-bar').count() === 0, 'bilan des tâches sans barres');
check((await text('#bimp .bi-task:nth-child(5) .bi-task-state')).startsWith('Échec : historique illisible'), 'échec expliqué');
check((await page.locator('#bimp .bi-results').textContent()).includes('passé'), 'navigateur passé signalé');
await page.waitForTimeout(600);
await shot('8-resume.png');
await page.click('#bimp-ok');
check((await sent()).some((m) => m.cmd === 'closeOverlay'), '« Terminé » ferme l’écran');
await update(BASE);
check(await page.locator('#bimp').isHidden(), 'écran caché sans panneau');

// ── 5. Aucun navigateur détecté, petite fenêtre ─────────────────────────
await page.setViewportSize({ width: 480, height: 640 });
await update(overlay({ browsers: [] }));
check((await text('#bimp-body .sub')).startsWith('Aucun navigateur détecté'), 'aucun navigateur : message');
check(await page.locator('#bimp .bi-row[data-browser="other"] input').isChecked(), 'aucun navigateur : « Autre » coché d’office');
check(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth), 'pas de défilement horizontal à 480 px');
await shot('9-aucun-navigateur-480.png');

check(errors.length === 0, `0 erreur de console${errors.length ? ' : ' + errors.join(' | ') : ''}`);
await browser.close();
console.log(failures ? `\n${failures} échec(s)` : '\nTout est vert.');
process.exit(failures ? 1 : 0);
