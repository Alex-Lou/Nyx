/*
 * NyxGuard (extension) — fenêtres surgissantes. Monde de la page, début du
 * document, tous les cadres ; enregistré seulement si l'option « Bloquer
 * les fenêtres surgissantes » est cochée, jamais sur un site en pause.
 * Repris de assets/nyxguard/content.js (Nyx), parties 1 et 5a, plus la
 * décision de popup_allowed / tab_under que Nyx prend en Rust.
 *
 * • window.open dans une iframe : refusé (popunders des cadres de pub).
 * • window.open du cadre principal : permis vers le même site, ou vers le
 *   site du lien réellement touché, ou depuis un vrai bouton (partage,
 *   connexion, paiement) ; refusé sans geste, ou quand le toucher visait
 *   une zone quelconque de la page ou un lien vers un autre site (popunder
 *   accroché au premier clic).
 * • Clics synthétiques (`a.click()`, `dispatchEvent`, `form.submit()`) vers
 *   un autre site en nouvelle fenêtre ou par un lien caché : refusés, sauf
 *   relais d'un vrai toucher sur ce même lien (FastClick).
 * • Iframes « vierges » de même origine empruntées par la page : armées.
 * • Onglet-piège (tab-under) : juste après une fenêtre ouverte vers CE
 *   site, la page part d'elle-même vers un autre site que celui du lien
 *   touché → navigation annulée (API Navigation, Chromium).
 *
 * Rapports : événement `nyxguard-report` (lu par le script isolé, compteurs).
 */
(function () {
  'use strict';
  if (window.__nyxGuardPop) return;
  try { Object.defineProperty(window, '__nyxGuardPop', { value: true }); } catch (e) { return; }
  const loc = window.location;
  const Reflect_ = window.Reflect;
  const dispatch = EventTarget.prototype.dispatchEvent;
  const CE = window.CustomEvent;
  let top = false;
  try { top = window.top === window; } catch (e) { top = false; }

  const reports = Object.create(null);
  function report(kind) {
    const n = reports[kind] = (reports[kind] || 0) + 1;
    if (n > 20) return;
    try { Reflect_.apply(dispatch, window, [new CE('nyxguard-report', { detail: kind })]); } catch (e) { }
  }

  const ua = navigator.userActivation;
  function gesture() { return !!(ua && ua.isActive); }

  function siteOf(h) {
    const p = (h || '').toLowerCase().replace(/\.$/, '').split('.');
    if (p.length <= 2) return p.join('.');
    const sld = p[p.length - 2];
    const n = (sld.length <= 3 && p[p.length - 1].length === 2) ? 3 : 2;
    return p.slice(-n).join('.');
  }
  const mySite = siteOf(loc.hostname);
  function parse(url) {
    try { return new URL(url, loc.href); } catch (e) { return null; }
  }
  function web(u) { return !!u && (u.protocol === 'http:' || u.protocol === 'https:'); }
  function foreign(url) {
    const u = parse(url);
    return web(u) && siteOf(u.hostname) !== mySite;
  }
  function wrap(obj, name, apply) {
    try {
      const orig = obj[name];
      if (typeof orig !== 'function') return;
      obj[name] = new Proxy(orig, { apply });
    } catch (e) { }
  }

  // Dernier élément réellement touché (souris, doigt, clavier).
  let lastTouch = null, lastTouchAt = 0;
  function remember(e) { if (e.isTrusted) { lastTouch = e.target; lastTouchAt = Date.now(); } }
  window.addEventListener('pointerdown', remember, true);
  window.addEventListener('keydown', (e) => { if (e.key === 'Enter' || e.key === ' ') remember(e); }, true);
  function touched() { return Date.now() - lastTouchAt < 1500 ? lastTouch : null; }
  function touchedJustNow(el) {
    const t = touched();
    return !!t && (t === el || (el.contains && el.contains(t)) || (t.contains && t.contains(el)));
  }

  function hrefOf(a) {
    const h = a.href;
    return typeof h === 'string' ? h : (h && h.baseVal) || '';
  }
  function linkOf(node) {
    return node && node.closest ? node.closest('a[href],area[href]') : null;
  }
  // Lien qui ne mène nulle part (`#`, `javascript:`) : un bouton déguisé.
  function fakeLink(a) {
    const u = parse(hrefOf(a));
    if (!u) return true;
    if (u.protocol === 'javascript:') return true;
    return u.origin === loc.origin && u.pathname === loc.pathname && u.search === loc.search;
  }
  function interactive(el) {
    if (!el || !el.closest) return false;
    if (el.closest('button,input[type=button],input[type=submit],input[type=image],select,summary,label,[role=button],[role=menuitem],[role=link],[onclick]')) return true;
    try {
      for (let p = el, k = 0; p && p.nodeType === 1 && k < 3; p = p.parentElement, k++) {
        if (getComputedStyle(p).cursor === 'pointer') return true;
      }
    } catch (e) { }
    return false;
  }

  // ── window.open ─────────────────────────────────────────────────────────
  const fakeOpen = function () { report('pop'); return null; };
  let openedAt = 0, openedUrl = null;
  function refuseOpen(url) {
    if (!gesture()) return true;
    const u = parse(url || 'about:blank');
    const t = touched();
    if (!u) return false;
    const blank = u.protocol === 'about:' || u.href === 'about:blank';
    if (!blank && !web(u)) return false;
    if (!blank && siteOf(u.hostname) === mySite) return false;
    if (!t) return false; // geste sans toucher connu (raccourci) : bénéfice du doute
    const a = linkOf(t);
    if (a && !fakeLink(a)) {
      // Le lien navigue déjà : une seconde fenêtre vers un autre site que
      // le sien est un popunder accroché au clic.
      const la = parse(hrefOf(a));
      return blank || !web(la) || siteOf(la.hostname) !== siteOf(u.hostname);
    }
    if (a || interactive(t)) return false;
    return true;
  }
  if (!top) {
    try { Object.defineProperty(window, 'open', { value: fakeOpen, configurable: false, writable: false }); }
    catch (e) { window.open = fakeOpen; }
  } else {
    wrap(window, 'open', function (t, self, args) {
      const url = args[0] === undefined || args[0] === null ? '' : String(args[0]);
      if (refuseOpen(url)) { report('pop'); return null; }
      openedAt = Date.now();
      openedUrl = url;
      return Reflect_.apply(t, self, args);
    });
  }

  // ── Clics et envois de formulaire synthétiques ──────────────────────────
  function newWindow(t) {
    t = String(t || '').toLowerCase();
    return t !== '' && t !== '_self' && t !== '_top' && t !== '_parent';
  }
  function rendered(el) {
    try { return el.isConnected && el.getClientRects().length > 0; } catch (e) { return false; }
  }
  function suspectLink(a) {
    if (!foreign(hrefOf(a))) return false;
    return newWindow(a.getAttribute('target')) || !rendered(a);
  }
  function suspectForm(f) {
    if (!f || !newWindow(f.getAttribute('target'))) return false;
    return foreign(f.action);
  }
  function badSyntheticClick(target) {
    const a = linkOf(target);
    if (a) return suspectLink(a) && !touchedJustNow(a);
    const b = target && target.closest ? target.closest('button,input[type=submit],input[type=image]') : null;
    return !!b && !!b.form && suspectForm(b.form);
  }
  function armClicks(w) {
    try {
      const HE = w.HTMLElement && w.HTMLElement.prototype;
      if (HE) wrap(HE, 'click', function (t, self, args) {
        // Lien hors du document (détaché ou dans une racine d'ombre) : la
        // capture de la fenêtre ne le voit pas.
        if (self && self.getRootNode && self.getRootNode() !== self.ownerDocument && badSyntheticClick(self)) {
          report('click');
          return undefined;
        }
        return Reflect_.apply(t, self, args);
      });
      const ET = w.EventTarget && w.EventTarget.prototype;
      if (ET) wrap(ET, 'dispatchEvent', function (t, self, args) {
        const ev = args[0];
        if (ev && ev.type === 'click' && self && self.nodeType === 1 &&
            self.getRootNode() !== self.ownerDocument && badSyntheticClick(self)) {
          report('click');
          return true;
        }
        return Reflect_.apply(t, self, args);
      });
      const HF = w.HTMLFormElement && w.HTMLFormElement.prototype;
      if (HF) {
        const formGuard = function (t, self, args) {
          if (suspectForm(self)) { report('click'); return undefined; }
          return Reflect_.apply(t, self, args);
        };
        wrap(HF, 'submit', formGuard);
        wrap(HF, 'requestSubmit', formGuard);
      }
      w.addEventListener('click', function (e) {
        if (e.isTrusted || !badSyntheticClick(e.target)) return;
        e.preventDefault();
        e.stopImmediatePropagation();
        report('click');
      }, true);
    } catch (e) { }
  }
  armClicks(window);

  // Iframe de même origine sans NyxGuard (about:blank créée par la page).
  const armed = new WeakSet();
  function armChild(w) {
    if (!w || armed.has(w)) return;
    armed.add(w);
    try {
      if (w.__nyxGuardPop) return;
      Object.defineProperty(w, '__nyxGuardPop', { value: true });
    } catch (e) { return; }
    try { Object.defineProperty(w, 'open', { value: fakeOpen, configurable: false, writable: false }); } catch (e) { }
    armClicks(w);
  }
  function armGetter(proto, prop, toWindow) {
    try {
      const d = Object.getOwnPropertyDescriptor(proto, prop);
      if (!d || !d.get) return;
      Object.defineProperty(proto, prop, {
        configurable: true, enumerable: d.enumerable,
        get: new Proxy(d.get, {
          apply(t, self, args) {
            const v = Reflect_.apply(t, self, args);
            if (v) { try { armChild(toWindow(v)); } catch (e) { } }
            return v;
          },
        }),
      });
    } catch (e) { }
  }
  if (window.HTMLIFrameElement) {
    armGetter(HTMLIFrameElement.prototype, 'contentWindow', (v) => v);
    armGetter(HTMLIFrameElement.prototype, 'contentDocument', (v) => v.defaultView);
  }

  // ── Onglet-piège (tab-under) ────────────────────────────────────────────
  // Comme Nyx : seulement quand la fenêtre visait CE site (la suite du
  // contenu s'y ouvre) — jamais quand elle visait un autre site
  // (raccourcisseur, repli de paiement).
  const nav = window.navigation;
  if (top && nav && typeof nav.addEventListener === 'function') {
    nav.addEventListener('navigate', function (e) {
      if (!e.cancelable || e.hashChange || e.downloadRequest || Date.now() - openedAt > 1500) return;
      const dest = e.destination && e.destination.url;
      if (!foreign(dest) || openedUrl === null || foreign(openedUrl || loc.href)) return;
      const t = touched();
      const a = t && linkOf(t);
      const d = parse(dest);
      if (a && !fakeLink(a)) {
        const la = parse(hrefOf(a));
        if (la && d && siteOf(la.hostname) === siteOf(d.hostname)) return;
      }
      e.preventDefault();
      report('tab');
    });
  }
})();
