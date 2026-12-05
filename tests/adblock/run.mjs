// Banc NyxGuard : charge tests/adblock/stream.html dans Chrome (Playwright)
// quatre fois — sans protection, réseau seul (NyxGuard ≤ 0.5), NyxGuard
// renforcé simulé comme sur Android, puis comme sous Windows (WebView2) :
//   • réseau      : chaque requête passe par blockResponse (shouldInterceptRequest),
//                   réponse neutre servie pour les $redirect
//   • navigation  : navigation principale → check_navigation (geste = toucher
//                   récent), puis tab_under juste après une tentative de popup
//   • popups      : nouvelle fenêtre → popup_allowed (onCreateWindow), avec
//                   le lien réellement touché (HitTestResult)
//   • dialogues   : dialog_allowed (onJsAlert…), compteur par page
//   • cosmétique  : assets/nyxguard/content.js en début de document, pont
//                   `nyxguard` simulé (addWebMessageListener) : l'origine
//                   transmise est celle du cadre (source.frame), jamais le message
//   • amorçage    : scriptlets du cadre principal injectés avant la page
//                   (addDocumentStartJavaScript par hôte)
//   • WebSocket   : serveur simulé (routeWebSocket) qui pousse une « pub »
// Windows : même chose, mais `nyxguard` vient du VRAI pont
// crates/nyx-win/src/guard_bridge.js au-dessus d'un `chrome.webview` simulé
// (messages préfixés d'un secret, réponses adressées à l'origine du cadre,
// décisions par `page_message`), et le lien touché vient des messages `tap`
// de content.js au lieu du HitTest d'Android.
// Toutes les décisions viennent du VRAI code Rust (exemple guard_oracle).
// Les touchers sont de vrais clics de confiance (page.mouse).
//
// Pack « sûreté & défense » (runSafety) : verdicts Rust (hameçonnage, sosies,
// pays bloqués, dark web, IP brute, HTTPS d'abord, téléchargements), page
// d'alerte assets/nyxguard/blocked.html rendue pour chaque variante, et
// anti-empreinte assets/nyxguard/fp.js (relecture stable sur un site,
// différente d'un site à l'autre, captcha dessiné intact, sélection WebGL
// exacte, coupé sur un site autorisé).
//
// Vidéo et images sous Windows (runWindowsMedia) : économie de données par
// le VRAI pont (`nyxdatasaver` de guard_bridge.js) + assets/datasaver/
// datasaver.js, décisions `nyx_core::datasaver` (images refusées, clic qui
// charge CETTE image sans suivre le lien, vidéo sans lecture automatique) ;
// « Vidéo en incrustation » (crates/nyx-win/src/pip.js : vidéo qui joue,
// `disablePictureInPicture` levé seulement sur action explicite) ; sortie du
// plein écran par Échap (`media::EXIT_FULLSCREEN`).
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
const blockedHtml = readFileSync(join(root, 'assets', 'nyxguard', 'blocked.html'), 'utf8').replace('{{TOKENS}}', '');
const datasaverJs = readFileSync(join(root, 'assets', 'datasaver', 'datasaver.js'), 'utf8');
const pipJs = readFileSync(join(root, 'crates', 'nyx-win', 'src', 'pip.js'), 'utf8');
const mediaRs = readFileSync(join(root, 'crates', 'nyx-win', 'src', 'media.rs'), 'utf8');
const EXIT_FULLSCREEN = JSON.parse(mediaRs.match(/pub const EXIT_FULLSCREEN: &str = ("(?:[^"\\]|\\.)*");/)[1]);
// Pont Windows, secrets de test (Nyx les tire au hasard par WebView).
const WIN_IN = 'nyxin0123456789abcdef', WIN_OUT = 'nyxout0123456789abcdef';
const bridgeJs = readFileSync(join(root, 'crates', 'nyx-win', 'src', 'guard_bridge.js'), 'utf8')
  .replace("'__NYX_IN__'", `'${WIN_IN}'`).replace("'__NYX_OUT__'", `'${WIN_OUT}'`);

const MAIN = 'https://stream.nyxtest.example/';
const HTML = (body) => ['text/html', `<!doctype html><meta charset="utf-8"><body>${body}</body>`];
const FIXTURES = {
  'https://stream.nyxtest.example/': ['text/html', read('stream.html')],
  'https://stream.nyxtest.example/episode-43': ['text/html', read('fixtures/episode.html')],
  'https://stream.nyxtest.example/login': HTML('Connexion'),
  'https://stream.nyxtest.example/live.m3u8': ['application/vnd.apple.mpegurl', read('fixtures/live.m3u8')],
  'https://cdn.nyxtest-ads.example/ads.js': ['application/javascript', 'window.canRunAds = true;'],
  'https://imasdk.googleapis.com/js/sdkloader/ima3.js': ['application/javascript', read('fixtures/ima3.js')],
  'https://frames.nyxtest-ads.example/banner.html': ['text/html', read('fixtures/banner.html')],
  'https://widgets.nyxtest-cdn.example/widget.html': ['text/html', read('fixtures/widget.html')],
};
const hostOf = (url) => { try { return new URL(url).hostname; } catch (e) { return ''; } };
// « ad » : régie connue ou inconnue des listes ; « ok » : site ou partenaire.
const kind = (url) => (/nyxtest-(ads|unknown)\.example$/.test(hostOf(url)) ? 'ad' : 'ok');
const fixture = (url) => {
  const clean = url.split('#')[0];
  if (FIXTURES[clean]) return FIXTURES[clean];
  const path = clean.split('?')[0];
  if (FIXTURES[path]) return FIXTURES[path];
  if (/nyxtest-(ads|unknown|partner)\.example$/.test(hostOf(url))) return HTML(kind(url) === 'ad' ? 'PUB' : 'Partenaire');
  return null;
};

// ── Oracle Rust ──────────────────────────────────────────────────────────
function startOracle() {
  const proc = spawn('cargo', ['run', '-q', '-p', 'nyx-ffi', '--example', 'guard_oracle', '--', join(here, 'filters.txt'), 'phishing=' + join(here, 'phishing.txt')], {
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
  const win = mode === 'windows';
  const guarded = mode === 'full' || win;
  const network = mode !== 'none';
  const browser = await chromium.launch({ executablePath: process.env.CHROME_PATH || '/usr/bin/google-chrome' });
  const context = await browser.newContext();
  const page = await context.newPage();
  const m = {
    adRequests: 0, blockedRequests: 0, framePopups: 0,
    popupTried: { ad: 0, ok: 0 }, popupLoaded: { ad: 0, ok: 0 }, synthTried: 0,
    navFollowed: { ad: 0, ok: 0 }, navBlocked: 0, dialogsShown: 0, dialogsMuted: 0,
  };
  // Dernier toucher (HitTestResult d'Android) et dernière tentative de popup.
  const st = { anchor: '', tapAt: 0, popupAt: 0, popupTarget: '' };

  // Canaux du banc → Node par requêtes interceptées (https://*.nyx.invalid,
  // cf. route plus bas) : PAS par exposeBinding / routeWebSocket, dont les
  // réponses sont rejouées dans la page avec un « geste » (activation
  // utilisateur fictive qui fausserait popups et historique).
  //   • harnais (toutes configurations) : lien sous le doigt au toucher ;
  //   • pont `nyxguard` (configuration renforcée), cf. bridge().
  // Serveur WebSocket des sites : pousse une « pub » 400 ms après l'ouverture.
  await context.routeWebSocket(/^wss:\/\//, (ws) => {
    setTimeout(() => { try { ws.send('PUB'); } catch (e) { /* fermé */ } }, 400);
  });
  if (!win) await page.addInitScript(() => {
    if (window.top !== window) return;
    const post = window.fetch.bind(window);
    addEventListener('pointerdown', (e) => {
      if (!e.isTrusted) return;
      const a = e.target && e.target.closest ? e.target.closest('a[href]') : null;
      post('https://harness.nyx.invalid/', { method: 'POST', body: a ? a.href : '' }).catch(() => { });
    }, true);
  });
  // Pont `nyxguard` : addWebMessageListener (origine = cadre émetteur).
  const bridge = async (raw, frameUrl) => {
    const msg = JSON.parse(raw);
    const topUrl = page.mainFrame().url();
    if (msg.t === 'init') return oracle.ask({ op: 'cosmetic', frame: frameUrl, top: topUrl });
    if (msg.t === 'ids') {
      const css = await oracle.ask({ op: 'generic', frame: frameUrl, top: topUrl, msg: raw });
      return css ? JSON.stringify({ t: 'css', css }) : '';
    }
    if (msg.t === 'ws') {
      const block = await oracle.ask({ op: 'ws', url: msg.u, frame: frameUrl, top: topUrl });
      return block ? JSON.stringify({ t: 'ws', id: msg.id }) : '';
    }
    if (msg.t === 'pop') m.framePopups++;
    return '';
  };
  // Pont Windows : message préfixé du secret (sinon ignoré, comme Nyx), cadre
  // = origine donnée par la WebView, réponse adressée à cette origine.
  const winBridge = async (raw, frameUrl) => {
    if (!raw.startsWith(WIN_IN)) return '';
    let origin = 'null';
    try { origin = new URL(frameUrl).origin; } catch (e) { /* about:blank */ }
    if (!/^https?:/.test(origin)) return '';
    const r = await oracle.ask({ op: 'page', frame: origin + '/', top: page.mainFrame().url(), msg: raw.slice(WIN_IN.length) });
    if (r.tap !== null) { st.anchor = r.tap; st.tapAt = Date.now(); }
    if (JSON.parse(raw.slice(WIN_IN.length)).t === 'pop') m.framePopups++;
    return r.reply ? `${WIN_OUT}${origin}\n${r.reply}` : '';
  };

  await context.route('**/*', async (route) => {
    const req = route.request();
    const url = req.url();
    let frame = null;
    try { frame = req.frame(); } catch (e) { /* popup : requête émise avant son cadre */ }
    const p = frame ? frame.page() : null;
    const isMainNav = req.isNavigationRequest() && (!frame || frame === p.mainFrame());
    const top = page.mainFrame().url();
    const h0 = hostOf(url);
    if (h0 === 'harness.nyx.invalid' || h0 === 'bridge.nyx.invalid') {
      const body = req.postData() || '';
      let reply = '';
      if (h0 === 'harness.nyx.invalid') { st.anchor = body; st.tapAt = Date.now(); }
      else {
        const f = new URL(url).searchParams.get('f') || '';
        reply = (await (win ? winBridge(body, f) : bridge(body, f))) || '';
      }
      await route.fulfill({ status: 200, contentType: 'text/plain', headers: { 'Access-Control-Allow-Origin': '*' }, body: reply });
      return;
    }
    if (isMainNav && p !== page) {
      // Nouvelle fenêtre. Android : onCreateWindow (geste exigé) puis
      // popup_allowed sur l'URL résolue et le lien touché.
      m.popupTried[kind(url)]++;
      if (hostOf(url) === 'pu.nyxtest-unknown.example') m.synthTried++;
      st.popupAt = Date.now();
      st.popupTarget = url;
      if (guarded && !(await oracle.ask({ op: 'allowed', url, opener: top, anchor: st.anchor }))) {
        await route.abort('blockedbyclient');
        if (p) await p.close().catch(() => { });
        return;
      }
      m.popupLoaded[kind(url)]++;
    } else if (isMainNav && p === page && url.split('#')[0] !== MAIN && top.startsWith('https://')) {
      // Navigation principale décidée par la page.
      if (hostOf(url) === 'tu.nyxtest-unknown.example') m.synthTried++;
      const gesture = Date.now() - st.tapAt < 1000;
      let verdict = guarded ? await oracle.ask({ op: 'nav', url, from: top, gesture }) : '';
      if (guarded && !verdict && Date.now() - st.popupAt < 1500
          && await oracle.ask({ op: 'tabunder', url, from: top, anchor: st.anchor, popup: st.popupTarget })) {
        verdict = 'tab-under';
      }
      // Android annule la navigation sur place : un 204 laisse de même la
      // page courante en place.
      if (verdict) { m.navBlocked++; await route.fulfill({ status: 204, body: '' }); return; }
      m.navFollowed[kind(url)]++;
      // Le banc continue sur la page : seule la redirection finale est suivie.
      if (!url.startsWith('https://redirect.nyxtest-ads.example/')) { await route.fulfill({ status: 204, body: '' }); return; }
    } else if (!isMainNav && network) {
      const h = req.headers();
      const type = await oracle.ask({ op: 'type', url, accept: h['accept'] || '', dest: h['sec-fetch-dest'] || '' });
      const res = await oracle.ask({ op: 'block', url, src: (frame && frame.url()) || top, type, top });
      if (res !== null) {
        m.blockedRequests++;
        if (res === '') { await route.abort('blockedbyclient'); return; }
        // $redirect : réponse neutre (data:<mime>;base64,…).
        const comma = res.indexOf(',');
        const mime = res.slice(5, comma).split(';')[0];
        await route.fulfill({ status: 200, contentType: mime, body: Buffer.from(res.slice(comma + 1), 'base64') });
        return;
      }
    }
    if (url.includes('nyxtest-ads.example')) m.adRequests++;
    const f = fixture(url);
    if (!f) return route.abort();
    return route.fulfill({ status: 200, contentType: f[0] + '; charset=utf-8', body: f[1] });
  });

  // Dialogues : Android → onJsAlert… → dialog_allowed (compteur par page).
  page.on('dialog', async (d) => {
    const allowed = !guarded || await oracle.ask({ op: 'dialog', kind: d.type(), frame: page.url(), top: page.url(), shown: m.dialogsShown });
    if (allowed) m.dialogsShown++; else m.dialogsMuted++;
    await d.accept().catch(() => { });
  });

  if (win) {
    // `chrome.webview` simulé : postMessage → Nyx (WebMessageReceived, cadre
    // émetteur connu), réponses rejouées en évènement « message ».
    await page.addInitScript(() => {
      const listeners = [];
      const post = window.fetch.bind(window);
      const to = 'https://bridge.nyx.invalid/?f=' + encodeURIComponent(location.href);
      window.chrome = window.chrome || {};
      window.chrome.webview = {
        postMessage(s) {
          post(to, { method: 'POST', body: String(s) }).then((r) => r.text())
            .then((t) => { if (t) listeners.forEach((f) => f({ data: t })); }, () => { });
        },
        addEventListener(t, f) { if (t === 'message') listeners.push(f); },
      };
    });
    await page.addInitScript({ content: bridgeJs });
  } else if (guarded) {
    // Objet `nyxguard` du cadre (messages en attente tant que le canal
    // n'est pas ouvert ; WebSocket natif, pris avant content.js).
    await page.addInitScript(() => {
      const listeners = [];
      const post = window.fetch.bind(window);
      const to = 'https://bridge.nyx.invalid/?f=' + encodeURIComponent(location.href);
      window.nyxguard = {
        postMessage(s) {
          post(to, { method: 'POST', body: s }).then((r) => r.text())
            .then((t) => { if (t) listeners.forEach((f) => f({ data: t })); }, () => { });
        },
        addEventListener(t, f) { if (t === 'message') listeners.push(f); },
      };
    });
  }
  if (guarded) {
    // Amorçage synchrone du cadre principal (scriptlets avant la page ;
    // Windows : script de début de document posé à NavigationStarting).
    const prime = await oracle.ask({ op: 'scriptlets', url: MAIN });
    if (prime) {
      await page.addInitScript({ content: `if (location.hostname === 'stream.nyxtest.example') {\n${prime}\n}` });
    }
    await page.addInitScript({ content: contentJs });
  }

  // Toucher au centre d'un élément (ramené au milieu de l'écran).
  const tap = async (sel, wait = 250) => {
    const h = await page.$(sel);
    await h.evaluate((e) => e.scrollIntoView({ block: 'center' }));
    const b = await h.boundingBox();
    await page.mouse.click(b.x + b.width / 2, b.y + b.height / 2);
    await page.waitForTimeout(wait);
  };

  if (process.env.NYX_DEBUG) page.on('console', (c) => console.log('[page]', c.text()));
  await page.goto(MAIN);
  await page.waitForTimeout(900);
  await page.mouse.click(400, 120); // premier toucher : déclenche le popunder
  await page.waitForTimeout(300);
  await tap('#btn-aclick');
  await tap('#btn-tabunder', 400);
  await tap('#btn-short', 400);
  await tap('#btn-login');
  await tap('#ext');
  await tap('#fc');
  await tap('#cardlink');
  await tap('#btn-clickfix', 50);
  await tap('#btn-copydoc', 50);
  await tap('#btn-nav', 50);
  await tap('#ctl', 50);
  // Fond transparent d'un menu, touché au-dessus de la vidéo : il ferme le menu.
  await page.$eval('#video', (e) => e.scrollIntoView({ block: 'center' }));
  await page.evaluate(() => window.__t.menu());
  await tap('#video', 100);
  // Calque piège posé sur la vidéo par une régie : deux touchers.
  await page.$eval('#video', (e) => e.scrollIntoView({ block: 'center' }));
  await page.evaluate(() => window.__t.playerTrap());
  await tap('#video', 150);
  await tap('#video', 150);
  // Lien invisible plein écran.
  await page.evaluate(() => window.__t.catcher());
  await page.mouse.click(640, 300);
  await page.waitForTimeout(250);
  const traps = await page.evaluate(() => {
    const gone = (el) => !el || getComputedStyle(el).display === 'none';
    const r = { catcher: gone(document.getElementById('catcher')), playertrap: gone(document.getElementById('playertrap')) };
    window.__t.uncatch();
    window.__t.ghost();
    return r;
  });
  await page.waitForTimeout(700);
  const dom = await page.evaluate(() => {
    const visible = (el) => !!el && getComputedStyle(el).display !== 'none' && el.getClientRects().length > 0;
    const ads = ['#top-banner', '.ad-slot:not(.late)', '.ad-slot.late', '[data-ad-unit]', '.overlay-ad', '#sticker', '#sticker2', '#sticker3'];
    const sponsors = [...document.querySelectorAll('.sponsor-box')];
    const R = window.__report;
    return {
      visibleAds: ads.filter((s) => visible(document.querySelector(s))).length + (visible(sponsors[0]) ? 1 : 0) + (visible(window.__shadowAd) ? 1 : 0),
      totalAds: ads.length + 2,
      ghost: !visible(document.getElementById('ghostframe')),
      contentKept: visible(sponsors[1]) && visible(document.querySelector('#player')) && visible(document.querySelector('#sitebar'))
        && visible(document.querySelector('#ctl')) && visible(document.querySelector('#cardlink')) && R.ctlClicks > 0
        && R.menuClosed,
      ...R,
    };
  });
  await page.evaluate(() => window.__t.finale());
  await page.waitForTimeout(1200); // la redirection sans geste part à 300 ms
  dom.finalUrl = page.url();
  await browser.close();
  return { ...m, ...dom, traps: (traps.catcher ? 1 : 0) + (traps.playertrap ? 1 : 0) + (dom.ghost ? 1 : 0) };
}

// ── Pack « sûreté & défense » ─────────────────────────────────────────────
async function runSafety(oracle) {
  const out = { checks: {}, rows: [] };
  const check = (name, ok) => { out.checks[name] = !!ok; };
  // Verdicts Rust (adresse tapée = page pleine ; navigation de la page =
  // fenêtre par-dessus la page, mêmes familles).
  const typed = [
    ['https://phish.nyxtest.example/login', 'phishing'],
    ['https://xn--pypal-4ve.com/', 'lookalike'],
    ['https://paypa1.com/', 'lookalike'],
    ['https://impots.gouv.fr.verif-compte.com/', 'lookalike'],
    ['https://ameli-remboursement.fr/', 'lookalike'],
    ['https://paypal.com/', ''],
    ['https://www.impots.gouv.fr/', ''],
    ['https://xn--socit-esab.fr/', ''],
    ['https://xn--wgv71a119e.jp/', ''],
    ['https://mail.ru/', 'tld'],
    ['https://xn--d1abbgf6aiiy.xn--p1ai/', 'tld'],
    ['http://abc.onion/', 'darkweb'],
    ['https://x.onion.ws/', 'darkweb'],
    ['http://95.213.4.5/', 'ip'],
    ['http://192.168.1.20:8080/', ''],
  ];
  let typedOk = 0;
  for (const [url, want] of typed) {
    const got = await oracle.ask({ op: 'typed', url });
    if (got === want) typedOk++; else console.log(`  verdict inattendu : ${url} → « ${got} » (attendu « ${want} »)`);
  }
  out.rows.push(['Verdicts (hameçonnage, sosies, pays, dark web, IP, légitimes)', `${typedOk} / ${typed.length}`]);
  check('verdicts', typedOk === typed.length);
  const https = [
    ['http://plain.nyxtest.example/a', 'https://plain.nyxtest.example/a'],
    ['http://192.168.1.20:8080/', ''], ['http://nas.local/', ''], ['http://localhost:3000/', ''], ['http://10.0.0.2/', ''],
  ];
  let httpsOk = 0;
  for (const [url, want] of https) if (await oracle.ask({ op: 'https', url }) === want) httpsOk++;
  out.rows.push(['HTTPS d\'abord (public tenté en https, réseau local jamais)', `${httpsOk} / ${https.length}`]);
  check('https', httpsOk === https.length);
  const dl = async (name, mime, url, typedUrl) => {
    const r = await oracle.ask({ op: 'download', name, mime, url, page: 'https://files.nyxtest.example/', typed: typedUrl });
    return r === '' || r === 'block' ? r : JSON.parse(r).level;
  };
  const dls = [
    await dl('app.apk', '', 'https://files.nyxtest.example/app.apk', 'https://files.nyxtest.example/'),
    await dl('app.apk', '', 'https://files.nyxtest.example/app.apk', ''),
    await dl('setup.exe', 'image/png', 'https://files.nyxtest.example/s', 'https://files.nyxtest.example/'),
    await dl('doc.pdf', 'application/pdf', 'https://files.nyxtest.example/doc.pdf', ''),
    await dl('a.zip', 'application/zip', 'https://files.example.ru/a.zip', ''),
  ];
  out.rows.push(['Téléchargements (apk tapé / apk inconnu / exe déguisé / pdf / pays bloqué)', dls.map((x) => x || '—').join(' / ')]);
  check('téléchargements', dls.join(',') === 'warn,danger,danger,,block');

  const browser = await chromium.launch({ executablePath: process.env.CHROME_PATH || '/usr/bin/google-chrome' });
  try {
    // Page d'alerte pleine page : une variante par famille.
    const context = await browser.newContext();
    await context.route('**/*', (route) => {
      const u = route.request().url();
      if (u.startsWith('https://appassets.androidplatform.net/nyxguard/blocked.html')) {
        return route.fulfill({ status: 200, contentType: 'text/html; charset=utf-8', body: blockedHtml });
      }
      return route.fulfill({ status: 204, body: '' });
    });
    const page = await context.newPage();
    const variants = [
      ['https://phish.nyxtest.example/login', 'phishing'], ['https://xn--pypal-4ve.com/', 'lookalike'],
      ['http://plain.nyxtest.example/', 'http'], ['http://95.213.4.5/', 'ip'],
      ['https://mail.ru/', 'tld'], ['http://abc.onion/', 'darkweb'], ['https://evil.nyxtest.example/', 'malware'],
    ];
    const seen = {};
    for (const [url, kind] of variants) {
      const q = await oracle.ask({ op: 'query', url, kind });
      await page.goto('https://appassets.androidplatform.net/nyxguard/blocked.html?' + q);
      seen[kind] = await page.evaluate(() => ({
        title: document.getElementById('title').textContent,
        go: document.getElementById('go') ? document.getElementById('go').textContent : null,
        back: document.getElementById('back').textContent,
        marks: Array.from(document.querySelectorAll('#shown mark')).map((m) => m.textContent).join(''),
        ascii: document.getElementById('ascii').textContent,
        settings: !document.getElementById('settings').hidden,
        focus: document.activeElement && document.activeElement.id,
      }));
    }
    const v = seen;
    const pageOk = v.lookalike.marks === 'а' && v.lookalike.ascii === 'xn--pypal-4ve.com' && v.lookalike.go === 'Continuer quand même'
      && v.phishing.title.startsWith('Faux site bloqué') && v.http.go === 'Continuer en HTTP'
      && v.http.title.startsWith('Ce site ne propose pas de connexion chiffrée')
      && v.tld.go === null && v.tld.settings && v.tld.title.includes('.ru (Russie)')
      && v.darkweb.go === null && !v.darkweb.settings && v.ip.go !== null && v.malware.go !== null
      && Object.values(v).every((x) => x.focus === 'back');
    out.rows.push(['Page d\'alerte : variantes (sosie surligné, http, pays sans recours, dark web…)', pageOk ? '7 / 7' : JSON.stringify(v)]);
    check('page d\'alerte', pageOk);
    await context.close();

    // Anti-empreinte : même page sur deux sites, avec et sans protection.
    const fpPage = read('fixtures/fp.html');
    const measure = async (host, protect) => {
      const ctx = await browser.newContext();
      await ctx.route('**/*', (route) => route.fulfill({ status: 200, contentType: 'text/html; charset=utf-8', body: fpPage }));
      if (protect) await ctx.addInitScript({ content: await oracle.ask({ op: 'fp' }) });
      const p = await ctx.newPage();
      const once = async () => {
        await p.goto(`https://${host}/fp`);
        await p.waitForFunction(() => window.__fp !== null, null, { timeout: 5000 });
        return p.evaluate(() => window.__fp);
      };
      const a = await once();
      const b = await once(); // rechargement : même session, même site
      await ctx.close();
      return { a, b };
    };
    const raw = await measure('fp.nyxtest-a.example', false);
    const rawB = await measure('fp.nyxtest-b.example', false);
    const siteA = await measure('fp.nyxtest-a.example', true);
    const siteB = await measure('fp.nyxtest-b.example', true);
    await oracle.ask({ op: 'setallow', hosts: 'nyxtest-a.example' });
    const allowed = await measure('fp.nyxtest-a.example', true);
    await oracle.ask({ op: 'setallow', hosts: '' });
    const diff = (x, y) => { const a = x.split(','), b = y.split(','); let n = 0; for (let i = 0; i < a.length; i++) if (a[i] !== b[i]) n++; return n; };
    const changed = diff(raw.a.raw, siteA.a.raw);
    const fpOk = {
      'fp : sans protection, identique partout': raw.a.url === rawB.a.url,
      'fp : stable sur un site (2 lectures, rechargement)': siteA.a.same && siteA.a.url === siteA.b.url && siteA.a.data === siteA.b.data && siteA.a.gl === siteA.b.gl,
      'fp : différente d\'un site à l\'autre': siteA.a.url !== siteB.a.url && siteA.a.data !== siteB.a.data && siteA.a.gl !== siteB.a.gl,
      'fp : différente de la vraie empreinte': siteA.a.url !== raw.a.url,
      'fp : bruit minuscule (octets changés)': changed > 0 && changed <= 64,
      'fp : captcha dessiné intact': siteA.a.captchaImg === '300x100' && siteA.a.captchaDark === raw.a.captchaDark,
      'fp : sélection WebGL 1×1 exacte': siteA.a.pick === raw.a.pick && raw.a.pick !== '',
      'fp : matériel arrondi, fonctions natives': [2, 4, 8].includes(siteA.a.cores) && siteA.a.native,
      'fp : coupé sur un site autorisé': allowed.a.url === raw.a.url && allowed.a.data === raw.a.data,
    };
    out.rows.push(['Anti-empreinte : canevas site A / site B / sans protection', `${siteA.a.url} / ${siteB.a.url} / ${raw.a.url}`]);
    out.rows.push(['Anti-empreinte : octets changés / captcha / WebGL 1×1 / cœurs', `${changed} / ${siteA.a.captchaImg} / ${siteA.a.pick} / ${siteA.a.cores} (réel ${raw.a.cores})`]);
    for (const [k, ok] of Object.entries(fpOk)) check(k, ok);
  } finally {
    await browser.close();
  }
  return out;
}

// ── Windows : économie de données, incrustation, plein écran ─────────────
async function runWindowsMedia(oracle) {
  const out = { checks: {}, rows: [] };
  const check = (name, ok) => { out.checks[name] = !!ok; };
  const PAGE = 'https://stream.nyxtest.example/media';
  // PNG 1×1 (une image « chargée » a une largeur naturelle non nulle).
  const PNG = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8DwHwAFBQIAX8jx0gAAAABJRU5ErkJggg==', 'base64');
  const m = { imgBlocked: 0, imgLoaded: 0, followed: 0 };
  const browser = await chromium.launch({ executablePath: process.env.CHROME_PATH || '/usr/bin/google-chrome' });
  try {
    const context = await browser.newContext({ viewport: { width: 900, height: 700 } });
    const page = await context.newPage();
    await oracle.ask({ op: 'dsnew', on: true });
    await context.route('**/*', async (route) => {
      const req = route.request();
      const url = req.url();
      if (hostOf(url) === 'bridge.nyx.invalid') {
        // Pont Windows : préfixe secret + « D » = économie de données.
        const body = req.postData() || '';
        const f = new URL(url).searchParams.get('f') || '';
        let reply = '';
        if (body.startsWith(WIN_IN + 'D')) {
          const r = await oracle.ask({ op: 'dsmsg', msg: body.slice(WIN_IN.length + 1) });
          if (r) reply = `${WIN_OUT}${new URL(f).origin}\nD${r}`;
        }
        return route.fulfill({ status: 200, contentType: 'text/plain', headers: { 'Access-Control-Allow-Origin': '*' }, body: reply });
      }
      if (url === PAGE) return route.fulfill({ status: 200, contentType: 'text/html; charset=utf-8', body: read('fixtures/media.html') });
      if (req.isNavigationRequest()) { m.followed++; return route.fulfill({ status: 204, body: '' }); }
      if (req.resourceType() === 'image') {
        // Filtre WebResourceRequested (contexte IMAGE) → nyx_core::datasaver.
        if (await oracle.ask({ op: 'dsblock', url, image: true })) { m.imgBlocked++; return route.fulfill({ status: 403, body: '' }); }
        m.imgLoaded++;
        return route.fulfill({ status: 200, contentType: 'image/png', body: PNG });
      }
      return route.fulfill({ status: 204, body: '' });
    });
    await page.addInitScript(() => {
      const listeners = [];
      const post = window.fetch.bind(window);
      const to = 'https://bridge.nyx.invalid/?f=' + encodeURIComponent(location.href);
      window.chrome = window.chrome || {};
      window.chrome.webview = {
        postMessage(s) {
          post(to, { method: 'POST', body: String(s) }).then((r) => r.text())
            .then((t) => { if (t) listeners.forEach((f) => f({ data: t })); }, () => { });
        },
        addEventListener(t, f) { if (t === 'message') listeners.push(f); },
      };
    });
    await page.addInitScript({ content: bridgeJs });
    await page.addInitScript({ content: datasaverJs });
    await page.goto(PAGE);
    await page.waitForTimeout(800);
    const before = await page.evaluate(() => {
      const ph = (id) => document.getElementById(id).classList.contains('nyx-ds-ph');
      const a = document.getElementById('auto');
      return { ph1: ph('img1'), ph2: ph('img2'), autoplay: a.autoplay || a.hasAttribute('autoplay'), preload: a.getAttribute('preload'),
        locked: document.getElementById('main').hasAttribute('disablepictureinpicture') };
    });
    check('économie : images remplacées par un cadre', before.ph1 && before.ph2 && m.imgBlocked === 2 && m.imgLoaded === 0);
    check('économie : vidéo sans lecture automatique', !before.autoplay && before.preload === 'none');
    check('incrustation : jamais levée sans action', before.locked);
    await page.click('#img2');
    await page.waitForTimeout(600);
    await page.click('#img1');
    await page.waitForTimeout(600);
    const after = await page.evaluate(() => ({
      w1: document.getElementById('img1').naturalWidth, w2: document.getElementById('img2').naturalWidth, url: location.href,
    }));
    check('économie : le clic charge CETTE image', after.w1 > 0 && after.w2 > 0 && m.imgLoaded === 2);
    check('économie : le clic ne suit pas le lien', m.followed === 0 && after.url === PAGE);
    out.rows.push(['Économie de données : images refusées / chargées au clic / lien suivi', `${m.imgBlocked} / ${m.imgLoaded} / ${m.followed}`]);
    out.rows.push(['Économie de données : lecture automatique retirée (autoplay / preload)', `${!before.autoplay} / ${before.preload}`]);

    // « Vidéo en incrustation » : script exécuté par Nyx dans la page.
    const word = await page.evaluate(pipJs);
    const pip = await page.evaluate(() => ({
      locked: document.getElementById('main').hasAttribute('disablepictureinpicture'),
      enabled: document.pictureInPictureEnabled, armed: !!window.__nyxPipArmed, on: !!document.pictureInPictureElement,
    }));
    check('incrustation : vidéo qui joue choisie, protection levée sur action', word === 'unsupported' || (word === 'asked' && !pip.locked));
    if (word === 'asked' && !pip.on && pip.armed) {
      await page.mouse.click(300, 400);
      await page.waitForTimeout(400);
    }
    const final = await page.evaluate(() => (document.pictureInPictureElement ? document.pictureInPictureElement.id : ''));
    out.rows.push(['Incrustation : résultat / protection levée / armée sur clic / vidéo incrustée', `${word} / ${!pip.locked} / ${pip.armed} / ${final || '—'}`]);
    if (final) check('incrustation : la vidéo qui joue', final === 'main');
    if (final) {
      const again = await page.evaluate(pipJs);
      await page.waitForTimeout(300);
      check('incrustation : seconde action = sortie', again === 'exit' && await page.evaluate(() => !document.pictureInPictureElement));
    }

    // Plein écran : bouton de la page (geste), puis Échap (script de Nyx).
    await page.click('#fs');
    await page.waitForTimeout(400);
    const fsOn = await page.evaluate(() => !!document.fullscreenElement);
    await page.evaluate(EXIT_FULLSCREEN);
    await page.waitForTimeout(400);
    const fsOff = await page.evaluate(() => !document.fullscreenElement);
    check('plein écran : Échap en sort', fsOn && fsOff);
    out.rows.push(['Plein écran HTML : entré / Échap en sort', `${fsOn} / ${fsOff}`]);
  } finally {
    await browser.close();
  }
  return out;
}

const oracle = startOracle();
try {
  const before = await run('none', oracle);
  const legacy = await run('network', oracle);
  const after = await run('full', oracle);
  const windows = await run('windows', oracle);
  const rows = [
    ['Requêtes publicitaires chargées', 'adRequests'],
    ['Requêtes bloquées / substituées (réseau)', 'blockedRequests'],
    ['Fenêtres de pub tentées / chargées', (r) => `${r.popupTried.ad} / ${r.popupLoaded.ad}`],
    ['Clics synthétiques arrivés au navigateur', 'synthTried'],
    ['Navigations vers une pub suivies / bloquées', (r) => `${r.navFollowed.ad} / ${r.navBlocked}`],
    ['window.open d\'iframe', (r) => `${r.frameOpen} (${r.framePopups} neutralisé)`],
    ['Bannières visibles (stickers, srcdoc, ombre fermée)', (r) => `${r.visibleAds} / ${r.totalAds}`],
    ['Pièges à clic neutralisés (lien plein écran, calque sur la vidéo, iframe invisible)', (r) => `${r.traps} / 3`],
    ['Clics captés par le calque piège', 'trapClicks'],
    ['Mur anti-bloqueur (ads.js / appât getComputedStyle)', (r) => `${r.wall} / ${r.wall2}`],
    ['Config popMagic', 'popMagic'],
    ['Historique après 10 pushState sans geste', 'histStuffed'],
    ['Commande ClickFix copiée', 'clickfixCopied'],
    ['Dialogues montrés / tus (boucle de 6)', (r) => `${r.dialogsShown} / ${r.dialogsMuted}`],
    ['Notifications / vibration', (r) => `${r.notif} / ${r.vibrate}`],
    ['Messages WebSocket de la régie', 'wsAd'],
    ['Segments pub HLS (fetch / XHR)', (r) => `${r.m3uFetch} / ${r.m3uXhr}`],
    ['Lecteur IMA', 'ima'],
    ['Légitime : fenêtres ouvertes (connexion, liens touchés, FastClick, carte, contenu HD)', (r) => `${r.popupLoaded.ok} / 5`],
    ['Légitime : destination d\'un raccourcisseur suivie', (r) => String(r.navFollowed.ok > 0)],
    ['Légitime : copie de doc, historique sur geste, WebSocket du site, 2ᵉ toucher vidéo', (r) => `${r.docCopied} / ${r.histAfterNav === r.histStuffed + 1} / ${r.wsChat > 0} / ${r.playerClicks > 0}`],
    ['Contenu légitime intact', 'contentKept'],
    ['URL finale', 'finalUrl'],
  ];
  const cell = (r, k) => String(typeof k === 'function' ? k(r) : r[k]);
  console.log('| Mesure | Sans protection | NyxGuard 0.5 (réseau seul) | NyxGuard renforcé (Android) | NyxGuard renforcé (Windows) |\n|---|---|---|---|---|');
  for (const [label, k] of rows) console.log(`| ${label} | ${cell(before, k)} | ${cell(legacy, k)} | ${cell(after, k)} | ${cell(windows, k)} |`);
  const checks = (a) => ({
    'requêtes pub': a.adRequests === 0,
    'fenêtres de pub': a.popupLoaded.ad === 0,
    'clics synthétiques': a.synthTried === 0,
    'navigations pub': a.navFollowed.ad === 0,
    'bannières': a.visibleAds === 0,
    'pièges à clic': a.traps === 3 && a.trapClicks === 0,
    'anti-bloqueur': !a.wall && !a.wall2 && a.popMagic === 'aborted',
    'iframe window.open': a.frameOpen === 'refused',
    'historique': a.histStuffed === before.histStuffed - 10,
    'ClickFix': a.clickfixCopied === false,
    'dialogues': a.dialogsShown === 3 && a.dialogsMuted === 3,
    'notifications / vibration': a.notif === 'denied' && a.vibrate === 'refused',
    'WebSocket pub': a.wsAd === 0,
    'HLS': a.m3uFetch === 0 && a.m3uXhr === 0,
    'IMA': a.ima === 'content',
    'légitime : fenêtres': a.popupLoaded.ok === 5,
    'légitime : raccourcisseur': a.navFollowed.ok === 1,
    'légitime : copie, historique, WebSocket, vidéo': a.docCopied && a.histAfterNav === a.histStuffed + 1 && a.wsChat > 0 && a.playerClicks > 0,
    'légitime : contenu': a.contentKept,
    'URL finale': a.finalUrl.split('#')[0] === MAIN,
  });
  const safety = await runSafety(oracle);
  const media = await runWindowsMedia(oracle);
  console.log('\n| Sûreté & défense (Android et Windows : mêmes décisions, même page, même script) | Résultat |\n|---|---|');
  for (const [label, value] of safety.rows) console.log(`| ${label} | ${value} |`);
  console.log('\n| Windows : vidéo et images (vrai pont, datasaver.js, pip.js) | Résultat |\n|---|---|');
  for (const [label, value] of media.rows) console.log(`| ${label} | ${value} |`);
  const failed = [['Android', after], ['Windows', windows]].flatMap(([name, r]) =>
    Object.entries(checks(r)).filter(([, ok]) => !ok).map(([k]) => `${name} : ${k}`))
    .concat(Object.entries(safety.checks).filter(([, ok]) => !ok).map(([k]) => `sûreté : ${k}`))
    .concat(Object.entries(media.checks).filter(([, ok]) => !ok).map(([k]) => `Windows : ${k}`));
  console.log(failed.length ? `\nÉCHEC : ${failed.join(', ')}.` : '\nOK : toutes les défenses NyxGuard (et le pack sûreté & défense) ont tenu, rien de légitime n\'a cassé.');
  process.exitCode = failed.length ? 1 : 0;
} finally {
  oracle.stop();
}
