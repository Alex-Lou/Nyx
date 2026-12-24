/*
 * NyxGuard (extension) — réglages et aides communes : arrière-plan,
 * fenêtre (popup) et page Réglages. Rien ici ne touche au réseau.
 */
(function (root) {
  'use strict';

  // Jeux de règles réglables (le jeu « base », exceptions des listes, est
  // toujours actif). `trackers`, `cookies` : aussi dans les options rapides.
  const CATEGORIES = ['ads', 'trackers', 'annoyances', 'cookies', 'nyx'];

  const DEFAULTS = Object.freeze({
    v: 1,
    rulesets: Object.freeze({ ads: true, trackers: true, annoyances: false, cookies: true, nyx: true }),
    popups: true,
    paused: Object.freeze([]),
    custom: '',
    autoUpdate: true,
  });

  const MAX_PAUSED = 2000;
  const MAX_CUSTOM = 64 * 1024;

  function hostOf(url) {
    try {
      const u = new URL(url);
      return u.protocol === 'http:' || u.protocol === 'https:' ? u.hostname.toLowerCase() : '';
    } catch (e) { return ''; }
  }

  // Domaine affiché et mis en pause : l'hôte sans « www. ».
  function siteOf(host) {
    return String(host || '').toLowerCase().replace(/\.$/, '').replace(/^www\d?\./, '');
  }

  // Saisie libre (adresse, domaine) → domaine ASCII, ou ''.
  function normalizeDomain(input) {
    let s = String(input || '').trim().toLowerCase();
    if (!s) return '';
    if (!/^[a-z]+:\/\//.test(s)) s = 'http://' + s;
    let h = '';
    try { h = new URL(s).hostname; } catch (e) { return ''; }
    h = siteOf(h);
    return /^[a-z0-9_](?:[a-z0-9_-]*[a-z0-9_])?(?:\.[a-z0-9_](?:[a-z0-9_-]*[a-z0-9_])?)+$/.test(h) || /^\d+\.\d+\.\d+\.\d+$/.test(h) ? h : '';
  }

  function isPaused(host, paused) {
    host = String(host || '').toLowerCase();
    for (const d of paused || []) if (host === d || host.endsWith('.' + d)) return true;
    return false;
  }

  // Réglages lus (stockage, import) → réglages sûrs et complets.
  function sanitizeSettings(raw) {
    const s = raw && typeof raw === 'object' ? raw : {};
    const out = { v: 1, rulesets: {}, popups: DEFAULTS.popups, paused: [], custom: '', autoUpdate: DEFAULTS.autoUpdate };
    const rs = s.rulesets && typeof s.rulesets === 'object' ? s.rulesets : {};
    for (const c of CATEGORIES) out.rulesets[c] = typeof rs[c] === 'boolean' ? rs[c] : DEFAULTS.rulesets[c];
    if (typeof s.popups === 'boolean') out.popups = s.popups;
    if (typeof s.autoUpdate === 'boolean') out.autoUpdate = s.autoUpdate;
    if (Array.isArray(s.paused)) {
      const set = new Set();
      for (const d of s.paused) { const n = normalizeDomain(d); if (n) set.add(n); if (set.size >= MAX_PAUSED) break; }
      out.paused = Array.from(set).sort();
    }
    if (typeof s.custom === 'string') out.custom = s.custom.slice(0, MAX_CUSTOM);
    return out;
  }

  // Import d'un fichier de réglages : refuse ce qui n'en est pas un.
  function parseImport(text) {
    let o;
    try { o = JSON.parse(text); } catch (e) { throw new Error('json'); }
    if (!o || typeof o !== 'object' || o.app !== 'nyxguard' || !o.settings || typeof o.settings !== 'object') throw new Error('format');
    return sanitizeSettings(o.settings);
  }

  function exportSettings(settings, version) {
    return JSON.stringify({ app: 'nyxguard', version: version || '', exported: new Date().toISOString(), settings: sanitizeSettings(settings) }, null, 2);
  }

  // ── Interface ───────────────────────────────────────────────────────────
  const i18n = root.chrome && root.chrome.i18n;
  function t(key, subs) {
    const m = i18n ? i18n.getMessage(key, subs) : '';
    return m || key;
  }
  function lang() {
    try { return i18n.getUILanguage(); } catch (e) { return 'fr'; }
  }
  function num(n) {
    try { return new Intl.NumberFormat(lang()).format(n); } catch (e) { return String(n); }
  }
  // data-i18n (texte), data-i18n-aria, data-i18n-title, data-i18n-ph.
  function applyI18n(doc) {
    doc.documentElement.lang = lang().split('-')[0] === 'fr' ? 'fr' : 'en';
    doc.querySelectorAll('[data-i18n]').forEach((el) => { el.textContent = t(el.dataset.i18n); });
    doc.querySelectorAll('[data-i18n-aria]').forEach((el) => el.setAttribute('aria-label', t(el.dataset.i18nAria)));
    doc.querySelectorAll('[data-i18n-title]').forEach((el) => el.setAttribute('title', t(el.dataset.i18nTitle)));
    doc.querySelectorAll('[data-i18n-ph]').forEach((el) => el.setAttribute('placeholder', t(el.dataset.i18nPh)));
  }

  root.NyxCommon = {
    CATEGORIES, DEFAULTS, MAX_PAUSED, hostOf, siteOf, normalizeDomain, isPaused, sanitizeSettings,
    parseImport, exportSettings, t, num, lang, applyI18n,
  };
  if (typeof module === 'object' && module.exports) module.exports = root.NyxCommon;
})(typeof globalThis !== 'undefined' ? globalThis : this);
