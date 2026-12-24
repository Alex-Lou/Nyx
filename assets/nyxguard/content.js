/*
 * NyxGuard — script de début de document (tous les cadres, monde de la page).
 *
 * Android : injecté par WebViewCompat.addDocumentStartJavaScript ; l'objet
 * `nyxguard` est fourni par WebViewCompat.addWebMessageListener (aucune
 * interface Java exposée). Windows : AddScriptToExecuteOnDocumentCreated,
 * `nyxguard` fourni par un adaptateur au-dessus de `chrome.webview`
 * (crates/nyx-win/src/guard_bridge.js), qui demande aussi le lien touché
 * (`taps`, faute de « HitTest » dans WebView2). Le moteur (Rust) répond
 * pour l'origine RÉELLE du cadre, fournie par la WebView — jamais pour un
 * hôte déclaré ici.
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
 * 5. Défenses en page, actives dès le début du document (coupées si le
 *    site est autorisé) :
 *    • clics synthétiques (`a.click()`, `dispatchEvent`, `form.submit()`)
 *      vers un autre site en nouvelle fenêtre ou par un lien caché :
 *      popunders / tab-unders sans toucher réel → refusés ;
 *    • iframes « vierges » (about:blank) dont la page emprunterait
 *      window.open ou click() intacts → armées à leur tour ;
 *    • pièges à clic : calque invisible (lien vers un autre site, ou calque
 *      vide posé sur le lecteur vidéo) → retiré au premier toucher, le
 *      toucher suivant atteint le vrai contenu ; iframes tierces invisibles
 *      étirées sur la page → masquées ;
 *    • historique bourré (pushState sans geste sur la même page) →
 *      remplacement, le bouton Retour quitte vraiment la page ;
 *    • presse-papiers : commande système (PowerShell, `curl | sh`…)
 *      copiée par script et absente de la page (« ClickFix ») → refusée ;
 *    • notifications (toujours refusées), vibrations (jamais) ;
 *    • racines d'ombre fermées : feuille de masquage adoptée aussi ;
 *    • WebSocket vers une régie connue → fermé (la WebView ne les filtre pas).
 *
 * Coût : aucune boucle d'attente ; observateur unique avec anti-rebond ;
 * files et compteurs bornés ; mesures de style seulement sur les nœuds
 * ajoutés, au toucher, ou lors de quelques passes espacées.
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
  var getStyle = window.getComputedStyle.bind(window);
  var MO = window.MutationObserver;
  var Reflect_ = window.Reflect;
  // Windows seulement (absent du pont Android) : signaler le lien touché.
  var taps = channel.taps === true;
  var stringify = JSON.stringify;
  var top = false;
  try { top = window.top === window; } catch (e) { top = false; }
  // Site autorisé / bouclier coupé (réponse {off:true}) : tout repasse.
  var off = false;

  // Geste en cours (activation transitoire), sinon faux.
  var ua = navigator.userActivation;
  function gesture() { return !!(ua && ua.isActive); }

  // Compte rendu à Nyx (compteurs), borné par sorte et par document.
  var reports = Object.create(null);
  function report(kind) {
    var n = reports[kind] = (reports[kind] || 0) + 1;
    if (n <= 20) send({ t: kind, g: gesture() });
  }

  // ── Sites ──────────────────────────────────────────────────────────────
  function siteOf(h) {
    var p = (h || '').toLowerCase().replace(/\.$/, '').split('.');
    if (p.length <= 2) return p.join('.');
    var sld = p[p.length - 2];
    var n = (sld.length <= 3 && p[p.length - 1].length === 2) ? 3 : 2;  // .co.uk, .com.br…
    return p.slice(-n).join('.');
  }
  var mySite = siteOf(host);
  // URL http(s) d'un autre site que ce cadre.
  function foreign(url) {
    if (!url || typeof url !== 'string') return false;
    try {
      var u = new URL(url, loc.href);
      if (u.protocol !== 'http:' && u.protocol !== 'https:') return false;
      return siteOf(u.hostname) !== mySite;
    } catch (e) { return false; }
  }

  // Remplace une méthode par un Proxy (toString reste « natif »).
  function wrap(obj, name, apply) {
    try {
      var orig = obj[name];
      if (typeof orig !== 'function') return;
      obj[name] = new Proxy(orig, { apply: apply });
    } catch (e) { }
  }

  // ── 1. window.open dans les iframes ────────────────────────────────────
  var fakeOpen = function () { report('pop'); return null; };
  if (!top) {
    try { Object.defineProperty(window, 'open', { value: fakeOpen, configurable: false, writable: false }); }
    catch (e) { window.open = fakeOpen; }
  }

  // ── 5a. Clics et envois de formulaire synthétiques ─────────────────────
  // Popunder / tab-under classiques : un script crée (ou cache) un lien
  // vers une régie et le « clique » lui-même pendant le toucher de
  // l'utilisateur. Un vrai toucher produit un événement de confiance
  // (isTrusted) : jamais concerné.
  function newWindow(t) {
    t = String(t || '').toLowerCase();
    return t !== '' && t !== '_self' && t !== '_top' && t !== '_parent';
  }
  function hrefOf(a) {
    var h = a.href;
    return typeof h === 'string' ? h : (h && h.baseVal) || '';
  }
  function rendered(el) {
    try { return el.isConnected && el.getClientRects().length > 0; } catch (e) { return false; }
  }
  function suspectLink(a) {
    if (off || !foreign(hrefOf(a))) return false;
    return newWindow(a.getAttribute('target')) || !rendered(a);
  }
  function suspectForm(f) {
    if (off || !f || !newWindow(f.getAttribute('target'))) return false;
    return foreign(f.action);
  }
  function linkOf(node) {
    return node && node.closest ? node.closest('a[href],area[href]') : null;
  }
  // Dernier élément réellement touché : une bibliothèque qui relaie le
  // toucher par un clic synthétique (FastClick…) sur CE lien reste libre.
  var lastTouch = null, lastTouchAt = 0;
  function touchedJustNow(el) {
    var t = lastTouch;
    return !!t && Date.now() - lastTouchAt < 1500 && (t === el || (el.contains && el.contains(t)) || (t.contains && t.contains(el)));
  }
  // Lien (ou bouton d'envoi) visé par un clic synthétique : à refuser ?
  function badSyntheticClick(target) {
    var a = linkOf(target);
    if (a) return suspectLink(a) && !touchedJustNow(a);
    var b = target && target.closest ? target.closest('button,input[type=submit],input[type=image]') : null;
    return !!b && !!b.form && suspectForm(b.form);
  }
  // Arme une fenêtre (la nôtre, ou une iframe vierge empruntée par la page).
  function armClicks(w) {
    try {
      var HE = w.HTMLElement && w.HTMLElement.prototype;
      if (HE) wrap(HE, 'click', function (t, self, args) {
        // Lien hors du document (détaché ou caché dans une racine d'ombre) :
        // l'écouteur de capture de la fenêtre ne le voit pas.
        if (self && self.getRootNode && self.getRootNode() !== self.ownerDocument && badSyntheticClick(self)) {
          report('click');
          return undefined;
        }
        return Reflect_.apply(t, self, args);
      });
      var ET = w.EventTarget && w.EventTarget.prototype;
      if (ET) wrap(ET, 'dispatchEvent', function (t, self, args) {
        var ev = args[0];
        if (ev && ev.type === 'click' && self && self.nodeType === 1 &&
            self.getRootNode() !== self.ownerDocument && badSyntheticClick(self)) {
          report('click');
          return true;
        }
        return Reflect_.apply(t, self, args);
      });
      var HF = w.HTMLFormElement && w.HTMLFormElement.prototype;
      if (HF) {
        var formGuard = function (t, self, args) {
          if (suspectForm(self)) { report('click'); return undefined; }
          return Reflect_.apply(t, self, args);
        };
        wrap(HF, 'submit', formGuard);
        wrap(HF, 'requestSubmit', formGuard);
      }
      // Clics synthétiques dans le document : vus en capture, avant tout
      // écouteur de la page.
      w.addEventListener('click', function (e) {
        if (e.isTrusted || !badSyntheticClick(e.target)) return;
        e.preventDefault();
        e.stopImmediatePropagation();
        report('click');
      }, true);
    } catch (e) { }
  }
  armClicks(window);

  // Iframe de même origine sans script NyxGuard (about:blank créée par la
  // page) : window.open / click() intacts y seraient empruntés.
  var armed = typeof WeakSet === 'function' ? new WeakSet() : null;
  function armChild(w) {
    if (!w || !armed || armed.has(w)) return;
    armed.add(w);
    try {
      if (w.__nyxGuard) return;  // NyxGuard y tourne déjà.
      Object.defineProperty(w, '__nyxGuard', { value: true });
    } catch (e) { return; }  // autre origine : pas d'accès, rien à armer
    try { Object.defineProperty(w, 'open', { value: fakeOpen, configurable: false, writable: false }); } catch (e) { }
    armClicks(w);
  }
  function armGetter(proto, prop, toWindow) {
    try {
      var d = Object.getOwnPropertyDescriptor(proto, prop);
      if (!d || !d.get) return;
      Object.defineProperty(proto, prop, {
        configurable: true, enumerable: d.enumerable,
        get: new Proxy(d.get, {
          apply: function (t, self, args) {
            var v = Reflect_.apply(t, self, args);
            if (v && !off) { try { armChild(toWindow(v)); } catch (e) { } }
            return v;
          },
        }),
      });
    } catch (e) { }
  }
  if (window.HTMLIFrameElement) {
    armGetter(HTMLIFrameElement.prototype, 'contentWindow', function (v) { return v; });
    armGetter(HTMLIFrameElement.prototype, 'contentDocument', function (v) { return v.defaultView; });
  }

  // ── 5b. Historique bourré (cadre principal) ────────────────────────────
  // Des entrées ajoutées sans geste, sur la même page, retiennent
  // l'utilisateur (« Retour » ne fait que revenir… sur la même page, ou
  // déclenche une redirection publicitaire). Elles deviennent de simples
  // remplacements ; au-delà de 5 sans geste, toutes.
  if (top && window.History) {
    var replaceState = History.prototype.replaceState;
    var idlePushes = 0;
    var samePage = function (u) {
      if (u === undefined || u === null || u === '') return true;
      try {
        var x = new URL(String(u), loc.href);
        return x.origin === loc.origin && x.pathname === loc.pathname && x.search === loc.search;
      } catch (e) { return false; }
    };
    wrap(History.prototype, 'pushState', function (t, self, args) {
      if (!off && !gesture()) {
        idlePushes++;
        if (samePage(args[2]) || idlePushes > 5) {
          report('hist');
          return Reflect_.apply(replaceState, self, args);
        }
      }
      return Reflect_.apply(t, self, args);
    });
  }

  // ── 5c. Presse-papiers (« ClickFix ») ──────────────────────────────────
  // Une fausse vérification copie une commande système et demande de la
  // coller dans « Exécuter » / un terminal. Refusé seulement si le texte
  // ressemble à une commande d'exécution ET n'est pas affiché dans la page
  // (une documentation qui montre la commande qu'elle copie reste libre).
  var DANGER = /\b(?:powershell|pwsh|mshta|rundll32|regsvr32|certutil|bitsadmin|wscript|cscript|msiexec|conhost|osascript|invoke-(?:webrequest|expression|restmethod)|iex|iwr|frombase64string)\b|\bcmd(?:\.exe)?\s+\/[ck]\b|\b(?:curl|wget)\b[^\n]*\|\s*(?:ba|z)?sh\b|base64\s+(?:-d|--decode)[^\n]*\|\s*(?:ba|z)?sh\b/i;
  function hijack(text) {
    if (off || typeof text !== 'string' || !DANGER.test(text)) return false;
    var shown = '';
    try { shown = (document.body && document.body.innerText) || ''; } catch (e) { }
    var probe = text.trim().replace(/\s+/g, ' ').slice(0, 60);
    return shown.replace(/\s+/g, ' ').indexOf(probe) < 0;
  }
  if (window.Clipboard) {
    wrap(Clipboard.prototype, 'writeText', function (t, self, args) {
      if (hijack(args[0])) { report('clip'); return Promise.resolve(); }
      return Reflect_.apply(t, self, args);
    });
    wrap(Clipboard.prototype, 'write', function (t, self, args) {
      // ClipboardItem : contenu asynchrone, illisible ici ; seul le texte
      // sélectionné peut être vérifié.
      return Reflect_.apply(t, self, args);
    });
  }
  if (window.DataTransfer) {
    wrap(DataTransfer.prototype, 'setData', function (t, self, args) {
      if (/^text/i.test(String(args[0])) && hijack(String(args[1]))) { report('clip'); return undefined; }
      return Reflect_.apply(t, self, args);
    });
  }
  wrap(Document.prototype, 'execCommand', function (t, self, args) {
    var cmd = String(args[0]).toLowerCase();
    if (cmd === 'copy' || cmd === 'cut') {
      var text = '';
      try {
        var el = document.activeElement;
        if (el && (el.tagName === 'TEXTAREA' || el.tagName === 'INPUT') && typeof el.selectionStart === 'number') {
          text = el.value.slice(el.selectionStart, el.selectionEnd);
        } else {
          text = String(window.getSelection());
        }
      } catch (e) { }
      if (hijack(text)) { report('clip'); return false; }
    }
    return Reflect_.apply(t, self, args);
  });

  // ── 5d. Notifications, vibrations ──────────────────────────────────────
  // La WebView n'affiche pas de notifications web : la demande est refusée
  // tout de suite (les pages « Cliquez sur Autoriser » n'obtiennent rien).
  if (window.Notification) {
    try {
      Object.defineProperty(Notification, 'permission', { configurable: true, get: function () { return 'denied'; } });
      Object.defineProperty(Notification, 'requestPermission', {
        configurable: true, writable: true,
        value: function (cb) {
          if (typeof cb === 'function') setTimeoutRef(function () { try { cb('denied'); } catch (e) { } }, 0);
          return Promise.resolve('denied');
        },
      });
    } catch (e) { }
  }
  if (window.PushManager) {
    wrap(PushManager.prototype, 'subscribe', function () {
      return Promise.reject(new DOMException('Notifications indisponibles', 'NotAllowedError'));
    });
  }
  if (typeof navigator.vibrate === 'function') {
    wrap(Navigator.prototype, 'vibrate', function (t, self, args) {
      if (!off) { report('vib'); return false; }
      return Reflect_.apply(t, self, args);
    });
  }

  // ── 5e. WebSocket vers une régie ───────────────────────────────────────
  // La WebView ne présente pas les WebSocket au filtrage réseau : chaque
  // ouverture est soumise à NyxGuard, qui fait fermer celles d'une régie.
  var sockets = new Map();
  var socketId = 0;
  if (window.WebSocket) {
    try {
      window.WebSocket = new Proxy(window.WebSocket, {
        construct: function (T, args, nt) {
          var ws = Reflect_.construct(T, args, nt);
          if (!off) {
            var id = ++socketId;
            sockets.set(id, ws);
            if (sockets.size > 64) sockets.delete(sockets.keys().next().value);
            try { ws.addEventListener('close', function () { sockets.delete(id); }); } catch (e) { }
            send({ t: 'ws', id: id, u: String(ws.url) });
          }
          return ws;
        },
      });
    } catch (e) { }
  }
  function onSocketVerdict(m) {
    var ws = sockets.get(m.id);
    if (!ws) return;
    sockets.delete(m.id);
    try { ws.close(); } catch (e) { }
  }

  // ── Feuille de style ───────────────────────────────────────────────────
  var sheets = [];
  // Racines d'ombre FERMÉES (pubs cachées aux bloqueurs) : nos feuilles y
  // sont adoptées aussi. Les racines ouvertes ne sont pas touchées (coût de
  // style sur les sites à composants), bornées.
  var shadows = [];
  var MAX_SHADOWS = 300;
  function adopt(root, list) {
    try {
      var cur = root.adoptedStyleSheets;
      var missing = list.filter(function (s) { return cur.indexOf(s) < 0; });
      if (missing.length) root.adoptedStyleSheets = cur.concat(missing);
    } catch (e) { }
  }
  if (window.Element && Element.prototype.attachShadow) {
    wrap(Element.prototype, 'attachShadow', function (t, self, args) {
      var root = Reflect_.apply(t, self, args);
      var init = args[0];
      if (!off && init && init.mode === 'closed' && shadows.length < MAX_SHADOWS) {
        shadows.push(root);
        if (sheets.length) adopt(root, sheets);
      }
      return root;
    });
  }
  function addCss(css) {
    if (!css) return;
    try {
      var s = new CSSStyleSheet();
      s.replaceSync(css);
      sheets.push(s);
      document.adoptedStyleSheets = document.adoptedStyleSheets.concat([s]);
      for (var i = 0; i < shadows.length; i++) adopt(shadows[i], [s]);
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
    if (sheets.length) adopt(document, sheets);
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
        return nodes.filter(function (x) { return re && re.test(getStyle(x, pseudo).getPropertyValue(mc[1])); });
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
      if (rec.type === 'attributes') { note(rec.target); queueScan(rec.target); }
      else for (var n = 0; n < rec.addedNodes.length; n++) {
        var node = rec.addedNodes[n];
        if (node.nodeType === 1 && generic) scanAll(node);
        if (node.nodeType === 1) queueScan(node);
      }
    }
    if (generic && (pendingC.length || pendingI.length)) schedule();
    if (procedural.length && !procTimer) procTimer = setTimeoutRef(procPass, 150);
    keepSheets();
  }
  // Règles procédurales : pas pendant le défilement (cf. lastMove).
  function procPass() {
    procTimer = 0;
    if (Date.now() - lastMove < 450) { procTimer = setTimeoutRef(procPass, 500); return; }
    applyProcedural();
  }
  function startDom() {
    if (generic) { scanAll(document.documentElement); flush(); }
    applyProcedural();
    startScans();
    if (MO) {
      new MO(onMutations).observe(document.documentElement, {
        childList: true, subtree: true, attributes: generic, attributeFilter: ['id', 'class'],
      });
    }
  }

  // ── Mesures communes ───────────────────────────────────────────────────
  var hidden = typeof WeakSet === 'function' ? new WeakSet() : null;
  function hide(el, kind) {
    try {
      el.style.setProperty('display', 'none', 'important');
      el.style.setProperty('pointer-events', 'none', 'important');
    } catch (e) { }
    if (hidden) hidden.add(el);
    report(kind);
  }
  function isPinned(el) {
    var pos = getStyle(el).position;
    return pos === 'fixed' || pos === 'sticky';
  }
  function inFullscreen(el) {
    var fs = document.fullscreenElement || document.webkitFullscreenElement;
    return !!fs && (fs === el || fs.contains(el) || el.contains(fs));
  }
  // Cadre « pub » : autre site, ou contenu fabriqué sur place (srcdoc,
  // blob:, data:, about:blank) — les régies s'en servent pour échapper au
  // filtrage par adresse.
  function adFrame(f) {
    var src = f.getAttribute('src') || '';
    return !src || src === 'about:blank' || f.hasAttribute('srcdoc') || /^\s*(?:blob|data):/i.test(src) || foreign(src);
  }
  function viewportArea() { return Math.max(1, innerWidth * innerHeight); }

  // ── 4. Anti-stickers ───────────────────────────────────────────────────
  // Un « sticker » = élément collé à l'écran (fixed / sticky), plus petit que
  // la moitié de l'écran, qui porte une pub d'un AUTRE site : iframe de
  // format publicitaire (≤ 420 × 320), ou lien vers un autre site autour
  // d'une image, avec peu de texte. Jamais : le plein écran (lecteur), les
  // champs de saisie, la navigation du site. Coût : quelques
  // getComputedStyle par passe, passes groupées (anti-rebond) et seulement
  // sur les nœuds ajoutés, leurs ancêtres et les enfants directs de <body>.
  function adPayload(el) {
    var frames = el.getElementsByTagName('iframe');
    for (var i = 0; i < frames.length; i++) {
      var f = frames[i], r = f.getBoundingClientRect();
      if (r.width < 2 || r.height < 2 || r.width > 420 || r.height > 320) continue;
      if (adFrame(f)) return true;
    }
    if ((el.textContent || '').trim().length > 60) return false;
    var links = el.getElementsByTagName('a');
    for (var j = 0; j < links.length; j++) {
      var a = links[j];
      if (foreign(hrefOf(a)) && a.querySelector('img,picture,video,canvas,div[style*="background"]')) return true;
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
    if (r.width * r.height > 0.5 * viewportArea()) return false;
    if (el.querySelector('input,textarea,select,video,[contenteditable="true"]')) return false;
    return adPayload(el);
  }

  // ── 5f. Pièges à clic ──────────────────────────────────────────────────
  // Calque invisible posé sur la page ou le lecteur : le toucher de
  // l'utilisateur part vers une régie au lieu de lancer la vidéo.
  // Opacité effective (élément et ancêtres proches).
  function opacityOf(el) {
    var o = 1;
    for (var k = 0; el && el.nodeType === 1 && k < 8; el = el.parentElement, k++) {
      o *= parseFloat(getStyle(el).opacity) || 0;
      if (o <= 0.05) break;
    }
    return o;
  }
  // Rien de visible : ni texte, ni média, ni fond, ni bordure.
  function looksEmpty(el) {
    if ((el.textContent || '').trim()) return false;
    if (el.querySelector('img,picture,video,canvas,svg,iframe,embed,object,input,button,select,textarea')) return false;
    var s = getStyle(el);
    if (s.backgroundImage && s.backgroundImage !== 'none') return false;
    var bg = s.backgroundColor;
    if (bg && bg !== 'transparent' && !/rgba\([^)]*,\s*0(?:\.0+)?\)$/.test(bg)) return false;
    return !(parseFloat(s.borderTopWidth) > 0 && s.borderTopStyle !== 'none');
  }
  function invisible(el) { return opacityOf(el) <= 0.1 || looksEmpty(el); }
  // Le média (vidéo / iframe de lecteur) que le calque recouvre au point
  // touché, s'il n'en fait pas partie : les calques de contrôle d'un vrai
  // lecteur vivent dans la boîte du lecteur (premier ancêtre commun à peine
  // plus grand que la vidéo) — jamais concernés ; un calque de régie est
  // posé bien plus haut (body, enveloppe de page).
  function coveredMedia(el, x, y, playerToo) {
    var stack;
    try { stack = document.elementsFromPoint(x, y); } catch (e) { return null; }
    for (var i = 0; i < stack.length && i < 12; i++) {
      var m = stack[i];
      if (m === el || el.contains(m)) continue;
      if (m.tagName !== 'VIDEO' && m.tagName !== 'IFRAME') continue;
      if (!playerToo) {
        var box = el.parentElement;
        while (box && !box.contains(m)) box = box.parentElement;
        if (!box) return null;
        var b = box.getBoundingClientRect(), q = m.getBoundingClientRect();
        if (box !== document.body && box !== document.documentElement && b.width * b.height <= 2.5 * q.width * q.height) return null;
      }
      return m;
    }
    return null;
  }
  function trap(el, x, y) {
    if (!el || el.nodeType !== 1 || el === document.body || el === document.documentElement) return false;
    if (hidden && hidden.has(el)) return false;
    if (el.closest('[role=dialog],[aria-modal=true],dialog') || inFullscreen(el)) return false;
    var r = el.getBoundingClientRect();
    if (r.width < 100 || r.height < 60) return false;
    var area = r.width * r.height / viewportArea();
    var a = el.tagName === 'A' || el.tagName === 'AREA' ? el : null;
    if (a) {
      // Lien invisible vers un autre site : piège s'il couvre l'écran
      // (calque fixe) ou un lecteur — pas un lien-carte d'un agrégateur.
      if (!foreign(hrefOf(a)) || !invisible(el)) return false;
      var fixed = false;
      for (var p = el, k = 0; p && p.nodeType === 1 && k < 4 && !fixed; p = p.parentElement, k++) fixed = getStyle(p).position === 'fixed';
      return (fixed && area >= 0.5) || coversMedia(r, coveredMedia(el, x, y, true));
    }
    // Calque vide (écouteur de clic posé par la régie) taillé sur le
    // lecteur. Un fond transparent plein écran (fermeture d'un menu au
    // toucher extérieur) n'est jamais concerné.
    var pos = getStyle(el).position;
    if (pos !== 'fixed' && pos !== 'absolute') return false;
    return looksEmpty(el) && coversMedia(r, coveredMedia(el, x, y, false), 2.5);
  }
  // Le calque recouvre l'essentiel (≥ 60 %) du lecteur, sans le dépasser
  // de plus de `maxRatio` fois sa surface (si donné).
  function coversMedia(r, m, maxRatio) {
    if (!m) return false;
    var q = m.getBoundingClientRect();
    var media = q.width * q.height;
    if (maxRatio && r.width * r.height > maxRatio * media) return false;
    var w = Math.min(r.right, q.right) - Math.max(r.left, q.left);
    var h = Math.min(r.bottom, q.bottom) - Math.max(r.top, q.top);
    return w > 0 && h > 0 && w * h >= 0.6 * media;
  }
  // Windows : lien réellement touché (`""` hors lien ou piège retiré),
  // l'équivalent du HitTest d'Android pour popup_allowed / tab_under.
  function tellTap(el) {
    if (!taps) return;
    var a = '';
    try { var l = el ? linkOf(el) : null; if (l) a = hrefOf(l); } catch (err) { }
    try { post(stringify({ t: 'tap', a: a })); } catch (err) { }
  }
  function onTap(e) {
    if (!e.isTrusted) return;
    lastTouch = e.target;
    lastTouchAt = Date.now();
    if (off) { tellTap(e.target); return; }
    var x = e.clientX, y = e.clientY;
    for (var el = e.target, k = 0; el && el.nodeType === 1 && k < 4; el = el.parentElement, k++) {
      var hit = false;
      try { hit = trap(el, x, y); } catch (err) { }
      if (hit) {
        // Retiré avant le relâcher : le clic ne part pas vers la régie, le
        // toucher suivant atteint le vrai contenu.
        hide(el, 'catcher');
        e.stopImmediatePropagation();
        tellTap(null);
        return;
      }
    }
    tellTap(e.target);
  }
  window.addEventListener('pointerdown', onTap, true);
  // Iframe d'un autre site, invisible et étirée sur la page : ses touchers
  // ne remontent jamais jusqu'ici, elle est masquée dès qu'elle est vue.
  function trapFrame(f) {
    if (f.tagName !== 'IFRAME' || (hidden && hidden.has(f)) || !adFrame(f)) return false;
    var r = f.getBoundingClientRect();
    if (r.width * r.height < 0.15 * viewportArea()) return false;
    return opacityOf(f) <= 0.1;
  }

  // ── Passes de contrôle (stickers, iframes pièges) ──────────────────────
  var scanQueue = [];
  var scanTimer = 0;
  var MAX_QUEUE = 200;
  // Défilement fluide : aucune mesure (getComputedStyle, positions) pendant
  // qu'on fait défiler ou qu'on touche la page ; la passe attend un court
  // calme. Le grand balayage des enfants de <body> n'a lieu qu'aux passes
  // complètes (chargement, rattrapages minutés), jamais à chaque mutation.
  var lastMove = 0, fullPass = false;
  function moved() { lastMove = Date.now(); }
  try {
    addEventListener('scroll', moved, { passive: true, capture: true });
    addEventListener('touchmove', moved, { passive: true, capture: true });
    addEventListener('wheel', moved, { passive: true, capture: true });
  } catch (e) { }
  function queueScan(node) {
    if (off || node.nodeType !== 1) return;
    if (node === document.documentElement) fullPass = true;
    else if (scanQueue.length >= MAX_QUEUE) return;
    else scanQueue.push(node);
    if (!scanTimer) scanTimer = setTimeoutRef(runScan, 250);
  }
  function runScan() {
    scanTimer = 0;
    var body = document.body;
    if (!body || off) { scanQueue.length = 0; fullPass = false; return; }
    if (Date.now() - lastMove < 450) { scanTimer = setTimeoutRef(runScan, 500); return; }
    var full = fullPass;
    fullPass = false;
    var q = scanQueue.splice(0, MAX_QUEUE);
    if (full) q.push(document.documentElement);
    var i, k, n;
    // Iframes ajoutées (au plus quelques-unes par nœud).
    for (i = 0; i < q.length; i++) {
      n = q[i];
      var frames = n.tagName === 'IFRAME' ? [n] : (n.getElementsByTagName ? n.getElementsByTagName('iframe') : []);
      for (k = 0; k < frames.length && k < 8; k++) {
        try { if (trapFrame(frames[k])) hide(frames[k], 'catcher'); } catch (e) { }
      }
    }
    if (!top) return;
    var cand = [];
    if (full) for (i = 0; i < body.children.length; i++) {
      n = body.children[i]; cand.push(n);
      for (k = 0; k < n.children.length && k < 20; k++) cand.push(n.children[k]);
    }
    for (i = 0; i < q.length; i++) {
      // Le nœud ajouté et ses ancêtres (le conteneur collé est souvent au-dessus).
      for (n = q[i], k = 0; n && n !== body && k < 6; n = n.parentElement, k++) cand.push(n);
    }
    for (i = 0; i < cand.length; i++) {
      try { if (sticker(cand[i])) hide(cand[i], 'sticky'); } catch (e) { }
    }
  }
  function startScans() {
    queueScan(document.documentElement);
    // Les stickers arrivent souvent tard (après quelques secondes).
    [1500, 4000, 9000].forEach(function (ms) { setTimeoutRef(function () { queueScan(document.documentElement); }, ms); });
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
    if (started) return;
    started = true;
    if (m.off) {
      off = true;
      sockets.clear();
      return;
    }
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
    else if (m.t === 'ws') onSocketVerdict(m);
  }
  try { channel.addEventListener('message', onMessage); } catch (e) { channel.onmessage = onMessage; }
  send({ t: 'init' });
})();
