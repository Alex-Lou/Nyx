/* Nyx — « Assombrir les sites sans thème sombre » (Windows, darken.rs).
 *
 * Posé en début de document par WebView2 (cadre principal seulement :
 * les cadres sont ré-inversés par leur parent). Feuille construite
 * (adoptedStyleSheets) : ni élément ajouté au DOM, ni CSP de la page à
 * contourner. Filtre posé tout de suite, puis retiré si la page est déjà
 * sombre (color-scheme déclaré, fond ou texte calculés). Deux contrôles par
 * page (DOMContentLoaded, load), aucun observateur permanent, aucun
 * travail par image. Réévalué sans effet double.
 */
(function () {
  'use strict';
  if (window.top !== window) return;
  var d = document;
  if (!d || !('adoptedStyleSheets' in d) || typeof CSSStyleSheet !== 'function') return;
  window.__nyxDarkOff = 0;

  var MARK = '--nyx-dark';
  var CSS =
    ':root{' + MARK + ':1}' +
    'html{filter:invert(.9) hue-rotate(180deg)!important}' +
    /* Toile blanche par défaut (page sans fond) : hors du filtre, elle
       resterait blanche sous un texte inversé. Fond blanc explicite, de
       spécificité nulle : le fond choisi par la page l'emporte. */
    ':where(html){background-color:#fff}' +
    /* Médias et cadres : ré-inversés (couleurs d'origine, un peu adoucies). */
    'img,video,canvas,iframe,embed,object,[style*="url("]{filter:invert(1) hue-rotate(180deg)!important}' +
    /* Une image dans un élément déjà ré-inversé : pas deux fois. */
    '[style*="url("] img,[style*="url("] video,[style*="url("] canvas{filter:none!important}';

  function mine(s) {
    try { return s.cssRules[0] && s.cssRules[0].cssText.indexOf(MARK) >= 0; } catch (e) { return false; }
  }
  function present() {
    return d.adoptedStyleSheets.some(mine);
  }
  function on() {
    if (window.__nyxDarkOff || present()) return;
    try {
      var sheet = new CSSStyleSheet();
      sheet.replaceSync(CSS);
      d.adoptedStyleSheets = d.adoptedStyleSheets.concat([sheet]);
    } catch (e) { /* document sans feuilles construites : rien */ }
  }
  function off() {
    if (present()) d.adoptedStyleSheets = d.adoptedStyleSheets.filter(function (s) { return !mine(s); });
  }

  /* Luminance relative 0..1 d'une couleur calculée, -1 si transparente. */
  function lum(c) {
    var m = /rgba?\(([^)]*)\)/.exec(c || '');
    if (!m) return -1;
    var p = m[1].split(/[\s,\/]+/).filter(Boolean).map(parseFloat);
    if (p.length < 3 || (p.length > 3 && p[3] < 0.1)) return -1;
    return (0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2]) / 255;
  }
  function darkPage() {
    var root = d.documentElement;
    if (!root) return false;
    var meta = d.querySelector('meta[name="color-scheme" i]');
    var rs = getComputedStyle(root);
    var scheme = String(rs.colorScheme || '') + ' ' + (meta ? String(meta.content || '') : '');
    /* Thème sombre prévu par le site (le profil préfère le sombre). */
    if (/\bdark\b/i.test(scheme) && !/\bonly\s+light\b/i.test(scheme)) return true;
    var body = d.body;
    var bs = body ? getComputedStyle(body) : null;
    var bg = lum(rs.backgroundColor);
    if (bg < 0 && bs) bg = lum(bs.backgroundColor);
    if (bg >= 0) return bg < 0.35;
    /* Fond transparent (toile blanche) : sombre seulement si le texte est clair. */
    var fg = lum(bs ? bs.color : rs.color);
    return fg > 0.75;
  }
  function check() {
    if (window.__nyxDarkOff) return;
    /* Styles de la page seule (notre fond blanc retiré le temps de la
       mesure, dans la même tâche : rien n'est peint entre-temps). */
    off();
    if (!darkPage()) on();
  }

  on();
  if (d.readyState === 'loading') d.addEventListener('DOMContentLoaded', check, { once: true });
  else check();
  if (d.readyState !== 'complete') window.addEventListener('load', check, { once: true });
})();
