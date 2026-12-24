/*
 * NyxGuard (extension) — script de contenu, monde isolé, début du document,
 * tous les cadres. Repris de assets/nyxguard/content.js (Nyx), adapté à une
 * extension : le pont `nyxguard` devient chrome.runtime ; la feuille de
 * masquage est injectée par l'arrière-plan (scripting.insertCSS, origine
 * « user » : ni CSP ni page ne peuvent la retirer).
 *
 * 1. {t:'init'} → l'arrière-plan pose la feuille du site (+ génériques
 *    complexes) et rend les filtres procéduraux ; `off` = site en pause.
 * 2. Masquage générique : classes / ids nouvellement vus envoyés par lots
 *    (MutationObserver, anti-rebond) → règles correspondantes injectées.
 * 3. Filtres procéduraux (`:has-text`, `:upward`, `:xpath`…, actions).
 * 4. Anti-stickers (cadre principal) : bandeaux / vignettes de pub collés
 *    à l'écran que les listes ne connaissent pas.
 * 5. Pièges à clic : calque invisible (lien vers un autre site, calque vide
 *    sur le lecteur) retiré au premier toucher ; iframes tierces
 *    invisibles étirées sur la page masquées.
 * 6. Bandeaux de cookies (option) : masqués, jamais acceptés ; le
 *    défilement bloqué par le bandeau est rétabli.
 *
 * Sobriété (comme Nyx) : aucune mesure de style ni de position pendant
 * qu'on fait défiler ou qu'on touche la page — les passes attendent un
 * court calme ; observateur unique avec anti-rebond ; files bornées.
 */
(function () {
  'use strict';
  if (window.__nyxGuardIsolated) return;
  window.__nyxGuardIsolated = true;
  const loc = window.location;
  if (loc.protocol !== 'https:' && loc.protocol !== 'http:') return;

  const getStyle = window.getComputedStyle.bind(window);
  const MO = window.MutationObserver;
  let top = false;
  try { top = window.top === window; } catch (e) { top = false; }
  let off = true;          // jusqu'à la réponse de l'arrière-plan
  let nyx = false;         // parades de Nyx (stickers, pièges)
  let cookies = false;     // bandeaux de cookies

  function send(m) {
    try { return chrome.runtime.sendMessage(m).catch(() => null); } catch (e) { return Promise.resolve(null); }
  }

  // Compte rendu (compteurs), borné par sorte et par document.
  const reports = Object.create(null);
  function report(kind) {
    const n = reports[kind] = (reports[kind] || 0) + 1;
    if (n <= 20) send({ t: 'count', k: kind });
  }
  // Rapports des scripts du monde de la page (fenêtres, clics synthétiques,
  // historique, presse-papiers). Une page peut en fabriquer : seuls les
  // compteurs en sont faussés, et bornés.
  const PAGE_KINDS = { pop: 1, click: 1, tab: 1, hist: 1, clip: 1 };
  window.addEventListener('nyxguard-report', (e) => {
    const k = typeof e.detail === 'string' ? e.detail : '';
    if (PAGE_KINDS[k]) report(k);
  }, true);

  // ── Sites ──────────────────────────────────────────────────────────────
  function siteOf(h) {
    const p = (h || '').toLowerCase().replace(/\.$/, '').split('.');
    if (p.length <= 2) return p.join('.');
    const sld = p[p.length - 2];
    const n = (sld.length <= 3 && p[p.length - 1].length === 2) ? 3 : 2;
    return p.slice(-n).join('.');
  }
  const mySite = siteOf(loc.hostname);
  function foreign(url) {
    if (!url || typeof url !== 'string') return false;
    try {
      const u = new URL(url, loc.href);
      if (u.protocol !== 'http:' && u.protocol !== 'https:') return false;
      return siteOf(u.hostname) !== mySite;
    } catch (e) { return false; }
  }
  function hrefOf(a) {
    const h = a.href;
    return typeof h === 'string' ? h : (h && h.baseVal) || '';
  }

  // ── Filtres procéduraux ────────────────────────────────────────────────
  function textPattern(arg) {
    const m = /^\/(.+)\/([imsu]*)$/.exec(arg);
    if (m) { try { return new RegExp(m[1], m[2]); } catch (e) { return null; } }
    return { test: (s) => s.indexOf(arg) >= 0 };
  }
  function step(nodes, op) {
    let out = [], i, n, re;
    const arg = op.arg;
    switch (op.type) {
      case 'css-selector': {
        if (nodes === null) return Array.prototype.slice.call(document.querySelectorAll(arg));
        const rel = /^\s*([>+~])\s*(.*)$/.exec(arg);
        for (i = 0; i < nodes.length; i++) {
          n = nodes[i];
          if (rel && rel[1] === '+') { const s1 = n.nextElementSibling; if (s1 && s1.matches(rel[2])) out.push(s1); }
          else if (rel && rel[1] === '~') { for (let s2 = n.nextElementSibling; s2; s2 = s2.nextElementSibling) if (s2.matches(rel[2])) out.push(s2); }
          else if (rel || /^\s/.test(arg)) out = out.concat(Array.prototype.slice.call(n.querySelectorAll(':scope ' + arg)));
          else if (n.matches(arg)) out.push(n);
        }
        return out;
      }
      case 'has-text':
        re = textPattern(arg); if (!re) return [];
        return nodes.filter((x) => re.test(x.textContent || ''));
      case 'min-text-length':
        return nodes.filter((x) => (x.textContent || '').length >= parseInt(arg, 10));
      case 'upward':
        for (i = 0; i < nodes.length; i++) {
          n = nodes[i];
          if (/^\d+$/.test(arg)) { for (let k = parseInt(arg, 10); k > 0 && n; k--) n = n.parentElement; }
          else n = n.parentElement && n.parentElement.closest(arg);
          if (n && out.indexOf(n) < 0) out.push(n);
        }
        return out;
      case 'matches-path':
        re = textPattern(arg);
        return re && re.test(loc.pathname + loc.search) ? nodes : [];
      case 'matches-attr': {
        const ma = /^"?(.+?)"?(?:="?(.*?)"?)?$/.exec(arg); if (!ma) return [];
        const nameRe = textPattern(ma[1]), valRe = ma[2] === undefined ? null : textPattern(ma[2]);
        if (!nameRe) return [];
        return nodes.filter((x) => {
          for (let a = 0; a < x.attributes.length; a++) {
            const at = x.attributes[a];
            if (nameRe.test(at.name) && (!valRe || valRe.test(at.value))) return true;
          }
          return false;
        });
      }
      case 'matches-css': case 'matches-css-before': case 'matches-css-after': {
        const mc = /^\s*([\w-]+)\s*:\s*(.+)$/.exec(arg); if (!mc) return [];
        const pseudo = op.type === 'matches-css' ? null : (op.type === 'matches-css-before' ? '::before' : '::after');
        re = textPattern(mc[2].trim());
        return nodes.filter((x) => re && re.test(getStyle(x, pseudo).getPropertyValue(mc[1])));
      }
      case 'has':
        // Sous-sélecteur procédural évalué depuis chaque nœud.
        return nodes.filter((x) => inner(arg, x).length > 0);
      case 'xpath':
        for (i = 0; i < nodes.length; i++) {
          const r = document.evaluate(arg, nodes[i], null, 7, null);
          for (let j = 0; j < r.snapshotLength; j++) out.push(r.snapshotItem(j));
        }
        return out;
      default:
        return [];
    }
  }
  function inner(steps, root) {
    let nodes = [root];
    for (let i = 0; i < steps.length && nodes.length; i++) {
      const st = steps[i];
      if (i === 0 && st.type === 'css-selector') {
        nodes = Array.prototype.slice.call(root.querySelectorAll(':scope ' + st.arg));
        continue;
      }
      nodes = step(nodes, st);
    }
    return nodes;
  }
  let procedural = [];
  function applyProcedural() {
    for (const f of procedural) {
      let nodes = null;
      try {
        for (let i = 0; i < f.selector.length; i++) {
          if (nodes === null && f.selector[i].type !== 'css-selector') nodes = [document.documentElement];
          nodes = step(nodes, f.selector[i]);
          if (!nodes.length) break;
        }
      } catch (e) { nodes = []; }
      if (!nodes) continue;
      const a = f.action || { type: 'style', arg: 'display: none !important' };
      for (const el of nodes) {
        try {
          if (a.type === 'remove') el.remove();
          else if (a.type === 'remove-attr') el.removeAttribute(a.arg);
          else if (a.type === 'remove-class') el.classList.remove(a.arg);
          else if (a.type === 'style' && el.__nyxStyled !== a.arg) {
            el.style.cssText += ';' + a.arg;
            el.__nyxStyled = a.arg;
          }
        } catch (e) { }
      }
    }
  }

  // ── Masquage générique (classes / ids) ─────────────────────────────────
  const seen = Object.create(null);
  const pendingC = [], pendingI = [];
  let generic = true;
  let flushTimer = 0;
  const MAX_BATCH = 400;
  function note(el) {
    if (!el || el.nodeType !== 1) return;
    const id = el.id;
    if (id && typeof id === 'string' && !seen['#' + id]) { seen['#' + id] = 1; pendingI.push(id); }
    const cl = el.classList;
    if (cl) for (let i = 0; i < cl.length; i++) {
      const c = cl[i];
      if (!seen['.' + c]) { seen['.' + c] = 1; pendingC.push(c); }
    }
  }
  function flush() {
    flushTimer = 0;
    while (pendingC.length || pendingI.length) {
      send({ t: 'ids', c: pendingC.splice(0, MAX_BATCH), i: pendingI.splice(0, MAX_BATCH) });
    }
  }
  function schedule() { if (!flushTimer) flushTimer = setTimeout(flush, 120); }
  function scanAll(root) {
    note(root);
    const all = root.querySelectorAll ? root.querySelectorAll('[id],[class]') : [];
    for (let i = 0; i < all.length; i++) note(all[i]);
  }

  // ── Observateur commun (anti-rebond) ───────────────────────────────────
  let procTimer = 0;
  function onMutations(records) {
    for (const rec of records) {
      if (rec.type === 'attributes') { note(rec.target); queueScan(rec.target); }
      else for (const node of rec.addedNodes) {
        if (node.nodeType === 1 && generic) scanAll(node);
        if (node.nodeType === 1) queueScan(node);
      }
    }
    if (generic && (pendingC.length || pendingI.length)) schedule();
    if (procedural.length && !procTimer) procTimer = setTimeout(procPass, 150);
  }
  // Règles procédurales : pas pendant le défilement (cf. lastMove).
  function procPass() {
    procTimer = 0;
    if (Date.now() - lastMove < 450) { procTimer = setTimeout(procPass, 500); return; }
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
  const hidden = new WeakSet();
  function hide(el, kind) {
    try {
      el.style.setProperty('display', 'none', 'important');
      el.style.setProperty('pointer-events', 'none', 'important');
    } catch (e) { }
    hidden.add(el);
    report(kind);
  }
  function isPinned(el) {
    const pos = getStyle(el).position;
    return pos === 'fixed' || pos === 'sticky';
  }
  function inFullscreen(el) {
    const fs = document.fullscreenElement || document.webkitFullscreenElement;
    return !!fs && (fs === el || fs.contains(el) || el.contains(fs));
  }
  function adFrame(f) {
    const src = f.getAttribute('src') || '';
    return !src || src === 'about:blank' || f.hasAttribute('srcdoc') || /^\s*(?:blob|data):/i.test(src) || foreign(src);
  }
  function viewportArea() { return Math.max(1, innerWidth * innerHeight); }

  // ── 4. Anti-stickers ───────────────────────────────────────────────────
  // Élément collé à l'écran (fixed / sticky), plus petit que la moitié de
  // l'écran, qui porte une pub d'un AUTRE site : iframe de format
  // publicitaire (≤ 420 × 320), ou lien vers un autre site autour d'une
  // image, avec peu de texte. Jamais : le plein écran, les champs de saisie,
  // la navigation du site.
  function adPayload(el) {
    const frames = el.getElementsByTagName('iframe');
    for (let i = 0; i < frames.length; i++) {
      const f = frames[i], r = f.getBoundingClientRect();
      if (r.width < 2 || r.height < 2 || r.width > 420 || r.height > 320) continue;
      if (adFrame(f)) return true;
    }
    if ((el.textContent || '').trim().length > 60) return false;
    const links = el.getElementsByTagName('a');
    for (let j = 0; j < links.length; j++) {
      const a = links[j];
      if (foreign(hrefOf(a)) && a.querySelector('img,picture,video,canvas,div[style*="background"]')) return true;
    }
    return false;
  }
  function sticker(el) {
    if (!el || el.nodeType !== 1 || el === document.body || el === document.documentElement) return false;
    if (hidden.has(el)) return false;
    const tag = el.tagName;
    if (tag === 'HEADER' || tag === 'NAV' || tag === 'FOOTER' || tag === 'DIALOG') return false;
    if (!isPinned(el) || inFullscreen(el)) return false;
    const r = el.getBoundingClientRect();
    if (r.width < 2 || r.height < 2) return false;
    if (r.width * r.height > 0.5 * viewportArea()) return false;
    if (el.querySelector('input,textarea,select,video,[contenteditable="true"]')) return false;
    return adPayload(el);
  }

  // ── 5. Pièges à clic ───────────────────────────────────────────────────
  function opacityOf(el) {
    let o = 1;
    for (let k = 0; el && el.nodeType === 1 && k < 8; el = el.parentElement, k++) {
      o *= parseFloat(getStyle(el).opacity) || 0;
      if (o <= 0.05) break;
    }
    return o;
  }
  function looksEmpty(el) {
    if ((el.textContent || '').trim()) return false;
    if (el.querySelector('img,picture,video,canvas,svg,iframe,embed,object,input,button,select,textarea')) return false;
    const s = getStyle(el);
    if (s.backgroundImage && s.backgroundImage !== 'none') return false;
    const bg = s.backgroundColor;
    if (bg && bg !== 'transparent' && !/rgba\([^)]*,\s*0(?:\.0+)?\)$/.test(bg)) return false;
    return !(parseFloat(s.borderTopWidth) > 0 && s.borderTopStyle !== 'none');
  }
  function invisible(el) { return opacityOf(el) <= 0.1 || looksEmpty(el); }
  // Le média que le calque recouvre au point touché, s'il n'en fait pas
  // partie : les calques d'un vrai lecteur vivent dans la boîte du lecteur
  // (jamais concernés) ; un calque de régie est posé bien plus haut.
  function coveredMedia(el, x, y, playerToo) {
    let stack;
    try { stack = document.elementsFromPoint(x, y); } catch (e) { return null; }
    for (let i = 0; i < stack.length && i < 12; i++) {
      const m = stack[i];
      if (m === el || el.contains(m)) continue;
      if (m.tagName !== 'VIDEO' && m.tagName !== 'IFRAME') continue;
      if (!playerToo) {
        let box = el.parentElement;
        while (box && !box.contains(m)) box = box.parentElement;
        if (!box) return null;
        const b = box.getBoundingClientRect(), q = m.getBoundingClientRect();
        if (box !== document.body && box !== document.documentElement && b.width * b.height <= 2.5 * q.width * q.height) return null;
      }
      return m;
    }
    return null;
  }
  function coversMedia(r, m, maxRatio) {
    if (!m) return false;
    const q = m.getBoundingClientRect();
    const media = q.width * q.height;
    if (maxRatio && r.width * r.height > maxRatio * media) return false;
    const w = Math.min(r.right, q.right) - Math.max(r.left, q.left);
    const h = Math.min(r.bottom, q.bottom) - Math.max(r.top, q.top);
    return w > 0 && h > 0 && w * h >= 0.6 * media;
  }
  function trap(el, x, y) {
    if (!el || el.nodeType !== 1 || el === document.body || el === document.documentElement) return false;
    if (hidden.has(el)) return false;
    if (el.closest('[role=dialog],[aria-modal=true],dialog') || inFullscreen(el)) return false;
    const r = el.getBoundingClientRect();
    if (r.width < 100 || r.height < 60) return false;
    const area = r.width * r.height / viewportArea();
    const a = el.tagName === 'A' || el.tagName === 'AREA' ? el : null;
    if (a) {
      // Lien invisible vers un autre site : piège s'il couvre l'écran
      // (calque fixe) ou un lecteur — pas un lien-carte d'un agrégateur.
      if (!foreign(hrefOf(a)) || !invisible(el)) return false;
      let fixed = false;
      for (let p = el, k = 0; p && p.nodeType === 1 && k < 4 && !fixed; p = p.parentElement, k++) fixed = getStyle(p).position === 'fixed';
      return (fixed && area >= 0.5) || coversMedia(r, coveredMedia(el, x, y, true));
    }
    const pos = getStyle(el).position;
    if (pos !== 'fixed' && pos !== 'absolute') return false;
    return looksEmpty(el) && coversMedia(r, coveredMedia(el, x, y, false), 2.5);
  }
  function onTap(e) {
    if (!e.isTrusted || off || !nyx) return;
    const x = e.clientX, y = e.clientY;
    for (let el = e.target, k = 0; el && el.nodeType === 1 && k < 4; el = el.parentElement, k++) {
      let hit = false;
      try { hit = trap(el, x, y); } catch (err) { }
      if (hit) {
        // Retiré avant le relâcher : le clic ne part pas vers la régie, le
        // toucher suivant atteint le vrai contenu.
        hide(el, 'catcher');
        e.stopImmediatePropagation();
        return;
      }
    }
  }
  window.addEventListener('pointerdown', onTap, true);
  function trapFrame(f) {
    if (f.tagName !== 'IFRAME' || hidden.has(f) || !adFrame(f)) return false;
    const r = f.getBoundingClientRect();
    if (r.width * r.height < 0.15 * viewportArea()) return false;
    return opacityOf(f) <= 0.1;
  }

  // ── 6. Bandeaux de cookies ─────────────────────────────────────────────
  // Conteneur collé à l'écran (ou calque couvrant), qui parle de cookies /
  // consentement ET propose de choisir (accepter, refuser, paramétrer).
  // Masqué : aucun bouton n'est jamais cliqué, aucun consentement donné.
  const COOKIE_WORDS = /\b(cookies?|consent(?:ement)?|gdpr|rgpd|traceurs|datenschutz|privacy|vie priv[ée]e|confidentialit[ée])\b/i;
  const COOKIE_ACTIONS = /(accept|agree|allow|autoris|refus|reject|deny|continuer sans|j'accepte|tout accepter|param[ée]tr|personnalis|manage|pr[ée]f[ée]rences|settings|einstellungen|zustimmen|akzeptieren|ablehnen|got it|compris|ok\b)/i;
  const CMP = '#onetrust-consent-sdk,#didomi-host,#CybotCookiebotDialog,.qc-cmp2-container,#usercentrics-root,#tarteaucitronRoot,#axeptio_overlay,.fc-consent-root,#cmplz-cookiebanner-container,#cookie-law-info-bar,.cky-consent-container,#truste-consent-track,[id^="sp_message_container_"],#iubenda-cs-banner,#cookiescript_injected';
  let unlocked = false;
  function cookieBanner(el) {
    if (!el || el.nodeType !== 1 || el === document.body || el === document.documentElement || hidden.has(el)) return false;
    if (inFullscreen(el)) return false;
    const pos = getStyle(el).position;
    if (pos !== 'fixed' && pos !== 'sticky') return false;
    const r = el.getBoundingClientRect();
    if (r.width < 120 || r.height < 30) return false;
    const text = (el.textContent || '').trim();
    if (text.length < 20 || text.length > 4000) return false;
    if (!COOKIE_WORDS.test(text) || !COOKIE_ACTIONS.test(text)) return false;
    if (!el.querySelector('button,a,[role=button],input[type=button],input[type=submit]')) return false;
    // Jamais un formulaire de connexion ou un lecteur.
    return !el.querySelector('input[type=password],textarea,video');
  }
  // Défilement bloqué par un bandeau masqué : rétabli (une fois).
  function unlockScroll() {
    if (unlocked) return;
    const de = document.documentElement, b = document.body;
    const locked = (x) => x && /hidden|clip/.test(getStyle(x).overflowY);
    if (!locked(de) && !locked(b)) return;
    unlocked = true;
    for (const x of [de, b]) {
      if (!x) continue;
      x.style.setProperty('overflow', 'auto', 'important');
      if (getStyle(x).position === 'fixed') x.style.setProperty('position', 'static', 'important');
    }
  }
  function cmpHidden() {
    const list = document.querySelectorAll(CMP);
    for (let i = 0; i < list.length; i++) if (getStyle(list[i]).display === 'none') return true;
    return false;
  }

  // ── Passes de contrôle (stickers, iframes pièges, cookies) ─────────────
  const scanQueue = [];
  let scanTimer = 0;
  const MAX_QUEUE = 200;
  // Défilement fluide : aucune mesure pendant qu'on fait défiler ou qu'on
  // touche la page ; la passe attend un court calme. Le grand balayage des
  // enfants de <body> n'a lieu qu'aux passes complètes.
  let lastMove = 0, fullPass = false;
  function moved() { lastMove = Date.now(); }
  addEventListener('scroll', moved, { passive: true, capture: true });
  addEventListener('touchmove', moved, { passive: true, capture: true });
  addEventListener('wheel', moved, { passive: true, capture: true });
  function queueScan(node) {
    if (off || node.nodeType !== 1 || (!nyx && !cookies)) return;
    if (node === document.documentElement) fullPass = true;
    else if (scanQueue.length >= MAX_QUEUE) return;
    else scanQueue.push(node);
    if (!scanTimer) scanTimer = setTimeout(runScan, 250);
  }
  function runScan() {
    scanTimer = 0;
    const body = document.body;
    if (!body || off) { scanQueue.length = 0; fullPass = false; return; }
    if (Date.now() - lastMove < 450) { scanTimer = setTimeout(runScan, 500); return; }
    const full = fullPass;
    fullPass = false;
    const q = scanQueue.splice(0, MAX_QUEUE);
    if (full) q.push(document.documentElement);
    let i, k, n;
    if (nyx) {
      for (i = 0; i < q.length; i++) {
        n = q[i];
        const frames = n.tagName === 'IFRAME' ? [n] : (n.getElementsByTagName ? n.getElementsByTagName('iframe') : []);
        for (k = 0; k < frames.length && k < 8; k++) {
          try { if (trapFrame(frames[k])) hide(frames[k], 'catcher'); } catch (e) { }
        }
      }
    }
    if (!top) return;
    const cand = [];
    if (full) for (i = 0; i < body.children.length; i++) {
      n = body.children[i]; cand.push(n);
      for (k = 0; k < n.children.length && k < 20; k++) cand.push(n.children[k]);
    }
    for (i = 0; i < q.length; i++) {
      for (n = q[i], k = 0; n && n !== body && k < 6; n = n.parentElement, k++) cand.push(n);
    }
    let cookieHit = false;
    for (i = 0; i < cand.length; i++) {
      try {
        if (nyx && sticker(cand[i])) hide(cand[i], 'sticky');
        else if (cookies && cookieBanner(cand[i])) { hide(cand[i], 'cookie'); cookieHit = true; }
      } catch (e) { }
    }
    if (cookies && (cookieHit || (full && cmpHidden()))) { try { unlockScroll(); } catch (e) { } }
  }
  function startScans() {
    queueScan(document.documentElement);
    // Stickers et bandeaux arrivent souvent tard.
    [1500, 4000, 9000].forEach((ms) => setTimeout(() => queueScan(document.documentElement), ms));
  }

  // ── Démarrage ──────────────────────────────────────────────────────────
  send({ t: 'init', top, origin: performance.timeOrigin }).then((r) => {
    if (!r || r.off || r.error) { off = true; return; }
    off = false;
    nyx = !!r.nyx;
    cookies = !!r.cookies;
    procedural = Array.isArray(r.proc) ? r.proc : [];
    generic = !r.gh;
    if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', startDom, { once: true });
    else startDom();
  });
})();
