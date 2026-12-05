/*
 * Économie de données — script de début de document (tous les cadres,
 * monde de la page), injecté seulement quand le réglage est actif.
 * Android : WebViewCompat.addDocumentStartJavaScript, objet `nyxdatasaver`
 * fourni par WebViewCompat.addWebMessageListener (cf. DataSaver.kt).
 * Windows : AddScriptToExecuteOnDocumentCreated, objet `nyxdatasaver`
 * fourni par le pont crates/nyx-win/src/guard_bridge.js (politique :
 * nyx_core::datasaver). Jamais servi aux pages : pas dans la liste blanche
 * de la page Nouvel onglet.
 *
 * Les images sont refusées au niveau réseau par Nyx tant que la page est
 * « économe » (réponse vide). Ici :
 * 1. {t:'hello'} → {t:'state', on} : la page est-elle économe ? (réglage,
 *    « seulement sur données mobiles » décidé côté Nyx) ;
 * 2. chaque image refusée devient un cadre discret (pointillé, icône) ;
 *    un toucher sur ce cadre → {t:'img', u, id} → Nyx autorise CETTE
 *    adresse pour l'onglet → {t:'ok', id} → l'image est rechargée ;
 * 3. vidéos et sons : `autoplay` retiré, préchargement coupé.
 *
 * Coût : écouteurs en phase de capture (aucune boucle), un observateur
 * pour les médias ajoutés, files bornées.
 */
(function () {
  'use strict';
  var loc = window.location;
  if (loc.protocol !== 'https:' && loc.protocol !== 'http:') return;
  if (loc.hostname === 'appassets.androidplatform.net') return;
  if (window.__nyxDataSaver) return;
  try { Object.defineProperty(window, '__nyxDataSaver', { value: true }); } catch (e) { return; }

  var channel = window.nyxdatasaver;
  if (!channel || typeof channel.postMessage !== 'function') return;
  var post = channel.postMessage.bind(channel);

  var CLS = 'nyx-ds-ph';
  var WAIT = 'nyx-ds-wait';
  var MAX_PENDING = 300;
  var MAX_WAITING = 64;
  /* null : réponse de Nyx attendue ; true / false ensuite. */
  var active = null;
  var pending = [];
  var waiting = {};
  var waitingCount = 0;
  var seq = 0;
  var styled = false;

  function isHttp(u) { return /^https?:\/\//i.test(u || ''); }

  function addStyle() {
    if (styled) return;
    styled = true;
    var icon = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24'%3E" +
      "%3Cpath fill='%237b8cde' d='M21 19V5a2 2 0 0 0-2-2H5a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2zM8.5 13.5l2.5 3 3.5-4.5 4.5 6H5l3.5-4.5z'/%3E%3C/svg%3E";
    var css =
      'img.' + CLS + '{outline:1px dashed rgba(123,140,222,.75)!important;outline-offset:-1px!important;' +
      'min-width:40px!important;min-height:40px!important;cursor:pointer!important;' +
      'background:rgba(123,140,222,.10) url("' + icon + '") center/22px 22px no-repeat!important;}' +
      'img.' + WAIT + '{outline:1px dashed rgba(74,242,200,.8)!important;outline-offset:-1px!important;}';
    var style = document.createElement('style');
    style.textContent = css;
    (document.head || document.documentElement).appendChild(style);
  }

  function mark(img) {
    if (!img || img.tagName !== 'IMG') return;
    if (img.classList.contains(WAIT)) {
      /* Échec même après autorisation : on n'insiste pas. */
      img.classList.remove(WAIT);
      return;
    }
    if (!isHttp(img.currentSrc || img.src)) return;
    addStyle();
    img.classList.add(CLS);
  }

  function onError(e) {
    var t = e.target;
    if (!t || t.tagName !== 'IMG') return;
    if (active === true) mark(t);
    else if (active === null && pending.length < MAX_PENDING) pending.push(t);
  }

  function onLoad(e) {
    var t = e.target;
    if (t && t.tagName === 'IMG' && t.classList.contains(WAIT)) t.classList.remove(WAIT);
  }

  function reload(img) {
    img.classList.remove(CLS);
    var srcset = img.getAttribute('srcset');
    if (srcset !== null) {
      /* Réaffecter srcset relance la sélection (et le chargement). */
      img.setAttribute('srcset', srcset);
    } else {
      var src = img.src;
      img.src = src;
    }
  }

  function onClick(e) {
    var t = e.target;
    if (!t || t.tagName !== 'IMG' || !t.classList.contains(CLS)) return;
    /* Ce toucher charge l'image, il ne suit pas le lien qui l'entoure. */
    e.preventDefault();
    e.stopPropagation();
    if (e.stopImmediatePropagation) e.stopImmediatePropagation();
    var url = t.currentSrc || t.src;
    if (!isHttp(url) || url.length > 4096 || waitingCount >= MAX_WAITING) return;
    var id = ++seq;
    waiting[id] = t;
    waitingCount++;
    t.classList.remove(CLS);
    t.classList.add(WAIT);
    post(JSON.stringify({ t: 'img', u: url, id: id }));
  }

  function quiet(media) {
    if (media.autoplay || media.hasAttribute('autoplay')) {
      media.autoplay = false;
      media.removeAttribute('autoplay');
      try { media.pause(); } catch (e) { /* rien */ }
    }
    if (media.getAttribute('preload') !== 'none') media.setAttribute('preload', 'none');
  }

  function quietTree(node) {
    if (!node || node.nodeType !== 1) return;
    var tag = node.tagName;
    if (tag === 'VIDEO' || tag === 'AUDIO') { quiet(node); return; }
    if (!node.querySelectorAll) return;
    var list = node.querySelectorAll('video,audio');
    for (var i = 0; i < list.length && i < 200; i++) quiet(list[i]);
  }

  function watchMedia() {
    var root = document.documentElement;
    if (root) quietTree(root);
    try {
      new MutationObserver(function (records) {
        for (var i = 0; i < records.length; i++) {
          var added = records[i].addedNodes;
          for (var j = 0; j < added.length; j++) quietTree(added[j]);
        }
      }).observe(document, { childList: true, subtree: true });
    } catch (e) { /* rien */ }
  }

  function onMessage(ev) {
    var d;
    try { d = JSON.parse(ev.data); } catch (e) { return; }
    if (!d) return;
    if (d.t === 'state') {
      if (active !== null) return;
      active = d.on === true;
      var list = pending;
      pending = [];
      if (!active) return;
      for (var i = 0; i < list.length; i++) mark(list[i]);
      /* Images déjà en échec avant ce script (rare) : rattrapées. */
      var imgs = document.images || [];
      for (var k = 0; k < imgs.length && k < 500; k++) {
        if (imgs[k].complete && imgs[k].naturalWidth === 0) mark(imgs[k]);
      }
      watchMedia();
      if (document.readyState === 'loading') {
        document.addEventListener('DOMContentLoaded', function () { quietTree(document.documentElement); });
      }
    } else if (d.t === 'ok') {
      var img = waiting[d.id];
      if (!img) return;
      delete waiting[d.id];
      waitingCount--;
      reload(img);
    }
  }

  try { channel.addEventListener('message', onMessage); } catch (e) { channel.onmessage = onMessage; }
  window.addEventListener('error', onError, true);
  window.addEventListener('load', onLoad, true);
  window.addEventListener('click', onClick, true);
  post(JSON.stringify({ t: 'hello' }));
})();
