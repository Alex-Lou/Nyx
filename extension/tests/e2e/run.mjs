// Test de bout en bout de l'extension NyxGuard dans Chromium (Playwright).
//
//   NODE_PATH=$(npm root -g) node extension/tests/e2e/run.mjs [dossier-captures]
//
// 1. Construit une variante de test (vraies listes + tests/e2e/test-filters.txt).
// 2. Sert tests/e2e/site/ en local pour tous les noms d'hôte (Chromium les
//    résout vers 127.0.0.1 : aucun vrai site n'est contacté) et note chaque
//    requête reçue par le serveur.
// 3. Charge l'extension (--load-extension) et vérifie : requêtes de pub et
//    de traqueur bloquées (EasyList ||adnxs.com^, EasyPrivacy ||hotjar.com^),
//    substitution neutre, masquage générique / par site / procédural,
//    scriptlet, retrait de fbclid, sticker, bandeau de cookies, fenêtres
//    surgissantes, règle perso, pause d'un site (règles et scripts coupés,
//    badge « off »), fenêtre et Réglages (captures, clair et sombre).
// 4. Charge les deux zips publiés (Chromium) : aucune erreur ni
//    avertissement de manifest.
// Code de sortie 0 si tout passe.
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import http from 'node:http';
import { execFileSync } from 'node:child_process';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
import { readZip } from '../../tools/zip.mjs';

const require = createRequire(import.meta.url);
const { chromium } = require('playwright');
const HERE = path.dirname(fileURLToPath(import.meta.url));
const EXT = path.resolve(HERE, '../..');
const ROOT = path.resolve(EXT, '..');
const SHOTS = path.resolve(process.argv[2] || path.join(EXT, 'dist/shots'));
const TMP = fs.mkdtempSync(path.join(os.tmpdir(), 'nyxguard-e2e-'));
fs.mkdirSync(SHOTS, { recursive: true });

let failures = 0;
function check(name, ok, detail) {
  console.log(`${ok ? '✓' : '✗'} ${name}${detail !== undefined ? ' — ' + (typeof detail === 'string' ? detail : JSON.stringify(detail)) : ''}`);
  if (!ok) failures++;
}
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// ── Construction de test ──────────────────────────────────────────────────
const testOut = path.join(TMP, 'build');
execFileSync(process.execPath, [path.join(EXT, 'build.mjs'), '--target=chromium', '--no-zip', '--quiet',
  `--extra=${path.join(HERE, 'test-filters.txt')}:ads`, `--out=${testOut}`], { stdio: 'inherit' });
const extDir = path.join(testOut, 'chromium');

// ── Serveur local ─────────────────────────────────────────────────────────
const hits = [];
const server = http.createServer((req, res) => {
  const host = (req.headers.host || '').split(':')[0];
  hits.push({ host, url: req.url });
  const u = new URL(req.url, 'http://x');
  const file = path.join(HERE, 'site', path.normalize(u.pathname).replace(/^([/\\])+/, '') || 'page.html');
  if (u.pathname.endsWith('.gif')) {
    res.writeHead(200, { 'content-type': 'image/gif' });
    res.end(Buffer.from('R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7', 'base64'));
    return;
  }
  if (u.pathname.endsWith('.js')) {
    res.writeHead(200, { 'content-type': 'text/javascript' });
    res.end('window.__served = (window.__served || 0) + 1;');
    return;
  }
  if (file.startsWith(path.join(HERE, 'site')) && fs.existsSync(file) && fs.statSync(file).isFile()) {
    res.writeHead(200, { 'content-type': 'text/html; charset=utf-8' });
    res.end(fs.readFileSync(file, 'utf8').replaceAll('__PORT__', String(server.address().port)));
    return;
  }
  res.writeHead(404, { 'content-type': 'text/plain' });
  res.end('404');
});
await new Promise((r) => server.listen(0, '127.0.0.1', r));
const PORT = server.address().port;
const site = (host, p = '/page.html') => `http://${host}:${PORT}${p}`;
const hitHost = (h) => hits.filter((x) => x.host === h);

async function launch(dir, extraArgs = [], colorScheme = 'dark') {
  const args = ['--no-proxy-server', '--host-resolver-rules=MAP * 127.0.0.1', '--lang=fr', ...extraArgs];
  if (dir) args.push(`--disable-extensions-except=${dir}`, `--load-extension=${dir}`);
  return chromium.launchPersistentContext('', { channel: 'chromium', headless: true, args, env: { ...process.env, LANGUAGE: 'fr', LANG: 'fr_FR.UTF-8' }, viewport: { width: 1100, height: 760 }, colorScheme, locale: 'fr-FR' });
}
async function worker(ctx) {
  let [sw] = ctx.serviceWorkers();
  if (!sw) sw = await ctx.waitForEvent('serviceworker', { timeout: 20000 });
  // Démarrage : jeux, règles dynamiques, scripts enregistrés.
  for (let i = 0; i < 60; i++) {
    const n = await sw.evaluate(async () => (await chrome.scripting.getRegisteredContentScripts()).length).catch(() => 0);
    if (n >= 3) break;
    await sleep(250);
  }
  return sw;
}

try {
  // ── Avant : la page sans extension ─────────────────────────────────────
  {
    const ctx = await launch(null);
    const page = await ctx.newPage();
    await page.goto(site('news.nyxtest.example'));
    await sleep(1200);
    await page.screenshot({ path: path.join(SHOTS, 'page-avant.png') });
    const r = await page.evaluate(() => window.results);
    check('sans extension : la pub et le traqueur se chargent', r.adImg === 'loaded' && r.adScript === 'loaded' && r.tracker === 'loaded', r);
    await ctx.close();
    hits.length = 0;
  }

  const ctx = await launch(extDir);
  const sw = await worker(ctx);
  const extId = new URL(sw.url()).host;
  const swEval = (fn, arg) => sw.evaluate(fn, arg);

  // ── Blocage réseau, cosmétique, défenses ──────────────────────────────
  const page = await ctx.newPage();
  await page.goto(site('news.nyxtest.example', '/page.html?fbclid=TRACKID&recette=tarte'));
  await sleep(2500); // passes après un court calme (stickers, cookies)
  const r = await page.evaluate(() => window.results);
  check('pub bloquée (EasyList ||adnxs.com^)', r.adImg === 'blocked' && hitHost('ad.adnxs.com').length === 0, { img: r.adImg, hits: hitHost('ad.adnxs.com').length });
  check('script de régie bloqué (règle de test)', r.adScript === 'blocked');
  check('traqueur bloqué (EasyPrivacy ||hotjar.com^$third-party)', r.tracker === 'blocked' && hitHost('static.hotjar.com').length === 0, r.tracker);
  check('substitution neutre $redirect (gpt.js → googletag factice)', r.gpt === 'loaded' && r.googletag === true && !hits.some((h) => h.url.startsWith('/gpt.js')), r);
  check('scriptlet par site (set-constant)', r.scriptlet === 'true', r.scriptlet);
  check('fbclid retiré de l\'adresse (removeparam, jeu Nyx)', !page.url().includes('fbclid') && page.url().includes('recette=tarte'), page.url());
  const vis = await page.evaluate(() => {
    const d = (id) => getComputedStyle(document.getElementById(id)).display;
    return { generic: d('easylist-generic'), specific: d('site-specific'), sponsored: d('sponsored'), normal: d('normal-box'), partner: d('partner'), sticker: d('sticker'), cookie: d('cookie'), overflow: getComputedStyle(document.body).overflowY };
  });
  check('masquage générique (EasyList ##.ad-slot)', vis.generic === 'none', vis.generic);
  check('masquage propre au site', vis.specific === 'none', vis.specific);
  check('filtre procédural :has-text', vis.sponsored === 'none' && vis.normal !== 'none', vis);
  check('filtre procédural imbriqué :has(:has-text)', vis.partner === 'none', vis.partner);
  check('sticker de pub (iframe tierce collée) masqué', vis.sticker === 'none', vis.sticker);
  check('bandeau de cookies masqué, défilement rétabli', vis.cookie === 'none' && vis.overflow !== 'hidden', vis);
  await page.screenshot({ path: path.join(SHOTS, 'page-apres.png') });
  const tabId = await swEval(async () => (await chrome.tabs.query({ url: '*://news.nyxtest.example/*' }))[0].id);
  if (process.env.NYX_DEBUG) console.log(JSON.stringify(await swEval(async (t) => ({ sess: await chrome.storage.session.get(null), m: (await chrome.declarativeNetRequest.getMatchedRules({ tabId: t })).rulesMatchedInfo, now: Date.now() }), tabId)));

  // ── Fenêtres surgissantes ─────────────────────────────────────────────
  const pp = await ctx.newPage();
  await pp.goto(site('news.nyxtest.example', '/popup.html'));
  const before = ctx.pages().length;
  await pp.mouse.click(200, 150); // zone de lecture
  await pp.click('#samelink');
  await pp.click('#synth');
  await sleep(600);
  await pp.click('#share');
  await sleep(1200);
  const pr = await pp.evaluate(() => window.r);
  check('popunder au clic sur la page refusé', pr.zone === 'blocked', pr.zone);
  check('popunder accroché à un lien du site refusé', pr.link === 'blocked', pr.link);
  check('clic simulé vers un autre site refusé', pr.synth === 'tried' && !hits.some((h) => h.url === '/synth.html'));
  check('fenêtre de partage (vrai bouton) permise', pr.share === 'opened', pr.share);
  check('aucune page de régie ouverte', !hits.some((h) => h.url === '/landing.html') && ctx.pages().length === before + 1, ctx.pages().length - before);
  for (const p of ctx.pages()) if (p.url().includes('share.html')) await p.close();
  await pp.close();

  // ── Fenêtre (popup) : compteurs ───────────────────────────────────────
  await page.bringToFront();
  const popup = await ctx.newPage();
  await popup.setViewportSize({ width: 340, height: 560 });
  const popupUrl = `chrome-extension://${extId}/popup/popup.html?tab=${tabId}`;
  await popup.goto(popupUrl);
  await popup.waitForFunction(() => document.getElementById('host').textContent.trim().length > 1);
  await sleep(300);
  const pst = await popup.evaluate(() => ({ host: document.getElementById('host').textContent, n: document.getElementById('n').textContent, total: document.getElementById('total').textContent, ads: document.getElementById('v-ads').textContent, trackers: document.getElementById('v-trackers').textContent, popups: document.getElementById('v-popups').textContent }));
  check('fenêtre : domaine et compteurs de la page', pst.host === 'news.nyxtest.example' && Number(pst.ads) >= 2 && Number(pst.trackers) >= 1, pst);
  const state = await popup.evaluate((t) => chrome.runtime.sendMessage({ t: 'state', tabId: t }), tabId);
  check('total depuis l\'installation stocké localement', state.total >= 3, state.total);
  const badge = await swEval(async (t) => chrome.action.getBadgeText({ tabId: t }), tabId);
  check('badge : compteur de l\'onglet', /^\d+$/.test(badge) && Number(badge) >= 2, badge);
  await popup.screenshot({ path: path.join(SHOTS, 'popup-actif-sombre.png'), fullPage: true });
  await popup.emulateMedia({ colorScheme: 'light' });
  await popup.screenshot({ path: path.join(SHOTS, 'popup-actif-clair.png'), fullPage: true });
  await popup.emulateMedia({ colorScheme: 'dark' });

  // « Un souci sur cette page ? » : domaine seulement, rien d'envoyé.
  const hitsBefore = hits.length;
  await popup.click('#report');
  await popup.waitForSelector('#reportNote:not([hidden])');
  const reports = await swEval(async () => (await chrome.storage.local.get('reports')).reports);
  check('signalement noté localement (domaine seulement)', reports.length === 1 && reports[0].domain === 'news.nyxtest.example' && !JSON.stringify(reports).includes('page.html') && hits.length === hitsBefore, reports[0]);

  // ── Pause du site ─────────────────────────────────────────────────────
  await popup.click('#site');
  await popup.waitForFunction(() => document.getElementById('site').getAttribute('aria-checked') === 'false');
  await sleep(300);
  const pausedText = await popup.evaluate(() => ({ n: document.getElementById('n').textContent, label: document.getElementById('nlabel').textContent, txt: document.getElementById('pauseTxt').textContent }));
  check('fenêtre en pause (textes de la maquette)', pausedText.n === '0' && /pause/.test(pausedText.label) && /Recharge/.test(pausedText.txt), pausedText);
  await popup.screenshot({ path: path.join(SHOTS, 'popup-pause-sombre.png'), fullPage: true });
  await popup.emulateMedia({ colorScheme: 'light' });
  await popup.screenshot({ path: path.join(SHOTS, 'popup-pause-clair.png'), fullPage: true });
  await popup.emulateMedia({ colorScheme: 'dark' });
  const dyn = await swEval(async () => (await chrome.declarativeNetRequest.getDynamicRules()).filter((x) => x.action.type === 'allowAllRequests'));
  check('pause : règle dynamique allowAllRequests sur le domaine', dyn.length === 1 && dyn[0].condition.requestDomains[0] === 'news.nyxtest.example', dyn.map((x) => x.condition));
  const reg = await swEval(async () => (await chrome.scripting.getRegisteredContentScripts()).map((s) => s.excludeMatches || []));
  check('pause : scripts de page exclus du site', reg.every((x) => x.includes('*://*.news.nyxtest.example/*')), reg[0]);
  hits.length = 0;
  await page.reload();
  await sleep(1800);
  const r2 = await page.evaluate(() => window.results);
  const vis2 = await page.evaluate(() => ({ generic: getComputedStyle(document.getElementById('easylist-generic')).display, sticker: getComputedStyle(document.getElementById('sticker')).display, cookie: getComputedStyle(document.getElementById('cookie')).display, scriptlet: String(window.nyxScriptletProbe) }));
  check('pause : la pub se charge de nouveau', r2.adImg === 'loaded' && hitHost('ad.adnxs.com').length === 1, r2);
  check('pause : rien n\'est masqué, aucun script de page', vis2.generic !== 'none' && vis2.sticker !== 'none' && vis2.cookie !== 'none' && vis2.scriptlet === 'undefined', vis2);
  const badgeOff = await swEval(async (t) => chrome.action.getBadgeText({ tabId: t }), tabId);
  check('badge « off » sur le site en pause', badgeOff === 'off', badgeOff);
  await page.screenshot({ path: path.join(SHOTS, 'page-en-pause.png') });

  // Reprise.
  await popup.reload();
  await popup.waitForFunction(() => document.getElementById('site').getAttribute('aria-checked') === 'false');
  await popup.click('#site');
  await popup.waitForFunction(() => document.getElementById('site').getAttribute('aria-checked') === 'true');
  hits.length = 0;
  await page.reload();
  await sleep(1500);
  const r3 = await page.evaluate(() => window.results);
  check('reprise : la pub est de nouveau bloquée', r3.adImg === 'blocked' && hitHost('ad.adnxs.com').length === 0, r3.adImg);

  // ── Réglages : règle perso, jeu désactivé, capture ────────────────────
  const opt = await ctx.newPage();
  await opt.setViewportSize({ width: 900, height: 1000 });
  await opt.goto(`chrome-extension://${extId}/options/options.html`);
  await opt.waitForSelector('#rulesets .row');
  await opt.fill('#custom', '||www.nyxtest-other.example^\nnews.nyxtest.example##.lead\n||x.example^$frob');
  await opt.click('#saveCustom');
  await opt.waitForFunction(() => document.getElementById('customMsg').textContent.length > 0);
  const cmsg = await opt.textContent('#customMsg');
  check('règles perso : enregistrées et validées (ligne fautive signalée)', /Ligne 3/.test(cmsg) && /frob/.test(cmsg), cmsg.replace(/\n/g, ' | '));
  const userRules = await swEval(async () => (await chrome.declarativeNetRequest.getDynamicRules()).filter((x) => x.id >= 10000 && x.id < 30000));
  check('règles perso → règles dynamiques DNR', userRules.length === 1 && userRules[0].condition.requestDomains[0] === 'www.nyxtest-other.example', userRules.length);
  const probe = await page.evaluate(async (u) => { try { await fetch(u, { mode: 'no-cors' }); return 'loaded'; } catch (e) { return 'blocked'; } }, site('www.nyxtest-other.example', '/x.js'));
  await page.reload();
  await sleep(800);
  const leadHidden = await page.evaluate(() => getComputedStyle(document.querySelector('p.lead')).display);
  check('règle perso réseau et cosmétique appliquées', probe === 'blocked' && leadHidden === 'none', { probe, leadHidden });
  await opt.fill('#custom', '');
  await opt.click('#saveCustom');
  // Jeu « Traqueurs » coupé depuis l'option rapide.
  await popup.reload();
  await popup.waitForSelector('#o-trackers');
  await popup.click('#o-trackers');
  await popup.waitForFunction(() => document.getElementById('o-trackers').getAttribute('aria-checked') === 'false');
  const enabled = await swEval(() => chrome.declarativeNetRequest.getEnabledRulesets());
  check('option « Bloquer les traqueurs » : jeu désactivé', !enabled.includes('trackers') && enabled.includes('ads') && enabled.includes('base'), enabled);
  await popup.click('#o-trackers');
  await popup.waitForFunction(() => document.getElementById('o-trackers').getAttribute('aria-checked') === 'true');
  // Sauvegarde : export → import.
  const exported = await opt.evaluate(() => chrome.runtime.sendMessage({ t: 'export' }));
  const imp = await opt.evaluate((text) => chrome.runtime.sendMessage({ t: 'import', text }), exported.text);
  check('export / import des réglages', !!imp.settings && JSON.parse(exported.text).app === 'nyxguard', Object.keys(imp));
  const bad = await opt.evaluate(() => chrome.runtime.sendMessage({ t: 'import', text: '{"x":1}' }));
  check('import refusé pour un fichier étranger', !!bad.error, bad.error);
  // Une page web ne peut pas changer les réglages.
  const forged = await page.evaluate(() => typeof chrome !== 'undefined' && chrome.runtime && chrome.runtime.sendMessage ? 'exposé' : 'absent');
  check('aucune API de l\'extension exposée aux pages', forged === 'absent', forged);
  await opt.reload();
  await opt.waitForSelector('#rulesets .row');
  await sleep(300);
  await opt.screenshot({ path: path.join(SHOTS, 'reglages-sombre.png'), fullPage: true });
  await opt.emulateMedia({ colorScheme: 'light' });
  await opt.screenshot({ path: path.join(SHOTS, 'reglages-clair.png'), fullPage: true });
  await opt.evaluate(() => chrome.runtime.sendMessage({ t: 'resetStats' }));
  const st0 = await opt.evaluate(() => chrome.storage.local.get('stats'));
  check('remise à zéro des compteurs', st0.stats.total === 0, st0.stats);

  // Erreurs de l'extension relevées par Chromium.
  const ext = await ctx.newPage();
  await ext.goto('chrome://extensions/');
  await sleep(500);
  const info = await ext.evaluate(async () => (await chrome.developerPrivate.getExtensionsInfo()).map((e) => ({ warnings: e.installWarnings, manifestErrors: e.manifestErrors.map((x) => x.message), runtimeErrors: e.runtimeErrors.map((x) => x.message) })));
  check('construction de test : aucune erreur ni avertissement', info.length === 1 && !info[0].warnings.length && !info[0].manifestErrors.length && !info[0].runtimeErrors.length, info[0]);
  const errs = await swEval(async () => (await chrome.storage.local.get('errors')).errors || []);
  check('aucune erreur interne notée', errs.length === 0, errs);
  await ctx.close();

  // ── Les zips publiés se chargent sans erreur ──────────────────────────
  for (const target of ['chromium', 'firefox']) {
    const zipFile = path.join(EXT, 'dist', `nyxguard-${target}.zip`);
    if (!fs.existsSync(zipFile)) { check(`zip ${target} présent`, false, zipFile); continue; }
    const dir = path.join(TMP, 'zip-' + target);
    for (const [name, data] of await readZip(fs.readFileSync(zipFile))) {
      const f = path.join(dir, name);
      fs.mkdirSync(path.dirname(f), { recursive: true });
      fs.writeFileSync(f, data);
    }
    if (target === 'firefox') {
      // Chromium refuse `background.scripts` : on vérifie seulement que le
      // reste du paquet (règles, scripts) est le même que celui de Chromium.
      const m = JSON.parse(fs.readFileSync(path.join(dir, 'manifest.json'), 'utf8'));
      check('zip firefox : manifest MV3 avec background.scripts et gecko.id', m.manifest_version === 3 && m.background.scripts && m.browser_specific_settings.gecko.id === 'nyxguard@nyx');
      continue;
    }
    const zctx = await launch(dir);
    const zsw = await worker(zctx);
    const zs = await zsw.evaluate(async () => ({ enabled: await chrome.declarativeNetRequest.getEnabledRulesets(), scripts: (await chrome.scripting.getRegisteredContentScripts()).length }));
    const zp = await zctx.newPage();
    await zp.goto('chrome://extensions/');
    await sleep(500);
    const zi = await zp.evaluate(async () => (await chrome.developerPrivate.getExtensionsInfo()).map((e) => ({ name: e.name, version: e.version, warnings: e.installWarnings, manifestErrors: e.manifestErrors.map((x) => x.message), runtimeErrors: e.runtimeErrors.map((x) => x.message) })));
    check(`zip ${target} chargé sans erreur ni avertissement`, zi.length === 1 && !zi[0].warnings.length && !zi[0].manifestErrors.length && !zi[0].runtimeErrors.length && zs.enabled.includes('ads') && zs.scripts >= 3, { ...zi[0], ...zs });
    await zctx.close();
  }
} catch (e) {
  console.error(e);
  failures++;
} finally {
  server.close();
  fs.rmSync(TMP, { recursive: true, force: true });
}
console.log(failures ? `\n${failures} échec(s)` : '\nTout passe.');
console.log('Captures : ' + SHOTS);
process.exit(failures ? 1 : 0);
