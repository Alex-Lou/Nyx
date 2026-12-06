// Banc de l'animation d'ouverture (assets/splash/splash.js) :
//  1. la page autonome d'Android (assets/splash/splash.html, palette Nyx
//     puis une palette WuOS) : chaque scène s'affiche sans erreur, le mot
//     « Nyx » apparaît, la boucle d'images S'ARRÊTE après 1,8 s, `destroy`
//     rend le contexte WebGL ; image finale seule si les animations sont
//     réduites ;
//  2. le calque du chrome Windows (chrome/ouverture.js) : joue la scène
//     reçue de Rust, s'efface en 2,1 s au plus et envoie `splashDone`,
//     plus tôt sur « fin » (Nyx prêt) ou au toucher, rien sans scène.
// Capture chaque scène (téléphone, PC) et exige 0 erreur de console.
//
// Usage (depuis la racine du dépôt) :
//   NODE_PATH=$(npm root -g) node tests/chrome/splash.mjs [dossier des captures]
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
const out = resolve(process.argv[2] || join(root, 'target', 'chrome-shots', 'splash'));
mkdirSync(out, { recursive: true });

const themeRs = readFileSync(join(root, 'crates', 'nyx-core', 'src', 'theme.rs'), 'utf8');
const TOKENS = themeRs.match(/pub const ROOT: &str = "((?:[^"\\]|\\.)*)";/s)[1].replace(/\\\n\s*/g, '').replace(/\\"/g, '"');
// Palette WuOS d'exemple (forme de theme::render_tokens) : autres accents.
const WUOS = '<style id="nyx-tokens">:root{--nyx-void:#101418;--nyx-bg2:#0b1016;--nyx-star:#ffe7c2;' +
  '--nyx-nebula:#ff8a5c;--nyx-aurora:#7ad7ff;--nyx-text:#f2f2f2;--nyx-themed:1;--nyx-light:0}</style>';
const SPLASH_JS = readFileSync(join(root, 'assets', 'splash', 'splash.js'), 'utf8');
const SPLASH_HTML = readFileSync(join(root, 'assets', 'splash', 'splash.html'), 'utf8');
const protocolRs = readFileSync(join(root, 'crates', 'nyx-win', 'src', 'protocol.rs'), 'utf8');
const CHROME_CSP = protocolRs.match(/const CHROME_CSP: &str = "((?:[^"\\]|\\.)*)";/s)[1].replace(/\\\n\s*/g, '');

let failures = 0;
const check = (ok, what) => {
  console.log(`${ok ? 'ok  ' : 'ÉCHEC'} ${what}`);
  if (!ok) failures++;
};

const browser = await chromium.launch({ executablePath: process.env.CHROME_PATH || '/usr/bin/google-chrome' });

/** Page qui compte les images demandées (requestAnimationFrame). */
async function counted(context) {
  const page = await context.newPage();
  const errors = [];
  page.on('console', (m) => { if (m.type() === 'error') errors.push(m.text()); });
  page.on('pageerror', (e) => errors.push(`exception : ${e.message}`));
  await page.addInitScript(() => {
    window.__frames = 0;
    const raf = window.requestAnimationFrame.bind(window);
    window.requestAnimationFrame = (cb) => { window.__frames++; return raf(cb); };
  });
  return { page, errors };
}

// ── 1. Page autonome (Android) ───────────────────────────────────────────
const phone = await browser.newContext({ viewport: { width: 390, height: 844 }, deviceScaleFactor: 2 });
const { page, errors } = await counted(phone);
let tokens = TOKENS;
await page.route('https://appassets.androidplatform.net/**', (route) => {
  const path = new URL(route.request().url()).pathname;
  if (path === '/splash/splash.js') return route.fulfill({ contentType: 'text/javascript', body: SPLASH_JS });
  if (path === '/splash/splash.html') return route.fulfill({ contentType: 'text/html', body: SPLASH_HTML.replace('{{TOKENS}}', tokens) });
  return route.fulfill({ status: 404, body: '' });
});
const URL_BASE = 'https://appassets.androidplatform.net/splash/splash.html';
for (const v of ['eclipse', 'constellation', 'maree']) {
  await page.goto(`${URL_BASE}?v=${v}&mode=full`);
  check(await page.evaluate(() => window.NyxSplash.current.ok), `${v} : WebGL prêt`);
  await page.waitForTimeout(800);
  await page.screenshot({ path: join(out, `splash-${v}-milieu.png`) });
  await page.waitForTimeout(1300);
  check(await page.locator('.ns-mark.on').count() === 1, `${v} : « Nyx · une lumière plus douce »`);
  const frames = await page.evaluate(() => window.__frames);
  await page.waitForTimeout(400);
  check(await page.evaluate(() => window.__frames) === frames, `${v} : plus aucune image après 1,8 s`);
  await page.screenshot({ path: join(out, `splash-${v}-fin.png`) });
  await page.evaluate(() => window.NyxSplash.current.destroy());
  check(await page.locator('canvas').count() === 0 && await page.locator('.ns-mark').count() === 0, `${v} : destroy retire le canevas`);
}
console.log(`     captures : ${join(out, 'splash-*.png')}`);
// Animations réduites : une seule image, la finale.
await page.goto(`${URL_BASE}?v=maree&mode=full&reduce=1`);
await page.waitForTimeout(300);
check(await page.evaluate(() => window.__frames) === 0 && await page.locator('.ns-mark.on').count() === 1, 'réduit : image finale, aucune boucle');
// Palette WuOS : mêmes scènes, autres couleurs.
tokens = WUOS;
await page.goto(`${URL_BASE}?v=eclipse&mode=full`);
await page.waitForTimeout(2000);
await page.screenshot({ path: join(out, 'splash-eclipse-wuos.png') });
check(await page.evaluate(() => getComputedStyle(document.querySelector('#splash')).getPropertyValue('--ns-neb')) === 'rgb(255,138,92)', 'WuOS : accents de la palette');
tokens = TOKENS;
// Choix inconnu : défaut Constellation, aucune erreur.
await page.goto(`${URL_BASE}?v=autre`);
check(await page.evaluate(() => window.NyxSplash.current.ok), 'choix inconnu : Constellation');
check(errors.length === 0, `page autonome : 0 erreur${errors.length ? ' : ' + errors.join(' | ') : ''}`);
await phone.close();

// ── 2. Calque du chrome Windows (ouverture.js) ───────────────────────────
const FILES = {
  'index.html': ['text/html; charset=utf-8', readFileSync(join(chromeDir, 'index.html'), 'utf8').replace('{{TOKENS}}', TOKENS)],
  'splash.js': ['text/javascript; charset=utf-8', SPLASH_JS],
};
for (const f of ['chrome.css', 'onglets.css', 'bouclier.css', 'import.css', 'messages.css']) FILES[f] = ['text/css; charset=utf-8', readFileSync(join(chromeDir, f), 'utf8')];
for (const f of ['chrome.js', 'onglets.js', 'bouclier.js', 'import.js', 'ouverture.js', 'messages.js']) FILES[f] = ['text/javascript; charset=utf-8', readFileSync(join(chromeDir, f), 'utf8')];
const BASE = {
  tabs: [{ id: 1, title: 'Nouvel onglet', active: true, loading: true, private: false }], url: '', loading: true,
  canGoBack: false, canGoForward: false, bookmarked: false, canBookmark: false, prompt: null, overlay: null, menu: null,
  capsuleCmd: '', update: null, hasUpdate: false, private: false, canReopen: false, shield: null, splash: null,
};

async function chromePage(reducedMotion) {
  const context = await browser.newContext({ viewport: { width: 1280, height: 800 }, reducedMotion });
  const { page: p, errors: errs } = await counted(context);
  await p.route('https://nyxui.localhost/**', (route) => {
    const file = FILES[new URL(route.request().url()).pathname.slice(1) || 'index.html'];
    if (!file) return route.fulfill({ status: 404, body: '' });
    return route.fulfill({ status: 200, headers: { 'content-type': file[0], 'content-security-policy': CHROME_CSP }, body: file[1] });
  });
  await p.addInitScript(() => {
    window.__sent = [];
    window.ipc = { postMessage: (s) => window.__sent.push(JSON.parse(s)) };
  });
  await p.goto('https://nyxui.localhost/index.html');
  await p.waitForFunction(() => window.nyx && window.nyxOuverture && window.__sent.some((m) => m.cmd === 'ready'));
  return { context, p, errs };
}
const done = (p) => p.evaluate(() => window.__sent.some((m) => m.cmd === 'splashDone'));
const update = (p, s) => p.evaluate((st) => window.nyx.update(st), s);

// Déroulé complet : 1,8 s + 0,3 s, puis splashDone.
let c = await chromePage('no-preference');
await update(c.p, BASE);
check(await c.p.locator('#ouverture').isHidden(), 'sans scène : calque caché');
const t0 = Date.now();
await update(c.p, { ...BASE, splash: 'constellation' });
check(await c.p.locator('#ouverture canvas').count() === 1, 'scène lancée dans le calque plein écran');
await c.p.waitForTimeout(1000);
await c.p.screenshot({ path: join(out, 'chrome-ouverture-constellation.png') });
await c.p.waitForFunction(() => window.__sent.some((m) => m.cmd === 'splashDone'), null, { timeout: 4000 });
const took = Date.now() - t0;
check(took <= 2100 + 250, `splashDone après ${took} ms (≤ 1,8 s + 0,3 s)`);
check(await c.p.locator('#ouverture').isHidden() && await c.p.locator('#ouverture *').count() === 0, 'calque vidé, canevas retiré');
await update(c.p, { ...BASE, splash: 'maree' });
check(await c.p.locator('#ouverture').isHidden(), 'jamais rejouée (une fois par démarrage)');
check(c.errs.length === 0, `chrome : 0 erreur${c.errs.length ? ' : ' + c.errs.join(' | ') : ''}`);
await c.context.close();

// Nyx prêt avant la fin : « fin » → fondu de 0,3 s tout de suite.
c = await chromePage('no-preference');
await update(c.p, { ...BASE, splash: 'eclipse' });
await c.p.waitForTimeout(500);
await c.p.screenshot({ path: join(out, 'chrome-ouverture-eclipse.png') });
const t1 = Date.now();
await update(c.p, { ...BASE, splash: 'fin' });
await c.p.waitForFunction(() => window.__sent.some((m) => m.cmd === 'splashDone'), null, { timeout: 2000 });
check(Date.now() - t1 <= 300 + 200, `« fin » : effacée en ${Date.now() - t1} ms`);
await c.context.close();

// « fin » avant même le début : rien à jouer.
c = await chromePage('no-preference');
await update(c.p, { ...BASE, splash: 'fin' });
check(await done(c.p) && await c.p.locator('#ouverture').isHidden(), '« fin » d’emblée : splashDone sans scène');
await c.context.close();

// Un toucher efface la scène.
c = await chromePage('no-preference');
await update(c.p, { ...BASE, splash: 'maree' });
await c.p.waitForTimeout(300);
await c.p.mouse.click(640, 400);
await c.p.waitForTimeout(450);
check(await done(c.p), 'toucher : effacée aussitôt');
await c.context.close();

// Animations réduites : image finale, brièvement, sans boucle.
c = await chromePage('reduce');
const before = await c.p.evaluate(() => window.__frames);
await update(c.p, { ...BASE, splash: 'constellation' });
await c.p.waitForTimeout(200);
check(await c.p.locator('#ouverture .ns-mark.on').count() === 1, 'réduit : image finale et « Nyx »');
// Attente par minuterie (l'attente par défaut de Playwright compte des images).
await c.p.waitForFunction(() => window.__sent.some((m) => m.cmd === 'splashDone'), null, { timeout: 2000, polling: 100 });
const after = await c.p.evaluate(() => window.__frames);
check(after - before <= 2, `réduit : aucune boucle d’images (${after - before})`);
check(c.errs.length === 0, `chrome (réduit) : 0 erreur${c.errs.length ? ' : ' + c.errs.join(' | ') : ''}`);
await c.context.close();

await browser.close();
console.log(failures ? `\n${failures} échec(s).` : '\nTout est vert.');
process.exit(failures ? 1 : 0);
