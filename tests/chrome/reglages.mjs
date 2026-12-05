// Banc des Paramètres Windows en catégories (crates/nyx-win/src/pages) :
// la vraie page rendue par Rust (test `settings_page_for_harness`), les
// vraies réponses de la recherche (`nyx_core::reglages`, test
// `results_for_harness`) et la page « Mots de passe »
// (`passwords_page_for_harness`), servies à l'origine des pages internes
// (https://nyx.localhost/) avec protocol::PAGE_CSP et un canal WebView2
// simulé. Vérifie l'accordéon (une catégorie ouverte, mémoire locale),
// la recherche (filtre, mise en évidence, identifiants sans secret, coffre
// verrouillé), le sélecteur de l'animation d'ouverture (aperçu en direct,
// Valider / Annuler), capture chaque état, enregistre une vidéo de
// l'aperçu et exige 0 erreur de console.
//
// Usage (depuis la racine du dépôt) :
//   NODE_PATH=$(npm root -g) node tests/chrome/reglages.mjs [dossier des captures]
// Variables : CHROME_PATH (défaut /usr/bin/google-chrome).
import { createRequire } from 'node:module';
import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, readdirSync, renameSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const require = createRequire(import.meta.url);
const { chromium } = require('playwright');

const here = dirname(fileURLToPath(import.meta.url));
const root = join(here, '..', '..');
const out = resolve(process.argv[2] || join(root, 'target', 'chrome-shots', 'reglages'));
mkdirSync(out, { recursive: true });

// Pages et réponses rendues par Rust.
const work = mkdtempSync(join(tmpdir(), 'nyx-reglages-'));
const files = {
  NYX_SETTINGS_OUT: join(work, 'settings.html'),
  NYX_REGLAGES_OUT: join(work, 'results.json'),
  NYX_PASSWORDS_OUT: join(work, 'passwords.html'),
};
for (const test of ['settings_page_for_harness', 'results_for_harness', 'passwords_page_for_harness']) {
  execFileSync('cargo', ['test', '-q', '-p', 'nyx-win', test], { cwd: root, env: { ...process.env, ...files }, stdio: 'ignore' });
}
const SETTINGS = readFileSync(files.NYX_SETTINGS_OUT, 'utf8');
const RESULTS = JSON.parse(readFileSync(files.NYX_REGLAGES_OUT, 'utf8'));
const PASSWORDS = readFileSync(files.NYX_PASSWORDS_OUT, 'utf8');
const protocolRs = readFileSync(join(root, 'crates', 'nyx-win', 'src', 'protocol.rs'), 'utf8');
const CSP = protocolRs.match(/pub const PAGE_CSP: &str = "((?:[^"\\]|\\.)*)";/s)[1].replace(/\\\n\s*/g, '');

let failures = 0;
const check = (ok, what) => {
  console.log(`${ok ? 'ok  ' : 'ÉCHEC'} ${what}`);
  if (!ok) failures++;
};

const browser = await chromium.launch({ executablePath: process.env.CHROME_PATH || '/usr/bin/google-chrome' });

/** Contexte servant les pages internes (+ vidéo facultative). */
async function open(viewport, video) {
  const context = await browser.newContext({ viewport, colorScheme: 'dark', ...(video ? { recordVideo: { dir: work, size: viewport } } : {}) });
  const page = await context.newPage();
  const errors = [];
  page.on('console', (m) => { if (m.type() === 'error') errors.push(m.text()); });
  page.on('pageerror', (e) => errors.push(`exception : ${e.message}`));
  await page.route('https://nyx.localhost/**', (route) => {
    const url = route.request().url();
    const body = url.startsWith('https://nyx.localhost/settings') ? SETTINGS
      : url.startsWith('https://nyx.localhost/motsdepasse') ? PASSWORDS : null;
    if (body === null) return route.fulfill({ status: 404, body: '' });
    return route.fulfill({ status: 200, contentType: 'text/html; charset=utf-8', headers: { 'Content-Security-Policy': CSP }, body });
  });
  await page.addInitScript(() => {
    window.__actions = [];
    window.chrome = window.chrome || {};
    window.chrome.webview = { postMessage: (s) => window.__actions.push(JSON.parse(s).url) };
  });
  return { context, page, errors };
}

const { context, page, errors } = await open({ width: 900, height: 1100 });
const actions = () => page.evaluate(() => window.__actions.splice(0));
const shot = async (name, opts) => {
  await page.screenshot({ path: join(out, name), ...opts });
  console.log(`     capture : ${join(out, name)}`);
};
const openCats = () => page.$$eval('.cat.open', (c) => c.map((e) => e.dataset.cat));
const shownCats = () => page.$$eval('.cat:not([hidden])', (c) => c.map((e) => e.dataset.cat));

// ── 1. Catégories : ordre, résumés, tout replié ──────────────────────────
await page.goto('https://nyx.localhost/settings');
const ORDER = ['maj', 'apparence', 'navigation', 'confidentialite', 'coffre', 'appareils', 'telechargements', 'aide', 'apropos'];
check(JSON.stringify(await page.$$eval('.cat', (c) => c.map((e) => e.dataset.cat))) === JSON.stringify(ORDER), 'neuf catégories, « Mises à jour » en tête');
check((await openCats()).length === 0, 'tout replié au premier affichage');
check(await page.locator('#cat-confidentialite .cat-sum').textContent() === 'NyxGuard : Standard · 18 342 bloquées', 'résumé « NyxGuard : Standard · 18 342 bloquées »');
check(await page.locator('#cat-confidentialite .cat-icon svg path').count() === 1, 'icône de catégorie');
check(await page.locator('#nyxguard').isHidden(), 'contenu replié masqué (non focalisable)');
await shot('reglages-1-categories.png', { fullPage: true });

// ── 2. Ouvrir, une seule à la fois, mémoire locale ───────────────────────
await page.click('#cat-confidentialite .cat-head');
await page.waitForTimeout(380);
check(JSON.stringify(await openCats()) === '["confidentialite"]', 'Confidentialité ouverte');
check(await page.locator('#cat-confidentialite .cat-head').getAttribute('aria-expanded') === 'true', 'aria-expanded = true');
check(await page.locator('#nyxguard').isVisible(), 'section NyxGuard visible');
await shot('reglages-2-confidentialite.png');
await page.click('#cat-navigation .cat-head');
await page.waitForTimeout(380);
check(JSON.stringify(await openCats()) === '["navigation"]', 'une seule catégorie ouverte à la fois');
check(await page.evaluate(() => localStorage.getItem('nyx.reglages.ouverte')) === 'navigation', 'catégorie retenue (stockage local)');
await page.reload();
check(JSON.stringify(await openCats()) === '["navigation"]', 'rechargement : « Navigation » rouverte');
await page.focus('#cat-navigation .cat-head');
await page.keyboard.press('Enter');
await page.waitForTimeout(380);
check((await openCats()).length === 0, 'clavier : Entrée replie');
check(await page.evaluate(() => localStorage.getItem('nyx.reglages.ouverte')) === null, 'plus rien de retenu');
// Lien interne vers une autre catégorie : ouverte d'abord.
await page.goto('https://nyx.localhost/settings#pays');
await page.waitForTimeout(400);
check(JSON.stringify(await openCats()) === '["confidentialite"]' && await page.locator('#pays').isVisible(), '#pays : catégorie ouverte');

// ── 3. Recherche « mot » : réglages + identifiants (coffre ouvert) ───────
await page.goto('https://nyx.localhost/settings');
await actions();
await page.fill('#q', 'mot');
await page.waitForTimeout(60);
check((await actions()).length === 0, 'rien avant 120 ms (frappe regroupée)');
await page.waitForTimeout(140);
const ask = await actions();
check(ask.length === 1 && ask[0] === 'nyx://reglages/chercher?n=1&q=mot', `recherche envoyée à Nyx (${ask})`);
await page.evaluate((r) => window.nyxReglages.results(0, r), RESULTS.open.sombre);
check(await page.locator('#results').isHidden(), 'réponse périmée ignorée');
await page.evaluate((r) => window.nyxReglages.results(1, r), RESULTS.open.mot);
await page.waitForTimeout(350);
check(JSON.stringify(await shownCats()) === JSON.stringify(RESULTS.open.mot.categories), `catégories trouvées seules (${await shownCats()})`);
check((await openCats()).includes('coffre'), '« Mots de passe et coffre » ouverte');
check(await page.locator('[data-s~="coffre.principal"].hit').count() === 1, 'réglage mis en évidence');
const pw = page.locator('.res', { has: page.locator('.pw-dot') });
check(await pw.count() === 3, 'trois identifiants proposés');
check((await page.locator('#results').textContent()).includes('ada@exemple.fr'), 'nom d’utilisateur affiché');
check(RESULTS.open.mot.passwords.every((p) => Object.keys(p).sort().join() === 'id,site,title,username'), 'réponse : id, titre, site, identifiant — jamais de secret');
await shot('reglages-3-recherche-mot.png');
await pw.first().click();
check((await actions()).includes('nyx://reglages/motsdepasse?id=7'), 'toucher un identifiant : page « Mots de passe »');
await page.locator('.res', { hasText: 'Mot de passe principal' }).click();
await page.waitForTimeout(450);
check(await page.locator('[data-s~="coffre.principal"].flash').count() === 1, 'toucher un réglage : défilement + éclair');

// ── 4. Synonymes, aucun résultat, coffre verrouillé, effacement ──────────
await page.fill('#q', 'pub');
await page.waitForTimeout(200);
await page.evaluate((r) => window.nyxReglages.results(2, r), RESULTS.open.pub);
check((await shownCats()).includes('confidentialite') && await page.locator('[data-s~="confidentialite.nyxguard"].hit').count() === 1, '« pub » → NyxGuard');
await page.fill('#q', 'zzzz');
await page.waitForTimeout(200);
await page.evaluate((r) => window.nyxReglages.results(3, r), RESULTS.open.zzzz);
check((await page.locator('#results').textContent()).includes('Aucun réglage ne correspond à « zzzz »'), 'aucun résultat : message');
await page.fill('#q', 'mot');
await page.waitForTimeout(200);
await page.evaluate((r) => window.nyxReglages.results(4, r), RESULTS.locked);
check((await page.locator('#results').textContent()).includes('Déverrouillez le coffre pour chercher dans vos mots de passe'), 'coffre verrouillé : invitation');
check(await pw.count() === 0, 'coffre verrouillé : aucun identifiant');
await shot('reglages-4-verrouille.png', { clip: { x: 0, y: 0, width: 900, height: 420 } });
await page.keyboard.press('Escape');
check(await page.locator('#results').isHidden() && (await shownCats()).length === 9, 'Échap : recherche effacée, tout revient');
check(await page.locator('.anchor.hit').count() === 0, 'plus de mise en évidence');

// ── 5. Page « Mots de passe » (#p<id>) ───────────────────────────────────
await page.goto('https://nyx.localhost/motsdepasse#p12');
check(await page.locator('#p12.hit').count() === 1, 'identifiant visé éclairé');
check(await page.locator('.pw').count() === 3 && !(await page.content()).toLowerCase().includes('type="password"'), 'liste sans aucun secret');
await page.fill('#f', 'impôts');
check(await page.locator('.pw:not([hidden])').count() === 1, 'filtre accent-insensible');
await shot('reglages-5-mots-de-passe.png');

check(errors.length === 0, `0 erreur de console${errors.length ? ' : ' + errors.join(' | ') : ''}`);
await context.close();

// ── 6. Animation d'ouverture : vignettes, aperçu en direct (vidéo) ───────
const v = await open({ width: 900, height: 760 }, true);
const vp = v.page;
await vp.goto('https://nyx.localhost/settings');
await vp.evaluate(() => localStorage.setItem('nyx.reglages.ouverte', 'apparence'));
await vp.reload();
await vp.locator('.sp-grid').scrollIntoViewIfNeeded();
check(await vp.locator('.sp-tile').count() === 4, 'quatre choix (trois scènes + Aucune)');
check(await vp.locator('.sp-tile.on').getAttribute('data-splash') === 'constellation', 'Constellation par défaut');
await vp.waitForTimeout(500);
await vp.click('.sp-tile[data-splash="eclipse"]');
check(await vp.locator('#sp-frame canvas').count() === 1, 'aperçu : scène en direct');
await vp.waitForTimeout(1000);
await vp.screenshot({ path: join(out, 'reglages-6-apercu-eclipse.png') });
await vp.waitForTimeout(1200);
check(await vp.locator('#sp-frame .ns-mark.on').count() === 1, 'aperçu : « Nyx » à la fin');
await vp.click('#sp-cancel');
check(await vp.locator('#sp-preview').isHidden() && await vp.locator('#sp-frame canvas').count() === 0, 'Annuler : aperçu fermé, contexte rendu');
check(!(await vp.evaluate(() => window.__actions)).some((a) => a.includes('splash')), 'Annuler : rien enregistré');
await vp.click('.sp-tile[data-splash="maree"]');
await vp.waitForTimeout(2200);
await vp.screenshot({ path: join(out, 'reglages-7-apercu-maree.png') });
await vp.click('#sp-frame');
await vp.waitForTimeout(700);
await vp.click('#sp-ok');
check((await vp.evaluate(() => window.__actions)).includes('nyx://reglages/splash?v=maree'), 'Valider : Marée enregistrée');
check(await vp.locator('.sp-tile.on').getAttribute('data-splash') === 'maree', 'Marée cochée');
await vp.click('.sp-tile[data-splash="aucune"]');
check((await vp.locator('#sp-frame').textContent()) === 'Démarrage instantané' && await vp.locator('#sp-frame canvas').count() === 0, '« Aucune » : pas de scène');
await vp.click('#sp-ok');
check((await vp.evaluate(() => window.__actions)).includes('nyx://reglages/splash?v=aucune'), 'Valider : Aucune');
await vp.waitForTimeout(400);
check(v.errors.length === 0, `aperçu : 0 erreur de console${v.errors.length ? ' : ' + v.errors.join(' | ') : ''}`);
await v.context.close();
const video = readdirSync(work).find((f) => f.endsWith('.webm'));
if (video) {
  renameSync(join(work, video), join(out, 'reglages-apercu-splash.webm'));
  console.log(`     vidéo : ${join(out, 'reglages-apercu-splash.webm')}`);
}

await browser.close();
rmSync(work, { recursive: true, force: true });
console.log(failures ? `\n${failures} échec(s).` : '\nTout est vert.');
process.exit(failures ? 1 : 0);
