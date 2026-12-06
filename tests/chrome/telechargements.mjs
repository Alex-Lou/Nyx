// Banc de la page des téléchargements de Nyx (crates/nyx-win/src/
// telechargements.rs), qui remplace la fenêtre et le panneau de
// téléchargement d'Edge. Pages rendues par Rust (test
// `page_renders_and_escapes`, dossier NYX_TELECHARGEMENTS_OUT), servies à
// leur adresse réelle avec la CSP des pages internes (protocol::PAGE_CSP) :
//  1. liste : terminé (« Afficher dans le dossier »), en cours (barre,
//     pourcentage, « Annuler »), bloqué par Windows (aucune action,
//     « Détails pour les techs » REPLIÉ puis déplié), bloqué par Nyx ;
//     nom hostile montré en texte ; gros bouton « Ouvrir le dossier
//     Téléchargements » ; jamais « Ouvrir le fichier » ;
//  2. liste vide : phrase simple ;
//  3. téléphone (390 px) : pas de défilement horizontal.
// Capture chaque état et exige 0 erreur de console.
//
// Usage (depuis la racine du dépôt) :
//   NODE_PATH=$(npm root -g) node tests/chrome/telechargements.mjs [dossier des captures]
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
const out = resolve(process.argv[2] || join(root, 'target', 'chrome-shots', 'telechargements'));
mkdirSync(out, { recursive: true });

let failures = 0;
const check = (ok, what) => {
  console.log(`${ok ? 'ok  ' : 'ÉCHEC'} ${what}`);
  if (!ok) failures++;
};

const dir = mkdtempSync(join(tmpdir(), 'nyx-telechargements-'));
const built = spawnSync('cargo', ['test', '-q', '-p', 'nyx-win', 'page_renders_and_escapes'], {
  cwd: root, env: { ...process.env, NYX_TELECHARGEMENTS_OUT: dir }, stdio: ['ignore', 'ignore', 'inherit'],
});
check(built.status === 0, 'pages rendues par Rust');
const PAGES = {
  liste: readFileSync(join(dir, 'liste.html'), 'utf8'),
  vide: readFileSync(join(dir, 'vide.html'), 'utf8'),
};
rmSync(dir, { recursive: true, force: true });

const protocolRs = readFileSync(join(root, 'crates', 'nyx-win', 'src', 'protocol.rs'), 'utf8');
const CSP = protocolRs.match(/pub const PAGE_CSP: &str = "((?:[^"\\]|\\.)*)";/s)[1].replace(/\\\n\s*/g, '');
const PAGE = 'https://nyx.localhost/telechargements';

const browser = await chromium.launch({ executablePath: process.env.CHROME_PATH || '/usr/bin/google-chrome' });
const context = await browser.newContext({ viewport: { width: 1280, height: 800 }, deviceScaleFactor: 1 });
const page = await context.newPage();
const errors = [];
page.on('console', (m) => { if (m.type() === 'error' || m.type() === 'warning') errors.push(`${m.type()}: ${m.text()}`); });
page.on('pageerror', (e) => errors.push(`exception : ${e.message}`));
let current = 'liste';
const actions = [];
await page.route('**/*', (route) => {
  const u = route.request().url();
  if (u.startsWith(PAGE + '/')) {
    // Action interne : Nyx l'exécute et annule la navigation.
    actions.push(u.slice(PAGE.length));
    return route.abort();
  }
  if (u !== PAGE) return route.abort();
  return route.fulfill({ status: 200, headers: { 'content-type': 'text/html; charset=utf-8', 'content-security-policy': CSP }, body: PAGES[current] });
});
const open = async (name) => {
  current = name;
  await page.goto(PAGE);
  await page.waitForTimeout(350);
};
const shot = async (name) => {
  const path = join(out, name);
  await page.screenshot({ path, fullPage: true });
  console.log(`     capture : ${path}`);
};

// ── 1. Liste ─────────────────────────────────────────────────────────────
await open('liste');
check(await page.locator('h1').textContent() === 'Téléchargements', 'titre');
const rows = page.locator('li.dl');
check(await rows.count() === 4, 'quatre téléchargements');
const names = await page.locator('li.dl .name').allInnerTexts();
check(names[0] === 'facture.pdf.exe' && names.includes('film<img src=x onerror=alert(1)>.mp4'), `noms, le plus récent d'abord ; nom hostile en texte (${names})`);
check(await page.locator('img').count() === 0, 'aucun élément injecté');
const status = await page.locator('li.dl .st').allInnerTexts();
check(status.includes('Bloqué par Nyx : fichier déguisé ou site dangereux') && status.includes('Bloqué par Windows : fichier jugé dangereux') && status.includes('Terminé'), `états (${status})`);
check(status.some((s) => s.startsWith('En cours · 25 % · 3,0 Mo sur 12,0 Mo')), 'en cours : pourcentage et tailles');
check(await page.locator('.bar[aria-valuenow="25"]').count() === 1, 'en cours : barre à 25 %');
const links = await page.locator('a').evaluateAll((as) => as.map((a) => [a.textContent, a.getAttribute('href')]));
check(JSON.stringify(links) === JSON.stringify([
  ['Ouvrir le dossier Téléchargements', `${PAGE}/dossier?id=0`],
  ['Annuler', `${PAGE}/annuler?id=2`],
  ['Afficher dans le dossier', `${PAGE}/dossier?id=1`],
]), `actions : dossier, annuler, afficher ; rien pour un fichier bloqué (${JSON.stringify(links)})`);
check(!/ouvrir le fichier|exécuter|lancer/i.test(await page.locator('main').innerText()), 'jamais « Ouvrir le fichier »');
check(await page.locator('details').count() === 1 && await page.evaluate(() => !document.querySelector('details').open), 'bloqué par Windows : détails REPLIÉS');
await shot('01-liste.png');
await page.locator('details summary').click();
check((await page.locator('details pre').textContent()).includes('COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_FILE_SECURITY_CHECK_FAILED (9)'), 'détails : raison WebView2');
await shot('02-liste-details.png');
await page.locator('a', { hasText: 'Afficher dans le dossier' }).click();
await page.waitForTimeout(150);
check(actions.includes('/dossier?id=1'), 'afficher dans le dossier → action interne');

// ── 2. Vide ──────────────────────────────────────────────────────────────
await open('vide');
check((await page.locator('main').innerText()).includes("Aucun téléchargement depuis l'ouverture de Nyx."), 'vide : phrase simple');
await shot('03-vide.png');

// ── 3. Téléphone ─────────────────────────────────────────────────────────
await page.setViewportSize({ width: 390, height: 844 });
await open('liste');
check(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth), 'téléphone : pas de défilement horizontal');
await shot('04-liste-telephone.png');

check(errors.length === 0, `0 erreur de console${errors.length ? ' : ' + errors.join(' | ') : ''}`);
await browser.close();
console.log(failures ? `\n${failures} échec(s)` : '\nTout est bon.');
process.exit(failures ? 1 : 0);
