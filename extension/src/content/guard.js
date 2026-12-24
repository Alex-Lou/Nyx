/*
 * NyxGuard (extension) — parades de Nyx dans le monde de la page (début du
 * document, tous les cadres ; jeu « Nyx » actif, site pas en pause).
 * Reprises de assets/nyxguard/content.js, parties 5b et 5c :
 *
 * • Historique bourré (cadre principal) : `pushState` sans geste vers la
 *   même page → `replaceState` ; au-delà de 5 sans geste, tous. Le bouton
 *   Retour quitte vraiment la page.
 * • Presse-papiers (« ClickFix ») : une commande système (PowerShell,
 *   `mshta`, `curl … | sh`…) copiée par script ET absente du texte affiché
 *   est refusée ; une documentation qui montre la commande qu'elle copie
 *   reste libre.
 *
 * Les notifications et vibrations, que Nyx refuse dans sa WebView, restent
 * ici au navigateur (qui sait déjà demander la permission).
 */
(function () {
  'use strict';
  if (window.__nyxGuardPage) return;
  try { Object.defineProperty(window, '__nyxGuardPage', { value: true }); } catch (e) { return; }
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
  function wrap(obj, name, apply) {
    try {
      const orig = obj[name];
      if (typeof orig !== 'function') return;
      obj[name] = new Proxy(orig, { apply });
    } catch (e) { }
  }

  // ── Historique bourré ───────────────────────────────────────────────────
  if (top && window.History) {
    const replaceState = History.prototype.replaceState;
    let idlePushes = 0;
    const samePage = function (u) {
      if (u === undefined || u === null || u === '') return true;
      try {
        const x = new URL(String(u), loc.href);
        return x.origin === loc.origin && x.pathname === loc.pathname && x.search === loc.search;
      } catch (e) { return false; }
    };
    wrap(History.prototype, 'pushState', function (t, self, args) {
      if (!gesture()) {
        idlePushes++;
        if (samePage(args[2]) || idlePushes > 5) {
          report('hist');
          return Reflect_.apply(replaceState, self, args);
        }
      }
      return Reflect_.apply(t, self, args);
    });
  }

  // ── Presse-papiers (ClickFix) ───────────────────────────────────────────
  const DANGER = /\b(?:powershell|pwsh|mshta|rundll32|regsvr32|certutil|bitsadmin|wscript|cscript|msiexec|conhost|osascript|invoke-(?:webrequest|expression|restmethod)|iex|iwr|frombase64string)\b|\bcmd(?:\.exe)?\s+\/[ck]\b|\b(?:curl|wget)\b[^\n]*\|\s*(?:ba|z)?sh\b|base64\s+(?:-d|--decode)[^\n]*\|\s*(?:ba|z)?sh\b/i;
  function hijack(text) {
    if (typeof text !== 'string' || !DANGER.test(text)) return false;
    let shown = '';
    try { shown = (document.body && document.body.innerText) || ''; } catch (e) { }
    const probe = text.trim().replace(/\s+/g, ' ').slice(0, 60);
    return shown.replace(/\s+/g, ' ').indexOf(probe) < 0;
  }
  if (window.Clipboard) {
    wrap(Clipboard.prototype, 'writeText', function (t, self, args) {
      if (hijack(args[0])) { report('clip'); return Promise.resolve(); }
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
    const cmd = String(args[0]).toLowerCase();
    if (cmd === 'copy' || cmd === 'cut') {
      let text = '';
      try {
        const el = document.activeElement;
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
})();
