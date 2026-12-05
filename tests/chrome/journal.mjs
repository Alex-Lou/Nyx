// Banc du journal de diagnostic Windows (crates/nyx-win/src/diagnostic.rs) :
// page du journal (filtres, recherche, « Copier »), aperçu de l'export et
// section des Paramètres, servis à l'origine des pages internes
// (https://nyx.localhost/) avec protocol::PAGE_CSP. Les pages viennent du
// test Rust `diagnostic::tests::dump_pages_for_playwright`, lancé ici.
//
// Usage (depuis la racine du dépôt) :
//   NODE_PATH=$(npm root -g) node tests/chrome/journal.mjs [dossier des captures]
// Variables : CHROME_PATH (défaut /usr/bin/google-chrome).
import { createRequire } from 'node:module';
import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const require = createRequire(import.meta.url);
const { chromium } = require('playwright');

const here = dirname(fileURLToPath(import.meta.url));
const root = join(here, '..', '..');
const out = resolve(process.argv[2] || join(root, 'target', 'chrome-shots'));
mkdirSync(out, { recursive: true });

// Pages rendues par Rust.
const pages = mkdtempSync(join(tmpdir(), 'nyx-journal-'));
execFileSync('cargo', ['test', '-q', '-p', 'nyx-win', 'dump_pages_for_playwright'], {
  cwd: root, env: { ...process.env, NYX_JOURNAL_PAGES: pages }, stdio: 'ignore',
});
const read = (f) => readFileSync(join(pages, f), 'utf8');
// CSP des pages internes : protocol::PAGE_CSP, relue dans la source Rust.
const protocolRs = readFileSync(join(root, 'crates', 'nyx-win', 'src', 'protocol.rs'), 'utf8');
const cspMatch = protocolRs.match(/pub const PAGE_CSP: &str = "((?:[^"\\]|\\.)*)";/s);
if (!cspMatch) throw new Error('PAGE_CSP introuvable');
const CSP = cspMatch[1].replace(/\\\n\s*/g, '');

const ROUTES = {
  'https://nyx.localhost/diagnostic': read('diagnostic.html'),
  'https://nyx.localhost/diagnostic/export': read('export.html'),
  'https://nyx.localhost/settings': read('settings.html'),
};

let failures = 0;
const check = (ok, what) => {
  console.log(`${ok ? 'ok  ' : 'ÉCHEC'} ${what}`);
  if (!ok) failures++;
};

const browser = await chromium.launch({ executablePath: process.env.CHROME_PATH || '/usr/bin/google-chrome' });
const context = await browser.newContext({ viewport: { width: 1100, height: 700 }, colorScheme: 'dark' });
await context.grantPermissions(['clipboard-read', 'clipboard-write'], { origin: 'https://nyx.localhost' });
const page = await context.newPage();
const errors = [];
page.on('console', (m) => { if (m.type() === 'error') errors.push(m.text()); });
page.on('pageerror', (e) => errors.push(String(e)));
const navigations = [];
await page.route('https://nyx.localhost/**', (route) => {
  const url = route.request().url();
  const body = ROUTES[url];
  if (body === undefined) {
    navigations.push(url);
    return route.fulfill({ status: 204, body: '' });
  }
  return route.fulfill({ status: 200, contentType: 'text/html; charset=utf-8', headers: { 'Content-Security-Policy': CSP }, body });
});
const shot = (name) => page.screenshot({ path: join(out, name) }).then(() => console.log(`     capture : ${join(out, name)}`));
const visible = () => page.locator('#log li:not([hidden])').count();

// ── 1. Page du journal ──────────────────────────────────────────────────
await page.goto('https://nyx.localhost/diagnostic');
check(await page.locator('#log li').count() === 8, '8 lignes affichées');
check((await page.locator('#count').textContent()) === '8 / 8 lignes', 'compteur initial');
check((await page.locator('h1').textContent()).includes('mode détaillé'), 'mode détaillé indiqué');
check(await page.locator('.note').textContent().then((t) => t.includes('masqu')), 'note sur le masquage');
await page.selectOption('#lv', 'erreur');
check(await visible() === 1, 'filtre niveau : erreur → 1 ligne');
await page.selectOption('#lv', '');
await page.selectOption('#ar', 'WebView');
check(await visible() === 2, 'filtre domaine : WebView → 2 lignes');
await page.fill('#q', 'CERTIFICAT');
await page.selectOption('#ar', '');
check(await visible() === 1, 'recherche (casse ignorée) : 1 ligne');
check((await page.locator('#count').textContent()) === '1 / 8 lignes', 'compteur filtré');
await page.locator('#copy').click();
const copied = await page.evaluate(() => navigator.clipboard.readText());
check(copied.includes('certificat refusé') && !copied.includes('\n'), '« Copier » : les lignes affichées seulement');
check((await page.locator('#copy').textContent()) === 'Copié', 'bouton « Copié »');
await page.fill('#q', '');
await shot('journal-1-page.png');
check(await page.locator('a', { hasText: 'Exporter…' }).getAttribute('href') === 'https://nyx.localhost/diagnostic/export', 'lien Exporter…');
check(await page.locator('a', { hasText: 'Effacer' }).getAttribute('href') === 'https://nyx.localhost/journal/effacer', 'lien Effacer (action interne)');

// ── 2. Aperçu de l'export ───────────────────────────────────────────────
await page.goto('https://nyx.localhost/diagnostic/export');
const shown = await page.locator('#text').textContent();
check(shown === read('export.txt'), 'aperçu = contenu exact du fichier');
check(shown.startsWith('Journal de diagnostic Nyx — Windows v0.15.0'), 'en-tête du fichier');
check(await page.locator('.note').textContent().then((t) => t.includes('adresses et les secrets sont masqués')), 'note : adresses et secrets masqués');
await page.locator('#copy').click();
check(await page.evaluate(() => navigator.clipboard.readText()) === shown, '« Copier » : le texte exact');
check(await page.locator('a', { hasText: 'Enregistrer…' }).getAttribute('href') === 'https://nyx.localhost/journal/enregistrer', 'Enregistrer… (action interne)');
await shot('journal-2-export.png');

// ── 3. Section des Paramètres ───────────────────────────────────────────
await page.addInitScript(() => {
  window.__sent = [];
  window.chrome = window.chrome || {};
  window.chrome.webview = { postMessage: (m) => window.__sent.push(JSON.parse(m)) };
});
await page.goto('https://nyx.localhost/settings');
// Catégorie « Aide et diagnostic » (accordéon) : ouverte d'un clic.
await page.click('#cat-aide .cat-head');
const section = page.locator('#diagnostic');
await section.waitFor({ state: 'visible' });
check(await section.count() === 1, 'section « Journal de diagnostic »');
check((await section.textContent()).includes("Actif jusqu'au 05/12 à 14:03."), 'fin du mode détaillé affichée');
check(await section.locator('input[type=checkbox]').isChecked(), 'interrupteur « Mode détaillé » coché');
await section.locator('.toggle').click();
let sent = await page.evaluate(() => window.__sent);
check(sent.some((m) => m.nyx === 'action' && m.url === 'nyx://journal/detaille?on=0'), 'interrupteur : nyx://journal/detaille?on=0');
await section.locator('button', { hasText: 'Effacer' }).click();
sent = await page.evaluate(() => window.__sent);
check(sent.some((m) => m.nyx === 'action' && m.url === 'nyx://journal/effacer'), 'Effacer : nyx://journal/effacer');
check(await section.locator('a', { hasText: 'Afficher le journal' }).getAttribute('href') === 'https://nyx.localhost/diagnostic', 'lien « Afficher le journal »');
await section.scrollIntoViewIfNeeded();
await section.screenshot({ path: join(out, 'journal-3-parametres.png') });
console.log(`     capture : ${join(out, 'journal-3-parametres.png')}`);

check(errors.length === 0, `0 erreur de console${errors.length ? ' : ' + errors.join(' | ') : ''}`);
await browser.close();
console.log(failures ? `\n${failures} échec(s).` : '\nTout est vert.');
process.exit(failures ? 1 : 0);
