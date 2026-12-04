/*
 * Nyx — anti-empreinte léger, script de début de document (tous les cadres,
 * monde de la page). Android : WebViewCompat.addDocumentStartJavaScript ;
 * Windows : AddScriptToExecuteOnDocumentCreated. Rendu par
 * `nyx_core::guard_api::fp_script` : graine de session (128 bits tirés au
 * démarrage, jamais écrits) et sites autorisés (« Autoriser ce site »,
 * coupé dessus) remplacent les deux emplacements ci-dessous.
 *
 * Ce qui change (et seulement cela) :
 *   1. Relecture d'un canevas 2D (`toDataURL`, `toBlob`, `getImageData`) :
 *      quelques pixels opaques (4 à 64) voient le bit de poids faible d'une
 *      couleur inversé. Positions tirées d'une graine = session + site de
 *      la page + site du cadre : identiques à chaque lecture sur un même
 *      site pendant la session, différentes d'un site à l'autre. Invisible
 *      à l'œil ; jamais l'alpha ; canevas de moins de 16 ou de plus de
 *      640 × 480 pixels laissés intacts (éditeurs d'images, vidéo).
 *   2. WebGL `readPixels` (RGBA, octets) : même bruit, seulement pour une
 *      lecture d'au moins 64 × 64 pixels (les lectures 1 × 1 de sélection
 *      d'objets des jeux et cartes restent exactes).
 *   3. `navigator.hardwareConcurrency` ramené à 2, 4 ou 8 ;
 *      `navigator.deviceMemory` à 2, 4 ou 8.
 *   4. `queryLocalFonts()` (énumération des polices installées) : refusé.
 * Rien d'autre : ni l'agent utilisateur, ni l'écran, ni le fuseau, ni
 * l'audio, ni les paramètres WebGL (cartes, visioconférences, captchas et
 * banques en dépendent). Les fonctions remplacées se présentent comme
 * natives (`toString`).
 *
 * Limites : workers et OffscreenCanvas non couverts ; la mesure de
 * largeur de texte (sonde de polices) reste possible ; un canevas WebGL
 * relu par `toDataURL` n'est pas bruité.
 */
(function () {
  'use strict';
  var SEED = '__NYX_FP_SEED__';
  var ALLOW = __NYX_FP_ALLOW__;
  var loc = window.location;
  var proto = loc.protocol;
  if (proto !== 'https:' && proto !== 'http:' && loc.href !== 'about:blank' && loc.href !== 'about:srcdoc') return;
  if (window.__nyxFp) return;
  try { Object.defineProperty(window, '__nyxFp', { value: true }); } catch (e) { return; }

  // Site de la page de premier niveau (Chromium : ancestorOrigins).
  var topHost = loc.hostname;
  try {
    if (window.top !== window) {
      var ao = loc.ancestorOrigins;
      if (ao && ao.length) topHost = new URL(ao[ao.length - 1]).hostname;
    }
  } catch (e) { /* cadre isolé : son propre hôte */ }
  if (topHost === 'appassets.androidplatform.net' || topHost === 'nyx.localhost') return;
  for (var a = 0; a < ALLOW.length; a++) {
    var d = ALLOW[a];
    if (topHost === d || topHost.slice(-(d.length + 1)) === '.' + d) return;
  }

  // Domaine enregistrable approché (pas de liste des suffixes ici).
  function site(h) {
    var p = String(h || '').split('.');
    if (p.length <= 2 || /^\d+$/.test(p[p.length - 1])) return h;
    if (p[p.length - 1].length === 2 && /^(co|com|net|org|gov|gouv|ac|edu|ne|or|go|gob|nic|mil|ltd|plc|sch|asso)$/.test(p[p.length - 2])) {
      return p.slice(-3).join('.');
    }
    return p.slice(-2).join('.');
  }
  function fnv(s) {
    var h = 0x811c9dc5;
    for (var i = 0; i < s.length; i++) { h ^= s.charCodeAt(i); h = Math.imul(h, 0x01000193); }
    return h >>> 0;
  }
  var seed = fnv(SEED + '|' + site(topHost) + '|' + site(loc.hostname || topHost));
  function rng(s) {
    return function () {
      s = (s + 0x6D2B79F5) | 0;
      var t = Math.imul(s ^ (s >>> 15), 1 | s);
      t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
      return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
    };
  }

  var MAX = 640 * 480;
  // Bruit déterministe sur un tampon RGBA de w × h pixels.
  function perturb(data, w, h) {
    var n = w * h;
    if (!(n >= 16 && n <= MAX) || !data || data.length < n * 4) return;
    var r = rng(seed ^ Math.imul(w, 73856093) ^ Math.imul(h, 19349663));
    var want = Math.max(4, Math.min(64, (n / 1024) | 0));
    for (var k = 0, tries = 0; k < want && tries < want * 8; tries++) {
      var i = ((r() * n) | 0) * 4;
      var ch = (r() * 3) | 0;
      if (data[i + 3] !== 255) continue;
      data[i + ch] ^= 1;
      k++;
    }
  }

  // Remplacements présentés comme natifs.
  var natives = new WeakMap();
  var fnToString = Function.prototype.toString;
  function mask(fn, name, length) {
    natives.set(fn, 'function ' + name + '() { [native code] }');
    try { Object.defineProperty(fn, 'length', { value: length }); } catch (e) { }
    return fn;
  }
  var toString = mask(function toString() {
    var n = natives.get(this);
    return n !== undefined ? n : fnToString.call(this);
  }, 'toString', 0);
  try { Object.defineProperty(Function.prototype, 'toString', { value: toString, writable: true, configurable: true }); } catch (e) { }
  function replace(obj, name, make, length) {
    if (!obj) return null;
    var orig = obj[name];
    if (typeof orig !== 'function') return null;
    try {
      Object.defineProperty(obj, name, { value: mask(make(orig), name, length), writable: true, configurable: true, enumerable: true });
    } catch (e) { return null; }
    return orig;
  }

  // ── Canevas 2D ─────────────────────────────────────────────────────────
  var Canvas = window.HTMLCanvasElement && HTMLCanvasElement.prototype;
  var C2D = window.CanvasRenderingContext2D && CanvasRenderingContext2D.prototype;
  var kinds = new WeakMap();
  var getContext = Canvas && Canvas.getContext;
  var getImageData = C2D && C2D.getImageData;
  var putImageData = C2D && C2D.putImageData;
  replace(Canvas, 'getContext', function (orig) {
    return function getContext(type) {
      var ctx = orig.apply(this, arguments);
      if (ctx && typeof type === 'string' && !kinds.has(this)) kinds.set(this, type.toLowerCase());
      return ctx;
    };
  }, 1);
  replace(C2D, 'getImageData', function (orig) {
    return function getImageData() {
      var img = orig.apply(this, arguments);
      try { perturb(img.data, img.width, img.height); } catch (e) { }
      return img;
    };
  }, 4);
  // Copie bruitée d'un canevas 2D (null : laissé tel quel).
  function noisy(canvas) {
    var w = canvas.width, h = canvas.height;
    if (kinds.get(canvas) !== '2d' || !(w * h >= 16 && w * h <= MAX)) return null;
    var c = document.createElement('canvas');
    c.width = w; c.height = h;
    var x = getContext.call(c, '2d');
    x.drawImage(canvas, 0, 0);
    var img = getImageData.call(x, 0, 0, w, h);
    perturb(img.data, w, h);
    putImageData.call(x, img, 0, 0);
    return c;
  }
  replace(Canvas, 'toDataURL', function (orig) {
    return function toDataURL() {
      var c = null;
      try { c = noisy(this); } catch (e) { c = null; }
      return orig.apply(c || this, arguments);
    };
  }, 0);
  replace(Canvas, 'toBlob', function (orig) {
    return function toBlob() {
      var c = null;
      try { c = noisy(this); } catch (e) { c = null; }
      return orig.apply(c || this, arguments);
    };
  }, 1);

  // ── WebGL readPixels ───────────────────────────────────────────────────
  ['WebGLRenderingContext', 'WebGL2RenderingContext'].forEach(function (n) {
    var P = window[n] && window[n].prototype;
    replace(P, 'readPixels', function (orig) {
      return function readPixels(x, y, w, h, format, type, pixels) {
        var r = orig.apply(this, arguments);
        try {
          if (format === 0x1908 && type === 0x1401 && pixels instanceof Uint8Array && w * h >= 4096) perturb(pixels, w, h);
        } catch (e) { }
        return r;
      };
    }, 7);
  });

  // ── Matériel arrondi ───────────────────────────────────────────────────
  var Nav = window.Navigator && Navigator.prototype;
  function bucket(v) { return v <= 2 ? 2 : (v <= 4 ? 4 : 8); }
  function getter(name, value) {
    try {
      var desc = Object.getOwnPropertyDescriptor(Nav, name);
      if (!desc || !desc.get) return;
      var get = mask(function () { return value; }, 'get ' + name, 0);
      Object.defineProperty(Nav, name, { get: get, configurable: true, enumerable: desc.enumerable });
    } catch (e) { }
  }
  if (Nav) {
    try { getter('hardwareConcurrency', bucket(navigator.hardwareConcurrency || 4)); } catch (e) { }
    try { if ('deviceMemory' in Nav) getter('deviceMemory', bucket(navigator.deviceMemory || 4)); } catch (e) { }
  }

  // ── Polices installées ─────────────────────────────────────────────────
  replace(window, 'queryLocalFonts', function () {
    return function queryLocalFonts() {
      return Promise.reject(new DOMException('Accès aux polices refusé', 'NotAllowedError'));
    };
  }, 0);
})();
