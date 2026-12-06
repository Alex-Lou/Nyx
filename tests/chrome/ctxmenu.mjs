// Banc du menu du clic droit de Nyx (à la place de celui d'Edge) :
// crates/nyx-win/src/ctxmenu.rs (entrées, position, hauteur) rendu par
// chrome.js / chrome.css, même montage que tests/chrome/messages.mjs
// (origine du chrome, CSP de protocol::CHROME_CSP, `window.ipc` simulé).
// Les menus viennent de Rust (test `views_for_harness`, dossier
// NYX_CTXMENU_OUT) :
//  1. lien : « Ouvrir le lien dans un nouvel onglet », « Copier le lien »,
//     position et hauteur EXACTES de Rust (la WebView du chrome est
//     découpée à ce rectangle), première entrée focalisée, clic → `ctxItem`
//     avec l'identifiant du menu ;
//  2. image + lien (séparateur), sélection (« Rechercher « … » »), champ
//     de saisie (« Coller » grisé : presse-papiers vide), page dans le coin
//     de la fenêtre (retourné, reste dans la fenêtre) ;
//  3. clavier : flèches, Échap → `ctxClose` ; clic à côté → `ctxClose` ;
//  4. jamais « Inspecter », « Imprimer », ni autre entrée d'Edge ;
//  5. demandes des sites (à la place des bulles d'Edge) : autorisation
//     (Autoriser / Refuser), identifiant demandé par un site (identifiant +
//     mot de passe masqué, envoyés puis mot de passe effacé) ;
//  6. recherche dans la page (Ctrl+F) : barre de Nyx sous la barre
//     d'outils (40 px), texte envoyé, « 2 sur 7 », Entrée / Maj+Entrée,
//     « Aucun résultat », Échap.
// Capture chaque état et exige 0 erreur de console.
//
// Usage (depuis la racine du dépôt) :
//   NODE_PATH=$(npm root -g) node tests/chrome/ctxmenu.mjs [dossier des captures]
// Variables : CHROME_PATH (défaut /usr/bin/google-chrome).
import { createRequire } from 'node:module';
import { spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const require = createRequire(import.meta.url);
const { chromium } = require('playwright');

const here = dirname(fileURLToPath(import.meta.url));
const root = join(here, '..', '..');
const chromeDir = join(root, 'crates', 'nyx-win', 'src', 'chrome');
const out = resolve(process.argv[2] || join(root, 'target', 'chrome-shots', 'ctxmenu'));
mkdirSync(out, { recursive: true });

let failures = 0;
const check = (ok, what) => {
  console.log(`${ok ? 'ok  ' : 'ÉCHEC'} ${what}`);
  if (!ok) failures++;
};

// Menus calculés par Rust.
const dir = mkdtempSync(join(tmpdir(), 'nyx-ctxmenu-'));
const built = spawnSync('cargo', ['test', '-q', '-p', 'nyx-win', 'views_for_harness'], {
  cwd: root, env: { ...process.env, NYX_CTXMENU_OUT: dir }, stdio: ['ignore', 'ignore', 'inherit'],
});
check(built.status === 0, 'menus rendus par Rust');
const MENUS = {};
for (const name of ['lien', 'image-lien', 'selection', 'champ', 'page-coin']) {
  MENUS[name] = JSON.parse(readFileSync(join(dir, `${name}.json`), 'utf8'));
}
rmSync(dir, { recursive: true, force: true });

const themeRs = readFileSync(join(root, 'crates', 'nyx-core', 'src', 'theme.rs'), 'utf8');
const TOKENS = themeRs.match(/pub const ROOT: &str = "((?:[^"\\]|\\.)*)";/s)[1].replace(/\\\n\s*/g, '').replace(/\\"/g, '"');
const protocolRs = readFileSync(join(root, 'crates', 'nyx-win', 'src', 'protocol.rs'), 'utf8');
const CSP = protocolRs.match(/const CHROME_CSP: &str = "((?:[^"\\]|\\.)*)";/s)[1].replace(/\\\n\s*/g, '');

const ORIGIN = 'https://nyxui.localhost/';
const FILES = {
  'index.html': ['text/html; charset=utf-8', readFileSync(join(chromeDir, 'index.html'), 'utf8').replace('{{TOKENS}}', TOKENS)],
  'splash.js': ['text/javascript; charset=utf-8', readFileSync(join(root, 'assets', 'splash', 'splash.js'), 'utf8')],
};
for (const f of ['chrome.css', 'onglets.css', 'bouclier.css', 'import.css', 'messages.css']) FILES[f] = ['text/css; charset=utf-8', readFileSync(join(chromeDir, f), 'utf8')];
for (const f of ['chrome.js', 'onglets.js', 'bouclier.js', 'import.js', 'ouverture.js', 'messages.js']) FILES[f] = ['text/javascript; charset=utf-8', readFileSync(join(chromeDir, f), 'utf8')];

const BASE = {
  tabs: [{ id: 1, title: 'Exemple', active: true, loading: false, private: false }], url: 'https://a.example/', loading: false,
  canGoBack: true, canGoForward: false, bookmarked: false, canBookmark: true, prompt: null, overlay: null, menu: null, ctx: null,
  capsuleCmd: '', update: null, hasUpdate: false, private: false, canReopen: false, shield: null, splash: null,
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
await page.addInitScript(() => {
  window.__sent = [];
  window.ipc = { postMessage: (s) => window.__sent.push(JSON.parse(s)) };
});
await page.goto(ORIGIN + 'index.html');
await page.waitForFunction(() => window.nyx && window.__sent.some((m) => m.cmd === 'ready'));
await page.evaluate((s) => window.nyx.update(s), BASE);

const sent = () => page.evaluate(() => window.__sent.splice(0));
const show = (name) => page.evaluate((s) => window.nyx.update(s), { ...BASE, ctx: MENUS[name].view });
const hide = () => page.evaluate((s) => window.nyx.update(s), BASE);
const labels = () => page.locator('#ctx .menu-item').allInnerTexts();
const box = () => page.locator('#ctx').boundingBox();
const shot = async (name) => {
  const path = join(out, name);
  await page.screenshot({ path });
  console.log(`     capture : ${path}`);
};
const sameRect = async (name) => {
  const b = await box();
  const m = MENUS[name];
  return b && Math.abs(b.x - m.view.x) < 0.5 && Math.abs(b.y - m.view.y) < 0.5 && Math.abs(b.width - m.w) < 0.5 && Math.abs(b.height - m.h) < 0.5;
};

// ── 1. Lien ──────────────────────────────────────────────────────────────
await sent();
await show('lien');
check(await page.locator('#ctx').isVisible(), 'lien : menu visible');
check(JSON.stringify(await labels()) === JSON.stringify(['Ouvrir le lien dans un nouvel onglet', 'Copier le lien']), `lien : entrées (${await labels()})`);
check(await sameRect('lien'), `lien : rectangle = celui de Rust (${JSON.stringify(await box())})`);
check(await page.evaluate(() => document.activeElement && document.activeElement.dataset.cmd === 'openLinkTab'), 'lien : première entrée focalisée');
await shot('01-lien.png');
await page.locator('#ctx .menu-item', { hasText: 'Ouvrir le lien' }).click();
let msgs = await sent();
check(msgs.some((m) => m.cmd === 'ctxItem' && m.id === MENUS.lien.view.id && m.item === 'openLinkTab'), `lien : clic → ctxItem (${JSON.stringify(msgs)})`);
await hide();
check(await page.locator('#ctx').isHidden(), 'lien : menu refermé par Rust');

// ── 2. Autres cibles ─────────────────────────────────────────────────────
await show('image-lien');
check(JSON.stringify(await labels()) === JSON.stringify(['Ouvrir le lien dans un nouvel onglet', 'Copier le lien', "Enregistrer l'image…", "Copier l'image"]), 'image + lien : entrées');
check(await page.locator('#ctx .menu-sep').count() === 1, 'image + lien : un séparateur');
check(await sameRect('image-lien'), 'image + lien : rectangle = celui de Rust (séparateur compris)');
await shot('02-image-lien.png');
await hide();

await show('selection');
check(JSON.stringify(await labels()) === JSON.stringify(['Copier', 'Rechercher « Nyx, le navigateur de la… »']), `sélection : entrées (${await labels()})`);
check(await sameRect('selection'), 'sélection : rectangle = celui de Rust');
await shot('03-selection.png');
await page.locator('#ctx .menu-item', { hasText: 'Copier' }).click();
msgs = await sent();
check(msgs.some((m) => m.cmd === 'ctxItem' && m.item === 'copy'), 'sélection : Copier → commande du moteur');
await hide();

await show('champ');
check(JSON.stringify(await labels()) === JSON.stringify(['Couper', 'Copier', 'Coller', 'Tout sélectionner']), 'champ : entrées');
check(await page.locator('#ctx .menu-item[data-cmd="paste"]').isDisabled(), 'champ : « Coller » grisé (presse-papiers vide)');
await page.locator('#ctx .menu-item[data-cmd="paste"]').click({ force: true });
check(!(await sent()).some((m) => m.cmd === 'ctxItem'), 'champ : entrée grisée sans effet');
await shot('04-champ.png');
await hide();

await show('page-coin');
check(JSON.stringify(await labels()) === JSON.stringify(['Précédent', 'Suivant', 'Actualiser']), 'page : Précédent / Suivant / Actualiser');
check(await page.locator('#ctx .menu-item[data-cmd="forward"]').isDisabled(), 'page : « Suivant » grisé (pas d\'historique)');
const b = await box();
check(b.x + b.width <= 1280 && b.y + b.height <= 800 && await sameRect('page-coin'), 'page : retourné dans le coin, reste dans la fenêtre');
await shot('05-page-coin.png');

// ── 3. Clavier, clic à côté ──────────────────────────────────────────────
await sent();
await page.keyboard.press('ArrowDown');
check(await page.evaluate(() => document.activeElement.dataset.cmd === 'reload'), 'clavier : flèche bas saute l\'entrée grisée');
await page.keyboard.press('Escape');
msgs = await sent();
check(msgs.some((m) => m.cmd === 'ctxClose'), 'clavier : Échap → ctxClose');
await hide();
await show('lien');
await sent();
await page.mouse.click(640, 20);
msgs = await sent();
check(msgs.some((m) => m.cmd === 'ctxClose'), 'clic à côté → ctxClose');
await hide();

// ── 4. Rien d'Edge ───────────────────────────────────────────────────────
for (const name of Object.keys(MENUS)) {
  const all = MENUS[name].view.items.map((e) => e.label).join(' | ');
  check(!/Inspecter|Imprimer|QR|Edge|Lire à voix haute|Rechercher sur le web/.test(all), `${name} : aucune entrée d'Edge (${all})`);
}

// ── 5. Demandes des sites : questions de Nyx (jamais les bulles d'Edge) ─
await page.evaluate((s) => window.nyx.update(s), { ...BASE, prompt: { id: 41, text: 'visio.example veut utiliser ta caméra.', yes: 'Autoriser', no: 'Refuser', input: null } });
check(await page.locator('#prompt').isVisible() && await page.locator('#prompt-pass').isHidden() && await page.locator('#prompt-input').isHidden(), 'autorisation : question sans champ');
check(await page.locator('#prompt-yes').textContent() === 'Autoriser' && await page.locator('#prompt-no').textContent() === 'Refuser', 'autorisation : Autoriser / Refuser');
await shot('06-autorisation.png');
await sent();
await page.locator('#prompt-no').click();
msgs = await sent();
check(msgs.length === 1 && msgs[0].cmd === 'promptAnswer' && msgs[0].id === 41 && msgs[0].yes === false && !('secret' in msgs[0]), 'autorisation : Refuser → réponse');

await page.evaluate((s) => window.nyx.update(s), { ...BASE, prompt: { id: 42, text: 'nas.example demande un identifiant et un mot de passe.', yes: 'Se connecter', no: 'Annuler', input: '', login: true } });
check(await page.locator('#prompt-input').isVisible() && await page.locator('#prompt-pass').isVisible(), 'identifiant : deux champs');
check(await page.locator('#prompt-input').getAttribute('placeholder') === 'Identifiant' && await page.locator('#prompt-pass').getAttribute('type') === 'password', 'identifiant : identifiant + mot de passe masqué');
check(await page.evaluate(() => document.activeElement.id === 'prompt-input'), 'identifiant : focus sur l\'identifiant');
await page.locator('#prompt-input').fill('admin');
await page.locator('#prompt-pass').fill('s3cret');
await shot('07-identifiant.png');
await sent();
await page.locator('#prompt-pass').press('Enter');
msgs = await sent();
check(msgs.length === 1 && msgs[0].id === 42 && msgs[0].yes === true && msgs[0].value === 'admin' && msgs[0].secret === 's3cret', 'identifiant : Entrée → identifiant + mot de passe envoyés');
check(await page.locator('#prompt-pass').inputValue() === '', 'identifiant : mot de passe effacé aussitôt');
await page.evaluate((s) => window.nyx.update(s), { ...BASE, prompt: { id: 43, text: 'Question', yes: 'OK', no: null, input: '' } });
check(await page.locator('#prompt-pass').isHidden() && await page.locator('#prompt-input').getAttribute('placeholder') === '', 'prompt() d\'une page : un seul champ, comme avant');
await hide();

// ── 6. Recherche dans la page : barre de Nyx (jamais celle d'Edge) ──────
await sent();
await page.evaluate((s) => window.nyx.update(s), { ...BASE, find: { id: 1, active: 0, count: 0, searched: false } });
check(await page.locator('#find').isVisible(), 'recherche : barre visible');
check(await page.evaluate(() => document.activeElement.id === 'find-input'), 'recherche : champ focalisé à l\'ouverture');
const findBox = await page.locator('#find').boundingBox();
const barBox = await page.locator('#bar').boundingBox();
check(Math.abs(findBox.height - 40) < 0.5 && Math.abs(findBox.y - (barBox.y + barBox.height)) < 0.5, `recherche : 40 px sous la barre (FIND_HEIGHT) (${JSON.stringify(findBox)})`);
await page.locator('#find-input').fill('nuit');
await page.waitForTimeout(250);
msgs = await sent();
check(msgs.some((m) => m.cmd === 'find' && m.text === 'nuit'), `recherche : texte envoyé (${JSON.stringify(msgs)})`);
await page.evaluate((s) => window.nyx.update(s), { ...BASE, find: { id: 1, active: 2, count: 7, searched: true } });
check(await page.locator('#find-count').textContent() === '2 sur 7', 'recherche : « 2 sur 7 »');
await shot('08-recherche.png');
await page.locator('#find-input').press('Enter');
await page.locator('#find-input').press('Shift+Enter');
msgs = await sent();
check(msgs.filter((m) => m.cmd === 'findStep').map((m) => m.forward).join() === 'true,false', 'recherche : Entrée / Maj+Entrée');
await page.evaluate((s) => window.nyx.update(s), { ...BASE, find: { id: 1, active: -1, count: 0, searched: true } });
check(await page.locator('#find-count').textContent() === 'Aucun résultat' && await page.locator('#find.none').count() === 1, 'recherche : « Aucun résultat »');
await page.locator('#find-input').press('Escape');
msgs = await sent();
check(msgs.some((m) => m.cmd === 'findClose'), 'recherche : Échap → findClose');
await hide();
check(await page.locator('#find').isHidden(), 'recherche : barre fermée par Rust');

check(errors.length === 0, `0 erreur de console${errors.length ? ' : ' + errors.join(' | ') : ''}`);
await browser.close();
console.log(failures ? `\n${failures} échec(s)` : '\nTout est bon.');
process.exit(failures ? 1 : 0);
