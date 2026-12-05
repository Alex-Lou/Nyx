// Vignettes du sélecteur « Animation d'ouverture » : image finale de
// chaque scène (assets/splash/splash.html?mode=still, sans le mot « Nyx »),
// palette Nyx, JPEG léger. À relancer quand une scène change.
//
// Usage (depuis la racine du dépôt) :
//   NODE_PATH=$(npm root -g) node scripts/splash-thumbs.mjs
// Variables : CHROME_PATH (défaut /usr/bin/google-chrome).
import { createRequire } from 'node:module';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const require = createRequire(import.meta.url);
const { chromium } = require('playwright');

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const themeRs = readFileSync(join(root, 'crates', 'nyx-core', 'src', 'theme.rs'), 'utf8');
const TOKENS = themeRs.match(/pub const ROOT: &str = "((?:[^"\\]|\\.)*)";/s)[1].replace(/\\\n\s*/g, '').replace(/\\"/g, '"');
const html = readFileSync(join(root, 'assets', 'splash', 'splash.html'), 'utf8').replace('{{TOKENS}}', TOKENS);
const js = readFileSync(join(root, 'assets', 'splash', 'splash.js'), 'utf8');

const browser = await chromium.launch({ executablePath: process.env.CHROME_PATH || '/usr/bin/google-chrome' });
// 3:5, un peu plus grand que l'affichage (net sur écran dense).
const page = await browser.newPage({ viewport: { width: 168, height: 280 }, deviceScaleFactor: 1.5 });
await page.route('**/*', (r) => r.request().url().endsWith('/splash/splash.js')
  ? r.fulfill({ contentType: 'text/javascript', body: js })
  : r.fulfill({ contentType: 'text/html', body: html }));
for (const v of ['eclipse', 'constellation', 'maree']) {
  await page.goto(`https://appassets.androidplatform.net/splash/splash.html?v=${v}&mode=still&mark=0`);
  await page.waitForFunction(() => window.NyxSplash && window.NyxSplash.current);
  const path = join(root, 'assets', 'splash', `thumb-${v}.jpg`);
  await page.screenshot({ path, type: 'jpeg', quality: 78 });
  console.log(path);
}
await browser.close();
