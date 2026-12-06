// Banc de la page « hors ligne » de Nyx (crates/nyx-win/src/hors_ligne.rs),
// qui remplace la page d'erreur réseau d'Edge/WebView2. Les pages sont
// rendues par Rust (test `pages_for_harness`, dossier NYX_HORS_LIGNE_OUT),
// servies à leur adresse réelle (https://nyx.localhost/hors-ligne?…) avec la
// CSP des pages internes (protocol::PAGE_CSP) :
//  1. délai dépassé : titre, domaine seul (ni chemin ni requête), phrase
//     « fournisseur internet », pistes DNS chiffré / WARP, seul lien
//     externe vers 1.1.1.1, logo lune + vague exact, « Détails pour les
//     techs » REPLIÉ puis déplié (code WebView2 + domaine), « Réessayer »
//     a le focus et recharge la page (Nyx en fait un nouvel essai) ;
//  2. nom introuvable, pas d'internet, réponse illisible : titres ;
//  3. domaine hostile : affiché en texte, aucun élément injecté ;
//  3 bis. certificat refusé : « La connexion à ce site n'est pas sûre », raison
//     simple, deux boutons seulement (« Revenir en lieu sûr », « Réessayer »),
//     AUCUN pour passer outre, détails repliés ; identifiant refusé ; page
//     arrêtée (processus de rendu) ;
//  4. téléphone (390 px) : pas de défilement horizontal.
// Capture chaque état et exige 0 erreur de console.
//
// Usage (depuis la racine du dépôt) :
//   NODE_PATH=$(npm root -g) node tests/chrome/hors-ligne.mjs [dossier des captures]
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
const out = resolve(process.argv[2] || join(root, 'target', 'chrome-shots', 'hors-ligne'));
mkdirSync(out, { recursive: true });

let failures = 0;
const check = (ok, what) => {
  console.log(`${ok ? 'ok  ' : 'ÉCHEC'} ${what}`);
  if (!ok) failures++;
};

// Pages rendues par Rust.
const pagesDir = mkdtempSync(join(tmpdir(), 'nyx-hors-ligne-'));
const built = spawnSync('cargo', ['test', '-q', '-p', 'nyx-win', 'pages_for_harness'], {
  cwd: root, env: { ...process.env, NYX_HORS_LIGNE_OUT: pagesDir }, stdio: ['ignore', 'ignore', 'inherit'],
});
check(built.status === 0, 'pages « hors ligne » rendues par Rust');
const PAGES = {};
for (const name of ['delai', 'introuvable', 'sans-internet', 'illisible', 'hostile', 'certificat', 'certificat-autre', 'identifiant', 'arretee']) {
  PAGES[name] = { html: readFileSync(join(pagesDir, `${name}.html`), 'utf8'), query: readFileSync(join(pagesDir, `${name}.query`), 'utf8') };
}
rmSync(pagesDir, { recursive: true, force: true });

const protocolRs = readFileSync(join(root, 'crates', 'nyx-win', 'src', 'protocol.rs'), 'utf8');
const CSP = protocolRs.match(/pub const PAGE_CSP: &str = "((?:[^"\\]|\\.)*)";/s)[1].replace(/\\\n\s*/g, '');
const PAGE = 'https://nyx.localhost/hors-ligne';

const browser = await chromium.launch({ executablePath: process.env.CHROME_PATH || '/usr/bin/google-chrome' });
const context = await browser.newContext({ viewport: { width: 1280, height: 800 }, deviceScaleFactor: 1 });
const page = await context.newPage();
const errors = [];
page.on('console', (m) => { if (m.type() === 'error' || m.type() === 'warning') errors.push(`${m.type()}: ${m.text()}`); });
page.on('pageerror', (e) => errors.push(`exception : ${e.message}`));
let served = 0;
let home = 0;
const external = [];
await context.route('**/*', (route) => {
  const u = route.request().url();
  if (u === 'https://nyx.localhost/newtab') {
    home++;
    return route.fulfill({ status: 200, headers: { 'content-type': 'text/html; charset=utf-8' }, body: '<!doctype html><title>Nouvel onglet</title>' });
  }
  if (!u.startsWith(PAGE + '?')) {
    external.push(u);
    return route.abort();
  }
  const query = u.slice(PAGE.length + 1);
  const found = Object.values(PAGES).find((p) => p.query === query);
  if (!found) return route.fulfill({ status: 404, body: '' });
  served++;
  return route.fulfill({ status: 200, headers: { 'content-type': 'text/html; charset=utf-8', 'content-security-policy': CSP }, body: found.html });
});

const open = async (name) => {
  await page.goto(`${PAGE}?${PAGES[name].query}`);
  await page.waitForTimeout(350); // apparition finie
};
const shot = async (name) => {
  const path = join(out, name);
  await page.screenshot({ path });
  console.log(`     capture : ${path}`);
};
const text = (sel) => page.locator(sel).textContent();

// ── 1. Délai dépassé (cas de juststreami.lat) ────────────────────────────
await open('delai');
check(await text('h1') === 'Ce site ne répond pas depuis ta connexion', 'délai : titre');
check(await page.title() === 'juststreami.lat', 'délai : titre de l\'onglet = domaine');
check(await text('#lead .host') === 'juststreami.lat', 'délai : domaine affiché');
const body = await page.locator('main').innerText();
check(!body.includes('films') && !body.includes('ref=x'), 'délai : ni chemin ni requête');
check(body.includes("Souvent, c'est ton fournisseur internet qui bloque ce site (c'est courant pour le streaming). Nyx ne peut pas passer outre une connexion coupée par ton fournisseur."), 'délai : phrase « fournisseur internet »');
check(body.includes('Chiffré uniquement') && body.includes('1.1.1.1') && body.includes('Cloudflare WARP'), 'délai : pistes DNS chiffré et WARP');
const links = await page.locator('a').evaluateAll((as) => as.map((a) => a.href));
check(links.length === 1 && links[0] === 'https://1.1.1.1/', `délai : seul lien externe = site officiel 1.1.1.1 (${links})`);
check(await page.locator('main svg.logo path').count() === 2, 'délai : logo lune + vague');
check(await page.locator('main svg.logo path.m').getAttribute('d') === 'M52.62,26.04 A24,24 0 1,0 75.12,61.4 A21,21 0 0,1 52.62,26.04 Z', 'délai : lune exacte');
check(await page.evaluate(() => document.activeElement && document.activeElement.id === 'retry'), 'délai : « Réessayer » a le focus');
check(await page.evaluate(() => !document.getElementById('tech').open) && await page.locator('#report').isHidden(), 'délai : détails REPLIÉS par défaut');
await shot('01-delai.png');
await page.locator('#tech summary').click();
check(await page.locator('#report').isVisible(), 'délai : détails dépliés');
check(await text('#report') === 'code WebView2 : COREWEBVIEW2_WEB_ERROR_STATUS_TIMEOUT (7)\ndomaine : juststreami.lat', 'délai : code WebView2 + domaine');
await shot('02-delai-details.png');
const before = served;
await Promise.all([page.waitForEvent('load'), page.locator('#retry').click()]);
check(served === before + 1, 'délai : « Réessayer » recharge la page (Nyx réessaie l\'adresse)');

// ── 2. Autres cas ────────────────────────────────────────────────────────
await open('introuvable');
check(await text('h1') === 'Ce site est introuvable', 'introuvable : titre');
check((await page.locator('main').innerText()).includes('fournisseur internet'), 'introuvable : phrase « fournisseur internet »');
await shot('03-introuvable.png');
await open('sans-internet');
check(await text('h1') === 'Pas de connexion internet', 'sans internet : titre');
check(!(await page.locator('main').innerText()).includes('fournisseur') && await page.locator('a').count() === 0, 'sans internet : ni fournisseur ni lien');
await shot('04-sans-internet.png');
await open('illisible');
check(await text('h1') === "Ce site n'a pas pu s'afficher", 'réponse illisible : titre');
check(await text('#lead .host') === 'site.example', 'réponse illisible : domaine');

// ── 3. Domaine hostile : texte seulement ─────────────────────────────────
await open('hostile');
check(await page.locator('img').count() === 0, 'hostile : aucun élément injecté');
check((await text('#lead .host')).includes('<img'), 'hostile : balise montrée en texte');
await shot('05-hostile.png');

// ── 3 bis. Certificat refusé : page Nyx, AUCUN bouton pour passer outre ─
await open('certificat');
check(await text('h1') === "La connexion à ce site n'est pas sûre", 'certificat : titre');
check(await text('#lead .host') === 'banque.example', 'certificat : domaine seul');
const certBody = await page.locator('main').innerText();
check(!certBody.includes('compte') && !certBody.includes('id=4'), 'certificat : ni chemin ni requête');
check(certBody.includes('a expiré'), 'certificat : raison simple (expiré)');
const certButtons = await page.locator('button').allInnerTexts();
check(JSON.stringify(certButtons) === JSON.stringify(['Revenir en lieu sûr', 'Réessayer']), `certificat : deux boutons, aucun pour passer outre (${certButtons})`);
check(!/continuer|ignorer|quand même|passer outre/i.test(certBody), 'certificat : aucun « Continuer quand même »');
check(await page.locator('a').count() === 0, 'certificat : aucun lien');
check(await page.evaluate(() => document.activeElement && document.activeElement.id === 'back'), 'certificat : « Revenir en lieu sûr » a le focus');
check(await page.evaluate(() => !document.getElementById('tech').open), 'certificat : détails REPLIÉS');
await shot('07-certificat.png');
await page.locator('#tech summary').click();
check(await text('#report') === 'code WebView2 : COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_EXPIRED (2)\ndomaine : banque.example', 'certificat : code WebView2 + domaine');
await shot('08-certificat-details.png');
// Onglet ouvert directement sur le site : « Revenir en lieu sûr » mène à la
// page Nouvel onglet de Nyx (rien avant l'échec dans l'historique).
const fresh = await context.newPage();
fresh.on('pageerror', (e) => errors.push(`exception : ${e.message}`));
await fresh.goto(`${PAGE}?${PAGES.certificat.query}`);
const homeBefore = home;
await Promise.all([fresh.waitForURL('https://nyx.localhost/newtab'), fresh.locator('#back').click()]);
check(home === homeBefore + 1, 'certificat, onglet neuf : « Revenir en lieu sûr » → Nouvel onglet');
await fresh.close();
// Avec un historique : retour à la page d'avant (Nyx saute l'entrée en échec).
const previous = page.url();
await page.goBack();
const before2 = page.url();
await page.goForward();
await Promise.all([page.waitForURL(before2), page.locator('#back').click()]);
check(page.url() === before2 && before2 !== previous, 'certificat, avec historique : « Revenir en lieu sûr » = page d\'avant');
await open('certificat-autre');
check((await page.locator('main').innerText()).includes("n'est pas valide"), 'certificat invalide : raison simple');
await open('identifiant');
check(await text('h1') === 'Ce site demande un identifiant', 'identifiant refusé : titre');
check(JSON.stringify(await page.locator('button').allInnerTexts()) === '["Réessayer"]', 'identifiant refusé : Réessayer seul');
await shot('09-identifiant.png');
await open('arretee');
check(await text('h1') === "Cette page s'est arrêtée", 'page arrêtée : titre');
check((await page.locator('main').innerText()).includes('Tes autres onglets ne sont pas touchés'), 'page arrêtée : rassure');
await shot('10-page-arretee.png');

// ── 4. Téléphone ─────────────────────────────────────────────────────────
await page.setViewportSize({ width: 390, height: 844 });
await open('delai');
check(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth), 'téléphone : pas de défilement horizontal');
await shot('06-delai-telephone.png');
await open('certificat');
check(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth), 'téléphone : certificat sans défilement horizontal');
await shot('11-certificat-telephone.png');

check(external.length === 0, `aucune requête externe (${external.join(', ')})`);
check(errors.length === 0, `0 erreur de console${errors.length ? ' : ' + errors.join(' | ') : ''}`);
await browser.close();
console.log(failures ? `\n${failures} échec(s)` : '\nTout est bon.');
process.exit(failures ? 1 : 0);
