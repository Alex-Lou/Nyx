// Banc de la fenêtre de l'installateur (crates/nyx-setup/src/ui/setup.html),
// servie comme dans Nyx-Setup.exe (https://nyxsetup.localhost/, CSP de
// ipc.rs) avec un faux pont IPC (window.ipc / window.nyxSetup.recv) :
//  1. installation : accueil (scène composée en 2 s, boucle d'images),
//     options (navigateurs détectés, interrupteurs, PAS de boucle sans
//     scène), installation au rythme de la progression envoyée (jamais en
//     avance, ✕ inactif), « Nyx est prêt », « Ouvrir Nyx » ;
//  2. désinstallation : « Garder mes données » coché par défaut, décoché →
//     confirmation, effacement, « Nyx est désinstallé » ;
//  3. erreurs (avec et sans « Réessayer ») ;
//  4. animations réduites (image fixe, aucune boucle) et fenêtre réduite
//     (boucle coupée) ;
// et exige 0 erreur de console, 0 requête hors de la page.
//
// Usage (depuis la racine du dépôt) :
//   NODE_PATH=$(npm root -g) node tests/chrome/setup.mjs [dossier des captures]
// Variables : CHROME_PATH (défaut /usr/bin/google-chrome).
import { createRequire } from 'node:module';
import { mkdirSync, readFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const require = createRequire(import.meta.url);
const { chromium } = require('playwright');

const here = dirname(fileURLToPath(import.meta.url));
const root = join(here, '..', '..');
const src = join(root, 'crates', 'nyx-setup', 'src');
const out = resolve(process.argv[2] || join(root, 'target', 'chrome-shots', 'setup'));
mkdirSync(out, { recursive: true });

const PAGE = readFileSync(join(src, 'ui', 'setup.html'), 'utf8');
const ipcRs = readFileSync(join(src, 'ipc.rs'), 'utf8');
const CSP = ipcRs.match(/pub const CSP: &str = "((?:[^"\\]|\\.)*)";/s)[1].replace(/\\\n\s*/g, '');
const ORIGIN = 'https://nyxsetup.localhost/';

let failures = 0;
const check = (ok, what) => {
  console.log(`${ok ? 'ok  ' : 'ÉCHEC'} ${what}`);
  if (!ok) failures++;
};

const browser = await chromium.launch({ executablePath: process.env.CHROME_PATH || '/usr/bin/google-chrome' });

const INIT = {
  type: 'init', mode: 'install', version: '0.18.0', sizeMo: 14, upgrade: false,
  browsers: [{ id: 'chrome', name: 'Chrome' }, { id: 'edge', name: 'Edge' }, { id: 'firefox', name: 'Firefox' }],
};

/** Fenêtre de 860 × 540, faux pont, compteur d'images, garde-réseau. */
async function open(reducedMotion = 'no-preference') {
  const context = await browser.newContext({ viewport: { width: 860, height: 540 }, reducedMotion });
  const page = await context.newPage();
  const errors = [];
  const foreign = [];
  page.on('console', (m) => { if (m.type() === 'error') errors.push(m.text()); });
  page.on('pageerror', (e) => errors.push(`exception : ${e.message}`));
  page.on('request', (r) => { if (!r.url().startsWith(ORIGIN)) foreign.push(r.url()); });
  await page.route(`${ORIGIN}**`, (route) => {
    const path = new URL(route.request().url()).pathname;
    if (path !== '/') return route.fulfill({ status: 404, body: '' });
    return route.fulfill({ status: 200, headers: { 'content-type': 'text/html; charset=utf-8', 'content-security-policy': CSP }, body: PAGE });
  });
  await page.addInitScript(() => {
    window.__sent = [];
    window.__frames = 0;
    window.ipc = { postMessage: (s) => window.__sent.push(JSON.parse(s)) };
    const raf = window.requestAnimationFrame.bind(window);
    window.requestAnimationFrame = (cb) => { window.__frames++; return raf(cb); };
  });
  await page.goto(ORIGIN);
  await page.waitForFunction(() => window.__sent.some((m) => m.cmd === 'ready'), null, { polling: 50 });
  return { context, page, errors, foreign };
}
const recv = (p, m) => p.evaluate((msg) => window.nyxSetup.recv(msg), m);
const sent = (p) => p.evaluate(() => window.__sent);
const screen = (p) => p.evaluate(() => +document.querySelector('[data-s]:not([hidden])').dataset.s);
const frames = (p) => p.evaluate(() => window.__frames);
/** La boucle d'images tourne-t-elle ? (attente par minuterie, pas par images) */
async function looping(p, ms = 350) {
  const a = await frames(p);
  await p.waitForTimeout(ms);
  return (await frames(p)) - a;
}
const shot = (p, name) => p.screenshot({ path: join(out, name) });

// ── 1. Installation ──────────────────────────────────────────────────────
let w = await open();
await recv(w.page, INIT);
check(await screen(w.page) === 0, 'accueil affiché après init');
check((await w.page.textContent('#facts')).includes('14 Mo') && (await w.page.textContent('#facts')).includes('0.18.0'), 'accueil : version et taille réelles');
check(await w.page.textContent('#goInstall') === 'Installer', 'bouton « Installer »');
check(await w.page.evaluate(() => !!document.getElementById('sky').getContext('webgl')), 'WebGL prêt');
await w.page.waitForTimeout(2200);
check(await looping(w.page) > 3, 'accueil : la scène tourne (boucle d’images)');
await shot(w.page, '01-accueil.png');

await w.page.click('text=Choisir les options');
check(await screen(w.page) === 1, 'options affichées');
await w.page.waitForTimeout(100);
check(await looping(w.page) === 0, 'options : aucune scène, aucune boucle');
check(await w.page.locator('#imp .chip').count() === 3, 'options : les 3 navigateurs détectés');
check(await w.page.locator('#imp .chip[aria-pressed=true]').count() === 0, 'options : aucun import présélectionné');
await w.page.click('#imp .chip[data-id=chrome]');
await w.page.click('#imp .chip[data-id=firefox]');
await w.page.click('.opt[data-opt=autoUpdate]');
await w.page.click('.opt[data-opt=autostart]');
await shot(w.page, '02-options.png');

await w.page.click('[data-s="1"] [data-act=install]');
const inst = (await sent(w.page)).find((m) => m.cmd === 'install');
check(JSON.stringify(inst && inst.options) === JSON.stringify({ desktop: true, startMenu: true, autostart: true, autoUpdate: false, import: ['chrome', 'firefox'] }),
  `install envoyé avec les options choisies : ${JSON.stringify(inst && inst.options)}`);
check(await screen(w.page) === 2 && await w.page.textContent('#progTitle') === 'Installation', 'écran d’installation');
check(await w.page.getAttribute('#x', 'aria-disabled') === 'true', '✕ marqué inactif pendant l’installation');
await w.page.click('#x', { force: true });
check(!(await sent(w.page)).some((m) => m.cmd === 'close'), '✕ inactif pendant l’installation');
await recv(w.page, { type: 'progress', value: 0.04, step: 'Vérification de Nyx…' });
await recv(w.page, { type: 'progress', value: 0.45, step: 'Mise en place de Nyx…' });
await w.page.waitForTimeout(400);
const width = await w.page.evaluate(() => parseFloat(document.getElementById('progBar').style.width));
check(width > 0 && width <= 45, `progression lissée, jamais en avance (${width} % ≤ 45 %)`);
await w.page.waitForTimeout(600);
check(await w.page.textContent('#stepTxt') === 'Mise en place de Nyx…', 'étape réelle affichée');
await shot(w.page, '03-installation.png');
await recv(w.page, { type: 'progress', value: 0.88, step: 'Inscription dans Windows…' });
await recv(w.page, { type: 'done' });
await w.page.waitForFunction(() => +document.querySelector('[data-s]:not([hidden])').dataset.s === 3, null, { timeout: 5000, polling: 100 });
check(true, 'prêt après la fin réelle');
const doneTxt = await w.page.textContent('#doneTxt');
check(doneTxt.includes('Chrome et Firefox'), `prêt : import annoncé (${doneTxt})`);
check((await w.page.textContent('#doneSmall')).includes('coupées'), 'prêt : mises à jour coupées rappelées');
await w.page.waitForTimeout(300);
await shot(w.page, '04-pret.png');
await w.page.click('[data-act=launch]');
check((await sent(w.page)).some((m) => m.cmd === 'launch'), '« Ouvrir Nyx » envoyé');

// Fenêtre réduite : la boucle s'arrête, puis reprend.
await recv(w.page, { type: 'visible', on: false });
await w.page.waitForTimeout(100);
check(await looping(w.page) === 0, 'fenêtre réduite : boucle coupée');
await recv(w.page, { type: 'visible', on: true });
check(await looping(w.page) > 3, 'fenêtre de retour : la scène reprend');
await w.page.click('#x');
check((await sent(w.page)).some((m) => m.cmd === 'close'), '✕ envoie close une fois fini');

// Erreur pendant l'installation, puis « Réessayer ».
await w.page.evaluate(() => { window.__sent.length = 0; });
await recv(w.page, { ...INIT, upgrade: true });
check(await w.page.textContent('#goInstall') === 'Mettre à jour', 'mise à niveau : « Mettre à jour »');
await w.page.click('#goInstall');
await recv(w.page, { type: 'progress', value: 0.35, step: 'Fermeture de Nyx s’il est ouvert…' });
await recv(w.page, { type: 'error', message: 'Nyx est encore ouvert et ne s’est pas fermé tout seul.' });
check(await screen(w.page) === 8 && await w.page.isVisible('#retry'), 'erreur : message et « Réessayer »');
await shot(w.page, '08-erreur.png');
await w.page.click('#retry');
check(await screen(w.page) === 0, '« Réessayer » ramène à l’accueil');
check(w.errors.length === 0, `installation : 0 erreur${w.errors.length ? ' : ' + w.errors.join(' | ') : ''}`);
check(w.foreign.length === 0, `installation : aucune requête hors de la page${w.foreign.length ? ' : ' + w.foreign.join(' ') : ''}`);
await w.context.close();

// Installateur construit sans Nyx.exe : erreur sans « Réessayer ».
w = await open();
await recv(w.page, { ...INIT, error: 'Cet installateur a été construit sans Nyx.exe.' });
check(await screen(w.page) === 8 && !(await w.page.isVisible('#retry')), 'sans charge utile : erreur, pas de « Réessayer »');
await w.context.close();

// ── 2. Désinstallation ───────────────────────────────────────────────────
w = await open();
await recv(w.page, { type: 'init', mode: 'uninstall', version: '0.18.0', sizeMo: 14, upgrade: true, browsers: [] });
check(await screen(w.page) === 5, 'désinstallation : écran 5');
check(await w.page.textContent('#barTitle') === 'Nyx · désinstallation', 'barre : « Nyx · désinstallation »');
check(await w.page.getAttribute('#keep', 'aria-checked') === 'true', '« Garder mes données » coché par défaut');
await w.page.waitForTimeout(600);
await shot(w.page, '05-desinstaller.png');
await w.page.click('#keep');
await w.page.click('[data-s="5"] [data-act=uninstall]');
check(await screen(w.page) === 6, 'données décochées : confirmation');
check(!(await sent(w.page)).some((m) => m.cmd === 'uninstall'), 'rien envoyé avant confirmation');
await shot(w.page, '06-confirmer.png');
await w.page.click('text=Retour');
check(await screen(w.page) === 5, '« Retour » ramène à l’écran 5');
await w.page.click('[data-s="5"] [data-act=uninstall]');
await w.page.click('[data-act=wipe]');
const un = (await sent(w.page)).find((m) => m.cmd === 'uninstall');
check(un && un.keepData === false, 'uninstall envoyé avec keepData=false');
check(await w.page.textContent('#progTitle') === 'Désinstallation', 'écran de désinstallation');
for (const v of [0.05, 0.3, 0.55, 0.75]) await recv(w.page, { type: 'progress', value: v, step: 'Retrait de Nyx…' });
await w.page.waitForTimeout(900);
await shot(w.page, '06b-desinstallation.png');
await recv(w.page, { type: 'done' });
await w.page.waitForFunction(() => +document.querySelector('[data-s]:not([hidden])').dataset.s === 7, null, { timeout: 5000, polling: 100 });
check((await w.page.textContent('#byeTxt')).includes('effacées'), 'désinstallé : données effacées annoncées');
await w.page.waitForTimeout(300);
await shot(w.page, '07-desinstalle.png');
await w.page.click('[data-s="7"] [data-act=close]');
check((await sent(w.page)).some((m) => m.cmd === 'close'), '« Fermer » envoie close');
check(w.errors.length === 0, `désinstallation : 0 erreur${w.errors.length ? ' : ' + w.errors.join(' | ') : ''}`);
await w.context.close();

// Garder les données : aucune confirmation.
w = await open();
await recv(w.page, { type: 'init', mode: 'uninstall', version: '0.18.0', sizeMo: 0, upgrade: true, browsers: [] });
await w.page.click('[data-s="5"] [data-act=uninstall]');
const keep = (await sent(w.page)).find((m) => m.cmd === 'uninstall');
check(keep && keep.keepData === true && await screen(w.page) === 2, 'données gardées : désinstallation directe');
await w.context.close();

// ── 3. Animations réduites ───────────────────────────────────────────────
w = await open('reduce');
await recv(w.page, { ...INIT, browsers: [] });
await w.page.waitForTimeout(200);
check(await looping(w.page) === 0, 'réduit : image fixe, aucune boucle');
await shot(w.page, '09-accueil-reduit.png');
await w.page.click('text=Choisir les options');
check((await w.page.textContent('#impHint')).includes('Aucun autre navigateur'), 'aucun navigateur : explication');
await w.page.click('[data-s="1"] [data-act=install]');
await recv(w.page, { type: 'progress', value: 0.5, step: 'Mise en place de Nyx…' });
await w.page.waitForTimeout(150);
check(await w.page.evaluate(() => parseFloat(document.getElementById('progBar').style.width)) === 50, 'réduit : progression sans lissage');
await recv(w.page, { type: 'done' });
await w.page.waitForFunction(() => +document.querySelector('[data-s]:not([hidden])').dataset.s === 3, null, { timeout: 2000, polling: 50 });
check(await looping(w.page) === 0, 'réduit : prêt sans boucle');
check(w.errors.length === 0, `réduit : 0 erreur${w.errors.length ? ' : ' + w.errors.join(' | ') : ''}`);
await w.context.close();

await browser.close();
console.log(`     captures : ${out}`);
console.log(failures ? `\n${failures} échec(s).` : '\nTout est vert.');
process.exit(failures ? 1 : 0);
