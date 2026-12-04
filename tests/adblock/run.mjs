// Banc NyxGuard : charge tests/adblock/stream.html dans Chrome (Playwright)
// trois fois — sans protection, réseau seul (NyxGuard ≤ 0.5), puis avec
// NyxGuard renforcé simulé comme sur Android :
//   • réseau      : chaque requête passe par blockResponse (shouldInterceptRequest)
//   • navigation  : redirection principale sans geste → check_navigation
//   • popups      : nouvelle fenêtre après un vrai clic → check_popup (onCreateWindow)
//   • cosmétique  : assets/nyxguard/content.js en début de document, pont
//                   `nyxguard` simulé (addWebMessageListener) : l'origine
//                   transmise est celle du cadre (source.frame), jamais le message
//   • amorçage    : scriptlets du cadre principal injectés avant la page
//                   (addDocumentStartJavaScript par hôte)
// Toutes les décisions viennent du VRAI code Rust (exemple guard_oracle).
//
// Usage (depuis la racine du dépôt) :
//   NODE_PATH=$(npm root -g) node tests/adblock/run.mjs
// Variables : CHROME_PATH (défaut /usr/bin/google-chrome), CARGO_TARGET_DIR.
import { createRequire } from 'node:module';
import { spawn } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import readline from 'node:readline';

const require = createRequire(import.meta.url);
const { chromium } = require('playwright');

const here = dirname(fileURLToPath(import.meta.url));
const root = join(here, '..', '..');
const read = (p) => readFileSync(join(here, p), 'utf8');
const contentJs = readFileSync(join(root, 'assets', 'nyxguard', 'content.js'), 'utf8');

const MAIN = 'https://stream.nyxtest.example/';
const FIXTURES = {
  'https://stream.nyxtest.example/': ['text/html', read('stream.html')],
  'https://stream.nyxtest.example/episode-43': ['text/html', read('fixtures/episode.html')],
  'https://cdn.nyxtest-ads.example/ads.js': ['application/javascript', 'window.canRunAds = true;'],
  'https://frames.nyxtest-ads.example/banner.html': ['text/html', read('fixtures/banner.html')],
  'https://widgets.nyxtest-cdn.example/widget.html': ['text/html', read('fixtures/widget.html')],
};
const fixture = (url) => {
  const clean = url.split('#')[0];
  if (FIXTURES[clean]) return FIXTURES[clean];
  if (clean.startsWith('https://pop.nyxtest-ads.example/')) return ['text/html', '<body>POPUNDER</body>'];
  if (clean.startsWith('https://redirect.nyxtest-ads.example/')) return ['text/html', '<body>CASINO</body>'];
  return null;
};

// ── Oracle Rust ──────────────────────────────────────────────────────────
function startOracle() {
  const proc = spawn('cargo', ['run', '-q', '-p', 'nyx-ffi', '--example', 'guard_oracle', '--', join(here, 'filters.txt')], {
    cwd: root, stdio: ['pipe', 'pipe', 'inherit'],
  });
  const rl = readline.createInterface({ input: proc.stdout });
  const waiting = [];
  rl.on('line', (line) => { const w = waiting.shift(); if (w) w(JSON.parse(line).r); });
  let chain = Promise.resolve();
  const ask = (q) => {
    const p = chain.then(() => new Promise((res) => { waiting.push(res); proc.stdin.write(JSON.stringify(q) + '\n'); }));
    chain = p.catch(() => { });
    return p;
  };
  return { ask, stop: () => proc.kill() };
}

async function run(mode, oracle) {
  const guarded = mode === 'full';
  const network = mode !== 'none';
  const browser = await chromium.launch({ executablePath: process.env.CHROME_PATH || '/usr/bin/google-chrome' });
  const context = await browser.newContext();
  const page = await context.newPage();
  const m = { adRequests: 0, blockedRequests: 0, popupsLoaded: 0, popupsRefused: 0, redirectsFollowed: 0, redirectsBlocked: 0, framePopups: 0 };

  await context.route('**/*', async (route) => {
    const req = route.request();
    const url = req.url();
    let frame = null;
    try { frame = req.frame(); } catch (e) { /* popup : requête émise avant son cadre */ }
    const p = frame ? frame.page() : null;
    const isMainNav = req.isNavigationRequest() && (!frame || frame === p.mainFrame());
    const top = page.mainFrame().url();
    if (isMainNav && p !== page) {
      // Nouvelle fenêtre (popup). Android : onCreateWindow (geste exigé)
      // puis check_popup sur l'URL résolue.
      if (guarded && await oracle.ask({ op: 'popup', url, opener: top })) {
        m.popupsRefused++;
        await route.abort('blockedbyclient');
        if (p) await p.close().catch(() => { });
        return;
      }
      m.popupsLoaded++;
    } else if (isMainNav && p === page && url !== MAIN && top.startsWith('https://')) {
      // Navigation principale décidée par la page (setTimeout sans geste).
      const verdict = guarded ? await oracle.ask({ op: 'nav', url, from: top, gesture: false }) : '';
      // Android annule la navigation (puis affiche la page NyxGuard) : un
      // 204 laisse de même la page courante en place.
      if (verdict) { m.redirectsBlocked++; await route.fulfill({ status: 204, body: '' }); return; }
      m.redirectsFollowed++;
    } else if (!isMainNav && network) {
      const h = req.headers();
      const type = await oracle.ask({ op: 'type', url, accept: h['accept'] || '', dest: h['sec-fetch-dest'] || '' });
      const res = await oracle.ask({ op: 'block', url, src: frame.url() || top, type, top });
      if (res !== null) { m.blockedRequests++; await route.abort('blockedbyclient'); return; }
    }
    if (url.includes('nyxtest-ads.example')) m.adRequests++;
    const f = fixture(url);
    if (!f) return route.abort();
    return route.fulfill({ status: 200, contentType: f[0] + '; charset=utf-8', body: f[1] });
  });

  if (guarded) {
    // Pont `nyxguard` : addWebMessageListener (origine = cadre émetteur).
    await page.exposeBinding('__nyxBridge', async (source, raw) => {
      const msg = JSON.parse(raw);
      const frameUrl = source.frame.url();
      const topUrl = page.mainFrame().url();
      if (msg.t === 'init') return oracle.ask({ op: 'cosmetic', frame: frameUrl, top: topUrl });
      if (msg.t === 'ids') {
        const css = await oracle.ask({ op: 'generic', frame: frameUrl, top: topUrl, msg: raw });
        return css ? JSON.stringify({ t: 'css', css }) : '';
      }
      if (msg.t === 'pop') m.framePopups++;
      return '';
    });
    await page.addInitScript(() => {
      const listeners = [];
      window.nyxguard = {
        postMessage(s) { window.__nyxBridge(s).then((r) => { if (r) listeners.forEach((f) => f({ data: r })); }); },
        addEventListener(t, f) { if (t === 'message') listeners.push(f); },
      };
    });
    // Amorçage synchrone du cadre principal (scriptlets avant la page).
    const prime = await oracle.ask({ op: 'scriptlets', url: MAIN });
    if (prime) {
      await page.addInitScript({ content: `if (location.hostname === 'stream.nyxtest.example') {\n${prime}\n}` });
    }
    await page.addInitScript({ content: contentJs });
  }

  await page.goto(MAIN);
  await page.waitForTimeout(700);
  await page.mouse.click(400, 120); // geste réel : déclenche le popunder
  await page.waitForTimeout(300);
  const dom = await page.evaluate(() => {
    const visible = (el) => !!el && getComputedStyle(el).display !== 'none' && el.getClientRects().length > 0;
    const ads = ['#top-banner', '.ad-slot:not(.late)', '.ad-slot.late', '[data-ad-unit]', '.overlay-ad', '#sticker', '#sticker2'];
    const sponsors = [...document.querySelectorAll('.sponsor-box')];
    return {
      visibleAds: ads.filter((s) => visible(document.querySelector(s))).length + (visible(sponsors[0]) ? 1 : 0),
      totalAds: ads.length + 1,
      contentKept: visible(sponsors[1]) && visible(document.querySelector('#player')) && visible(document.querySelector('#sitebar')),
      wall: !!window.__report.wall,
      popMagic: window.__report.popMagic,
      frameOpen: window.__report.frameOpen,
    };
  });
  await page.waitForTimeout(1500); // la redirection automatique part à 1,5 s
  dom.finalUrl = page.url();
  await browser.close();
  return { ...m, ...dom };
}

const oracle = startOracle();
try {
  const before = await run('none', oracle);
  const legacy = await run('network', oracle);
  const after = await run('full', oracle);
  const rows = [
    ['Requêtes publicitaires chargées', 'adRequests'],
    ['Requêtes bloquées (réseau)', 'blockedRequests'],
    ['Popups chargés / refusés', (r) => `${r.popupsLoaded} / ${r.popupsRefused}`],
    ['Redirections suivies / bloquées', (r) => `${r.redirectsFollowed} / ${r.redirectsBlocked}`],
    ['window.open d\'iframe', (r) => `${r.frameOpen} (${r.framePopups} neutralisé)`],
    ['Bannières visibles', (r) => `${r.visibleAds} / ${r.totalAds}`],
    ['Contenu légitime intact', 'contentKept'],
    ['Mur anti-bloqueur', 'wall'],
    ['Config popMagic', 'popMagic'],
    ['URL finale', 'finalUrl'],
  ];
  const cell = (r, k) => String(typeof k === 'function' ? k(r) : r[k]);
  console.log('| Mesure | Sans protection | NyxGuard 0.5 (réseau seul) | NyxGuard renforcé |\n|---|---|---|---|');
  for (const [label, k] of rows) console.log(`| ${label} | ${cell(before, k)} | ${cell(legacy, k)} | ${cell(after, k)} |`);
  const ok = after.adRequests === 0 && after.popupsLoaded === 0 && after.redirectsFollowed === 0
    && after.visibleAds === 0 && after.contentKept && !after.wall && after.popMagic === 'aborted'
    && after.frameOpen === 'refused' && after.finalUrl === MAIN;
  console.log(ok ? '\nOK : toutes les défenses NyxGuard ont tenu.' : '\nÉCHEC : au moins une défense n\'a pas tenu.');
  process.exitCode = ok ? 0 : 1;
} finally {
  oracle.stop();
}
