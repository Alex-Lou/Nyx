// Banc des messages de Nyx (crates/nyx-win/src/chrome/messages.js +
// messages.css), même montage que tests/chrome/run.mjs (origine du chrome,
// CSP de protocol::CHROME_CSP, `window.ipc` simulé) :
//  1. bulle « Nyx s'est fermé brusquement la dernière fois » : textes,
//     « Rouvrir mes onglets » seulement si des onglets dorment, détails
//     REPLIÉS puis dépliés (rapport en police mono), « Copier le rapport »
//     (presse-papiers), « Continuer » et Échap ferment, zone annoncée à
//     Rust (`bubble` plein écran puis rien), `crashReopen` envoyé ;
//  2. bulle « Nyx a évité une fermeture » : texte simple, détails repliés,
//     dépliage, ✕ ; zone = rectangle de la bulle ;
//  3. petite info (window.nyx.toast) : même bulle, disparaît seule.
// Capture chaque état et exige 0 erreur de console.
//
// Usage (depuis la racine du dépôt) :
//   NODE_PATH=$(npm root -g) node tests/chrome/messages.mjs [dossier des captures]
// Variables : CHROME_PATH (défaut /usr/bin/google-chrome).
import { createRequire } from 'node:module';
import { mkdirSync, readFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const require = createRequire(import.meta.url);
const { chromium } = require('playwright');

const here = dirname(fileURLToPath(import.meta.url));
const root = join(here, '..', '..');
const chromeDir = join(root, 'crates', 'nyx-win', 'src', 'chrome');
const out = resolve(process.argv[2] || join(root, 'target', 'chrome-shots', 'messages'));
mkdirSync(out, { recursive: true });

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

let failures = 0;
const check = (ok, what) => {
  console.log(`${ok ? 'ok  ' : 'ÉCHEC'} ${what}`);
  if (!ok) failures++;
};

const BASE = {
  tabs: [{ id: 1, title: 'Nouvel onglet', active: true, loading: false, private: false }], url: '', loading: false,
  canGoBack: false, canGoForward: false, bookmarked: false, canBookmark: true, prompt: null, overlay: null, menu: null,
  capsuleCmd: '', update: null, hasUpdate: false, private: false, canReopen: false, shield: null, splash: null,
};
const REPORT = `=== Nyx a planté (exception native) ===
version : v0.18.3
quand : 6 déc. 2026, 13:42
cause : panique de Nyx
  message : exemple de message d'erreur interne
  emplacement : crates/nyx-win/src/app/mod.rs:812:9
code : 0x80000003 (point d'arrêt)
pile native :
  EmbeddedBrowserWebView.dll+0x12E3C5
  Nyx.exe+0x477070
dernières étapes :
  History { tab: 1 }
  wv:chrome.evaluate_script(état)`;
const RECOVERED = `version : v0.18.3
cause : panique de Nyx, rattrapée
  exemple de message d'erreur interne (crates/nyx-win/src/app/mod.rs:812:9)
dernières étapes :
  History { tab: 1 }`;

const browser = await chromium.launch({ executablePath: process.env.CHROME_PATH || '/usr/bin/google-chrome' });
const context = await browser.newContext({ viewport: { width: 1280, height: 800 }, deviceScaleFactor: 1 });
await context.grantPermissions(['clipboard-read', 'clipboard-write'], { origin: ORIGIN.slice(0, -1) });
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
await page.waitForFunction(() => window.nyx && window.nyxMessages && window.__sent.some((m) => m.cmd === 'ready'));
await page.evaluate((s) => window.nyx.update(s), BASE);

const sent = () => page.evaluate(() => window.__sent.splice(0));
const frame = () => page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
const bubbles = (list) => list.filter((m) => m.cmd === 'bubble');
const shot = async (name) => {
  const path = join(out, name);
  await page.waitForTimeout(300); // fondu d'apparition fini
  await page.screenshot({ path });
  console.log(`     capture : ${path}`);
};

// ── 1. Après une fermeture brusque ───────────────────────────────────────
await sent();
await page.evaluate((report) => window.nyxMessages.crash({ report, sleeping: true }), REPORT);
await frame();
const modal = page.locator('#msg');
check(await modal.isVisible(), 'plantage : bulle visible');
check(await page.locator('#msg-title').textContent() === "Nyx s'est fermé brusquement la dernière fois", 'plantage : titre');
check(await page.locator('#msg-text').textContent() === 'Désolé. Tes onglets, favoris et mots de passe sont intacts.', 'plantage : phrase qui rassure');
check(await page.locator('#msg-more').textContent() === 'La page ouverte à ce moment-là attend en sommeil.', 'plantage : page en sommeil');
check(await page.locator('#msg-ok').textContent() === 'Continuer' && await page.locator('#msg-alt').textContent() === 'Rouvrir mes onglets', 'plantage : Continuer + Rouvrir mes onglets');
check(await page.evaluate(() => document.activeElement && document.activeElement.id === 'msg-ok'), 'plantage : Continuer a le focus');
check(await page.evaluate(() => !document.getElementById('msg-tech').open) && await page.locator('#msg-report').isHidden(), 'plantage : détails REPLIÉS par défaut');
check(await page.locator('.msg-bubble .msg-logo path').count() === 2, 'plantage : logo lune + vague');
let z = bubbles(await sent());
check(z.length === 1 && z[0].full === true, `plantage : zone plein écran annoncée (${JSON.stringify(z)})`);
await shot('1-plantage.png');

await page.locator('#msg-tech summary').click();
await frame();
check(await page.locator('#msg-report').isVisible(), 'plantage : détails dépliés');
check(await page.locator('#msg-report').textContent() === REPORT, 'plantage : rapport complet');
check(await page.evaluate(() => getComputedStyle(document.getElementById('msg-report')).fontFamily.includes('Mono')), 'plantage : rapport en police mono');
await page.locator('#msg .msg-copy').click();
await page.waitForFunction(() => document.querySelector('#msg .msg-copy').textContent !== 'Copier le rapport');
check(await page.locator('#msg .msg-copy').textContent() === 'Copié ✓', 'plantage : « Copié ✓ »');
check(await page.evaluate(() => navigator.clipboard.readText()) === REPORT, 'plantage : rapport dans le presse-papiers');
await shot('2-plantage-details.png');

await page.locator('#msg-ok').click();
await frame();
check(await modal.isHidden(), 'Continuer : bulle fermée');
z = await sent();
check(bubbles(z).length === 1 && Object.keys(bubbles(z)[0]).length === 1, `Continuer : zone rendue à Nyx (${JSON.stringify(z)})`);
check(!z.some((m) => m.cmd === 'crashReopen'), 'Continuer : rien rouvert');

// Rouvrir mes onglets ; puis sans onglet en sommeil : bouton absent ; Échap.
await page.evaluate((report) => window.nyxMessages.crash({ report, sleeping: true }), REPORT);
await frame();
check(await page.evaluate(() => !document.getElementById('msg-tech').open), 'réaffichée : détails repliés à nouveau');
await page.locator('#msg-alt').click();
await frame();
z = await sent();
check(z.some((m) => m.cmd === 'crashReopen') && await modal.isHidden(), 'Rouvrir mes onglets : crashReopen, bulle fermée');
await page.evaluate((report) => window.nyxMessages.crash({ report, sleeping: false }), REPORT);
await frame();
check(await page.locator('#msg-alt').isHidden() && await page.locator('#msg-more').isHidden(), 'sans onglet en sommeil : ni bouton ni phrase');
await shot('3-plantage-sans-onglets.png');
await page.keyboard.press('Escape');
await frame();
check(await modal.isHidden(), 'Échap : bulle fermée');
await sent();

// ── 2. Fermeture évitée ──────────────────────────────────────────────────
await page.evaluate((d) => window.nyxMessages.recovered(d), RECOVERED);
await frame();
const toast = page.locator('#msg-toast');
check(await toast.isVisible(), 'fermeture évitée : bulle visible');
check(await page.locator('#msg-toast-title').textContent() === 'Nyx a évité une fermeture', 'fermeture évitée : titre');
check(await page.locator('#msg-toast-text').textContent() === 'Tout va bien, tu peux continuer.', 'fermeture évitée : texte');
check(await page.evaluate(() => !document.getElementById('msg-toast-tech').open) && await page.locator('#msg-toast-report').isHidden(), 'fermeture évitée : détails REPLIÉS');
const box = await toast.boundingBox();
check(box.y >= 80, `fermeture évitée : sous la barre (y = ${box.y})`);
z = bubbles(await sent());
const r = z[z.length - 1] || {};
check(z.length >= 1 && !r.full && Math.abs(r.x - box.x) <= 1 && Math.abs(r.y - box.y) <= 1 && r.w >= box.width && r.h >= box.height,
  `fermeture évitée : zone = rectangle de la bulle (${JSON.stringify(r)})`);
await shot('4-fermeture-evitee.png');
await page.locator('#msg-toast-tech summary').click();
await frame();
check(await page.locator('#msg-toast-report').textContent() === RECOVERED, 'fermeture évitée : détails dépliés');
z = bubbles(await sent());
check(z.length === 1 && z[0].h > r.h, `fermeture évitée : zone agrandie au dépliage (${JSON.stringify(z)})`);
await page.locator('#msg-toast .msg-copy').click();
await page.waitForFunction(() => document.querySelector('#msg-toast .msg-copy').textContent === 'Copié ✓');
check(await page.evaluate(() => navigator.clipboard.readText()) === RECOVERED, 'fermeture évitée : rapport copié');
await page.mouse.move(5, 790);
await shot('5-fermeture-evitee-details.png');
await page.waitForTimeout(5600);
check(await toast.isVisible(), 'détails ouverts : la bulle reste');
await page.locator('#msg-toast-x').click();
await frame();
check(await toast.isHidden(), '✕ : bulle fermée');
z = bubbles(await sent());
check(z.length >= 1 && Object.keys(z[z.length - 1]).length === 1, `✕ : zone rendue à Nyx (${JSON.stringify(z)})`);
// Souris ailleurs : la minuterie des petites infos n'est coupée qu'au survol.
await page.mouse.move(5, 790);

// ── 3. Petite info ───────────────────────────────────────────────────────
await page.evaluate(() => window.nyx.toast('Nyx v0.18.3 est installé : il sera utilisé au prochain lancement'));
await frame();
check(await toast.isVisible() && await page.locator('#msg-toast-tech').isHidden(), 'petite info : bulle sans détails');
check(await page.locator('#msg-toast-text').textContent() === 'Nyx v0.18.3 est installé : il sera utilisé au prochain lancement', 'petite info : texte');
await shot('6-petite-info.png');
await page.evaluate(() => window.nyxMessages.toast({ title: '', text: "La sauvegarde n'a pas pu être enregistrée ici. Choisis un autre dossier.", details: 'écriture de D:\\x.nyxbak : Accès refusé. (os error 5)' }));
await frame();
check(await page.locator('#msg-toast-tech').isVisible() && await page.evaluate(() => !document.getElementById('msg-toast-tech').open), 'erreur : détail technique replié');
await shot('7-erreur-avec-details.png');
await page.waitForTimeout(15600);
check(await toast.isHidden(), 'petite info : disparaît seule');
z = bubbles(await sent());
check(z.length >= 1 && Object.keys(z[z.length - 1]).length === 1, 'petite info : zone rendue à Nyx');

check(errors.length === 0, `0 erreur de console${errors.length ? ' : ' + errors.join(' | ') : ''}`);
await browser.close();
console.log(failures ? `\n${failures} échec(s).` : '\nTout est vert.');
process.exit(failures ? 1 : 0);
