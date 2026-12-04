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
  const failed = [['Android', after], ['Windows', windows]].flatMap(([name, r]) =>
    Object.entries(checks(r)).filter(([, ok]) => !ok).map(([k]) => `${name} : ${k}`));
  console.log(failed.length ? `\nÉCHEC : ${failed.join(', ')}.` : '\nOK : toutes les défenses NyxGuard ont tenu, rien de légitime n\'a cassé.');
  process.exitCode = failed.length ? 1 : 0;
} finally {
  oracle.stop();
}
