/*
 * NyxGuard — pont Windows : l'objet `nyxguard` qu'attend
 * assets/nyxguard/content.js (postMessage + évènement « message »), au-dessus
 * de `chrome.webview` (WebView2). Injecté juste avant content.js, en début
 * de document, dans tous les cadres (AddScriptToExecuteOnDocumentCreated).
 *
 * • page → Nyx : chaque message est préfixé d'un secret (IN) tiré
 *   au hasard par Nyx pour cette WebView et gardé dans cette fermeture : un
 *   script de la page qui écrit lui-même sur `chrome.webview` est ignoré
 *   (lien touché inventé, faux compteurs). Le moteur répond pour l'origine
 *   RÉELLE du cadre, donnée par WebView2.
 * • Nyx → page : OUT + origine visée + « \n » + paquet ; remis
 *   seulement si l'origine est celle de ce document (une réponse en retard
 *   n'atteint jamais le document suivant). Un second secret : celui-ci, la
 *   page peut le lire en écoutant `chrome.webview`, il ne permet pas
 *   d'écrire à Nyx.
 * • `taps` : le script de page signale le lien touché (WebView2 n'a pas de
 *   « HitTest » comme Android).
 * • `nyxdatasaver` : même canal pour l'économie de données
 *   (assets/datasaver/datasaver.js, injecté seulement si le réglage est
 *   actif) ; ses messages et ses réponses portent le préfixe « D ».
 *
 * Fonctions natives prises avant tout script de la page.
 */
(function () {
  'use strict';
  var wv = window.chrome && window.chrome.webview;
  if (!wv || typeof wv.postMessage !== 'function' || typeof wv.addEventListener !== 'function') return;
  if (location.hostname === 'nyx.localhost') return;  // pages internes : jamais
  if (Object.prototype.hasOwnProperty.call(window, 'nyxguard')) return;
  var IN = '__NYX_IN__', OUT = '__NYX_OUT__';
  var post = wv.postMessage.bind(wv);
  var apply = Reflect.apply, slice = String.prototype.slice, indexOf = String.prototype.indexOf;
  var origin = location.origin;
  var listeners = [];
  var dsListeners = [];
  var channel = {
    postMessage: function (s) {
      if (typeof s === 'string') { try { post(IN + s); } catch (e) { } }
    },
    addEventListener: function (type, f) {
      if (type === 'message' && typeof f === 'function' && listeners.length < 4) listeners.push(f);
    },
    taps: true,
  };
  var saver = {
    postMessage: function (s) {
      if (typeof s === 'string') { try { post(IN + 'D' + s); } catch (e) { } }
    },
    addEventListener: function (type, f) {
      if (type === 'message' && typeof f === 'function' && dsListeners.length < 2) dsListeners.push(f);
    },
  };
  wv.addEventListener('message', function (e) {
    var d = e && e.data;
    if (typeof d !== 'string' || apply(slice, d, [0, OUT.length]) !== OUT) return;
    var nl = apply(indexOf, d, ['\n', OUT.length]);
    if (nl < 0 || apply(slice, d, [OUT.length, nl]) !== origin) return;
    var body = apply(slice, d, [nl + 1]);
    var to = listeners;
    if (apply(slice, body, [0, 1]) === 'D') { to = dsListeners; body = apply(slice, body, [1]); }
    var ev = { data: body };
    for (var i = 0; i < to.length; i++) {
      try { to[i](ev); } catch (err) { }
    }
  });
  try { Object.defineProperty(window, 'nyxguard', { value: channel, configurable: true }); } catch (e) { }
  try { Object.defineProperty(window, 'nyxdatasaver', { value: saver, configurable: true }); } catch (e) { }
})();
