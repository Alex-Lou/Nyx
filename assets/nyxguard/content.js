/*
 * NyxGuard — script de début de document (tous les cadres, monde de la page).
 *
 * Android : injecté par WebViewCompat.addDocumentStartJavaScript ; l'objet
 * `nyxguard` est fourni par WebViewCompat.addWebMessageListener (aucune
 * interface Java exposée). Le moteur (Rust) répond pour l'origine RÉELLE
 * du cadre, fournie par la WebView — jamais pour un hôte déclaré ici.
 *
 * 1. Cadres secondaires : window.open neutralisé (popunders d'iframes pub).
 * 2. Demande {t:'init'} → {css, proc, js, gh} : feuille de style (masquage
 *    cosmétique), filtres procéduraux, scriptlets (si l'amorçage synchrone
 *    du cadre principal ne les a pas déjà exécutés), masquage générique.
 * 3. Masquage générique : classes / ids nouvellement vus envoyés par lots
 *    (MutationObserver, anti-rebond) → règles génériques correspondantes.
 * 4. Anti-stickers (cadre principal) : bandeaux / vignettes de pub collés à
 *    l'écran (position fixed / sticky) que les listes ne connaissent pas,
 *    souvent avec une croix minuscule ou cachée → masqués.
 *
 * Jamais sur les pages internes de Nyx ni hors http(s).
 */
(function () {
  'use strict';
  var loc = window.location;
  if (loc.protocol !== 'https:' && loc.protocol !== 'http:') {
    // about:blank / srcdoc : l'origine est celle du parent, on continue.
    if (!(loc.href === 'about:blank' || loc.href === 'about:srcdoc')) return;
  }
  var host = loc.hostname;
  if (host === 'appassets.androidplatform.net' || host === 'nyx.localhost') return;
  if (window.__nyxGuard) return;
  try { Object.defineProperty(window, '__nyxGuard', { value: true }); } catch (e) { return; }

  var channel = window.nyxguard;
  if (!channel || typeof channel.postMessage !== 'function') return;
  // Références prises avant tout script de la page.
  var post = channel.postMessage.bind(channel);
  var send = function (o) { try { post(JSON.stringify(o)); } catch (e) { } };
  var parse = JSON.parse;
  var setTimeoutRef = window.setTimeout.bind(window);
  var MO = window.MutationObserver;
  var top = false;
  try { top = window.top === window; } catch (e) { top = false; }

  // ── 1. window.open dans les iframes ────────────────────────────────────
  if (!top) {
    var fake = function () { send({ t: 'pop' }); return null; };
    try { Object.defineProperty(window, 'open', { value: fake, configurable: false, writable: false }); }
    catch (e) { window.open = fake; }
  }

  // ── Feuille de style ───────────────────────────────────────────────────
  var sheets = [];
  function addCss(css) {
    if (!css) return;
    try {
      var s = new CSSStyleSheet();
      s.replaceSync(css);
      sheets.push(s);
      document.adoptedStyleSheets = document.adoptedStyleSheets.concat([s]);
      return;
    } catch (e) { }
    // Repli (WebView ancienne) : élément <style>, réinséré s'il est retiré.
    var el = document.createElement('style');
    el.textContent = css;
    var attach = function () {
      var parent = document.head || document.documentElement;
      if (parent && el.parentNode !== parent) parent.appendChild(el);
    };
    attach();
    if (MO) new MO(attach).observe(document, { childList: true, subtree: true });
  }
  // Une page qui réinitialise adoptedStyleSheets ne nous en débarrasse pas.
  function keepSheets() {
    try {
      var cur = document.adoptedStyleSheets;
      var missing = sheets.filter(function (s) { return cur.indexOf(s) < 0; });
      if (missing.length) document.adoptedStyleSheets = cur.concat(missing);
    } catch (e) { }
  }

  // ── Filtres procéduraux ────────────────────────────────────────────────
  function textPattern(arg) {
    var m = /^\/(.+)\/([imsu]*)$/.exec(arg);
    if (m) { try { return new RegExp(m[1], m[2]); } catch (e) { return null; } }
    return { test: function (s) { return s.indexOf(arg) >= 0; } };
  }
  function step(nodes, op) {
    var out = [], i, n, re;
    var arg = op.arg;
    switch (op.type) {
      case 'css-selector':
        if (nodes === null) return Array.prototype.slice.call(document.querySelectorAll(arg));
        var rel = /^\s*([>+~])\s*(.*)$/.exec(arg);
        for (i = 0; i < nodes.length; i++) {
          n = nodes[i];
          if (rel && rel[1] === '+') { var s1 = n.nextElementSibling; if (s1 && s1.matches(rel[2])) out.push(s1); }
          else if (rel && rel[1] === '~') { for (var s2 = n.nextElementSibling; s2; s2 = s2.nextElementSibling) if (s2.matches(rel[2])) out.push(s2); }
          else if (rel || /^\s/.test(arg)) out = out.concat(Array.prototype.slice.call(n.querySelectorAll(':scope ' + arg)));
          else if (n.matches(arg)) out.push(n);
        }
        return out;
      case 'has-text':
        re = textPattern(arg); if (!re) return [];
        return nodes.filter(function (x) { return re.test(x.textContent || ''); });
      case 'min-text-length':
        return nodes.filter(function (x) { return (x.textContent || '').length >= parseInt(arg, 10); });
      case 'upward':
        for (i = 0; i < nodes.length; i++) {
          n = nodes[i];
          if (/^\d+$/.test(arg)) { for (var k = parseInt(arg, 10); k > 0 && n; k--) n = n.parentElement; }
          else n = n.parentElement && n.parentElement.closest(arg);
          if (n && out.indexOf(n) < 0) out.push(n);
        }
        return out;
      case 'matches-path':
        re = textPattern(arg);
        return re && re.test(loc.pathname + loc.search) ? nodes : [];
      case 'matches-attr':
        var ma = /^"?(.+?)"?(?:="?(.*?)"?)?$/.exec(arg); if (!ma) return [];
        var nameRe = textPattern(ma[1]), valRe = ma[2] === undefined ? null : textPattern(ma[2]);
        return nodes.filter(function (x) {
          for (var a = 0; a < x.attributes.length; a++) {
            var at = x.attributes[a];
            if (nameRe.test(at.name) && (!valRe || valRe.test(at.value))) return true;
          }
          return false;
        });
      case 'matches-css': case 'matches-css-before': case 'matches-css-after':
        var mc = /^\s*([\w-]+)\s*:\s*(.+)$/.exec(arg); if (!mc) return [];
        var pseudo = op.type === 'matches-css' ? null : (op.type === 'matches-css-before' ? '::before' : '::after');
        re = textPattern(mc[2].trim());
        return nodes.filter(function (x) { return re && re.test(getComputedStyle(x, pseudo).getPropertyValue(mc[1])); });
      case 'xpath':
        for (i = 0; i < nodes.length; i++) {
          var r = document.evaluate(arg, nodes[i], null, 7, null);
          for (var j = 0; j < r.snapshotLength; j++) out.push(r.snapshotItem(j));
        }
        return out;
      default:
        return [];
    }
  }
  var procedural = [];
  function applyProcedural() {
    for (var p = 0; p < procedural.length; p++) {
      var f = procedural[p];
      var nodes = null;
      try {
        for (var i = 0; i < f.selector.length; i++) {
          if (nodes === null && f.selector[i].type !== 'css-selector') nodes = [document.documentElement];
          nodes = step(nodes, f.selector[i]);
          if (!nodes.length) break;
        }
      } catch (e) { nodes = []; }
      if (!nodes) continue;
      var a = f.action || { type: 'style', arg: 'display: none !important' };
      nodes.forEach(function (el) {
        try {
          if (a.type === 'remove') el.remove();
          else if (a.type === 'remove-attr') el.removeAttribute(a.arg);
          else if (a.type === 'remove-class') el.classList.remove(a.arg);
          else if (a.type === 'style' && el.__nyxStyled !== a.arg) {
            el.style.cssText += ';' + a.arg;
            el.__nyxStyled = a.arg;
          }
        } catch (e) { }
      });
    }
  }

  // ── Masquage générique (classes / ids) ─────────────────────────────────
  var seen = Object.create(null);
  var pendingC = [], pendingI = [];
  var generic = true;
  var flushTimer = 0;
  var MAX_BATCH = 400;
  function note(el) {
    if (!el || el.nodeType !== 1) return;
    var id = el.id;
    if (id && typeof id === 'string' && !seen['#' + id]) { seen['#' + id] = 1; pendingI.push(id); }
    var cl = el.classList;
    if (cl) for (var i = 0; i < cl.length; i++) {
      var c = cl[i];
      if (!seen['.' + c]) { seen['.' + c] = 1; pendingC.push(c); }
    }
  }
  function flush() {
    flushTimer = 0;
    while (pendingC.length || pendingI.length) {
      send({ t: 'ids', c: pendingC.splice(0, MAX_BATCH), i: pendingI.splice(0, MAX_BATCH) });
    }
  }
  function schedule() {
    if (!flushTimer) flushTimer = setTimeoutRef(flush, 120);
  }
  function scanAll(root) {
    note(root);
    var all = root.querySelectorAll ? root.querySelectorAll('[id],[class]') : [];
    for (var i = 0; i < all.length; i++) note(all[i]);
  }

  // ── Observateur commun (anti-rebond) ───────────────────────────────────
  var procTimer = 0;
  function onMutations(records) {
    for (var r = 0; r < records.length; r++) {
      var rec = records[r];
      if (rec.type === 'attributes') { note(rec.target); queueSticky(rec.target); }
      else for (var n = 0; n < rec.addedNodes.length; n++) {
        var node = rec.addedNodes[n];
        if (node.nodeType === 1 && generic) scanAll(node);
        if (node.nodeType === 1) queueSticky(node);
      }
    }
    if (generic && (pendingC.length || pendingI.length)) schedule();
    if (procedural.length && !procTimer) procTimer = setTimeoutRef(function () { procTimer = 0; applyProcedural(); }, 150);
    keepSheets();
  }
  function startDom() {
    if (generic) { scanAll(document.documentElement); flush(); }
    applyProcedural();
    startStickers();
    if (MO) {
      new MO(onMutations).observe(document.documentElement, {
        childList: true, subtree: true, attributes: generic, attributeFilter: ['id', 'class'],
      });
    }
  }

  // ── 4. Anti-stickers ───────────────────────────────────────────────────
  // Un « sticker » = élément collé à l'écran (fixed / sticky), plus petit que
  // la moitié de l'écran, qui porte une pub d'un AUTRE site : iframe de
  // format publicitaire (≤ 420 × 320), ou lien vers un autre site autour
  // d'une image, avec peu de texte. Jamais : le plein écran (lecteur), les
  // champs de saisie, la navigation du site. Coût : quelques
  // getComputedStyle par passe, passes groupées (anti-rebond) et seulement
  // sur les nœuds ajoutés, leurs ancêtres et les enfants directs de <body>.
  function siteOf(h) {
    var p = (h || '').toLowerCase().replace(/\.$/, '').split('.');
    if (p.length <= 2) return p.join('.');
    var sld = p[p.length - 2];
    var n = (sld.length <= 3 && p[p.length - 1].length === 2) ? 3 : 2;  // .co.uk, .com.br…
    return p.slice(-n).join('.');
  }
  var mySite = siteOf(host);
  function foreign(url) {
    if (!url) return false;
    try {
      var u = new URL(url, loc.href);
      if (u.protocol !== 'http:' && u.protocol !== 'https:') return false;
      return siteOf(u.hostname) !== mySite;
    } catch (e) { return false; }
  }
  var hidden = typeof WeakSet === 'function' ? new WeakSet() : null;
  function isPinned(el) {
    var pos = getComputedStyle(el).position;
    return pos === 'fixed' || pos === 'sticky';
  }
  function inFullscreen(el) {
    var fs = document.fullscreenElement || document.webkitFullscreenElement;
    return !!fs && (fs === el || fs.contains(el) || el.contains(fs));
  }
  function adPayload(el) {
    var frames = el.getElementsByTagName('iframe');
    for (var i = 0; i < frames.length; i++) {
      var f = frames[i], r = f.getBoundingClientRect();
      if (r.width < 2 || r.height < 2 || r.width > 420 || r.height > 320) continue;
      var src = f.getAttribute('src') || '';
      if (!src || src === 'about:blank' || foreign(src)) return true;
    }
    if ((el.textContent || '').trim().length > 60) return false;
    var links = el.getElementsByTagName('a');
    for (var j = 0; j < links.length; j++) {
      var a = links[j];
      if (foreign(a.href) && a.querySelector('img,picture,video,canvas,div[style*="background"]')) return true;
    }
    return false;
  }
  function sticker(el) {
    if (!el || el.nodeType !== 1 || el === document.body || el === document.documentElement) return false;
    if (hidden && hidden.has(el)) return false;
    var tag = el.tagName;
    if (tag === 'HEADER' || tag === 'NAV' || tag === 'FOOTER' || tag === 'DIALOG') return false;
    if (!isPinned(el) || inFullscreen(el)) return false;
    var r = el.getBoundingClientRect();
    if (r.width < 2 || r.height < 2) return false;
    if (r.width * r.height > 0.5 * innerWidth * innerHeight) return false;
    if (el.querySelector('input,textarea,select,video,[contenteditable="true"]')) return false;
    return adPayload(el);
  }
  function hideSticker(el) {
    try { el.style.setProperty('display', 'none', 'important'); } catch (e) { }
    if (hidden) hidden.add(el);
    send({ t: 'sticky' });
  }
  var stickyQueue = [];
  var stickyTimer = 0;
  function queueSticky(node) {
    if (!top || node.nodeType !== 1) return;
    stickyQueue.push(node);
    if (!stickyTimer) stickyTimer = setTimeoutRef(scanStickers, 250);
  }
  function scanStickers() {
    stickyTimer = 0;
    var body = document.body;
    if (!body) return;
    var cand = [], i, n;
    for (i = 0; i < body.children.length; i++) {
      n = body.children[i]; cand.push(n);
      for (var k = 0; k < n.children.length && k < 20; k++) cand.push(n.children[k]);
    }
    var q = stickyQueue.splice(0, 200);
    for (i = 0; i < q.length; i++) {
      // Le nœud ajouté et ses ancêtres (le conteneur collé est souvent au-dessus).
      for (n = q[i], k = 0; n && n !== body && k < 6; n = n.parentElement, k++) cand.push(n);
    }
    for (i = 0; i < cand.length; i++) {
      try { if (sticker(cand[i])) hideSticker(cand[i]); } catch (e) { }
    }
  }
  function startStickers() {
    if (!top) return;
    scanStickers();
    // Les stickers arrivent souvent tard (après quelques secondes).
    [1500, 4000, 9000].forEach(function (ms) { setTimeoutRef(scanStickers, ms); });
  }

  // ── Réponses de Nyx ────────────────────────────────────────────────────
  var started = false;
  function runScript(js) {
    if (!js || window.__nyxSl) return;
    try { (0, Function)(js)(); return; } catch (e) { }
    // CSP sans 'unsafe-eval' : essai par élément <script> (peut être refusé).
    try {
      var s = document.createElement('script');
      s.textContent = js;
      (document.head || document.documentElement).appendChild(s);
      s.remove();
    } catch (e) { }
  }
  function onInit(m) {
    if (started || m.off) return;
    started = true;
    runScript(m.js);
    addCss(m.css);
    procedural = Array.isArray(m.proc) ? m.proc : [];
    generic = !m.gh;
    if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', startDom, { once: true });
    else startDom();
  }
  function onMessage(e) {
    var m;
    try { m = parse(e.data); } catch (err) { return; }
    if (!m || typeof m !== 'object') return;
    if (m.t === 'init') onInit(m);
    else if (m.t === 'css') addCss(m.css);
  }
  try { channel.addEventListener('message', onMessage); } catch (e) { channel.onmessage = onMessage; }
  send({ t: 'init' });
})();
