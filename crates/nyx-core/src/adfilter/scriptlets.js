// Scriptlets NyxGuard — implémentations originales, compatibles avec la
// syntaxe `##+js(nom, args…)` des listes uBlock Origin (mêmes noms et
// alias, mêmes arguments usuels). Chargées comme ressources `adblock`
// (`Engine::use_resources`) : chaque bloc commence par une ligne
//   /// <nom>.js [alias.js …] [deps=<dep>.fn …]
// suivie d'UNE déclaration `function nom(…) { … }`. Les `*.fn` sont des
// dépendances (jamais injectables seules). Exécutés dans le monde de la
// page, avant ses scripts quand c'est possible ; toute erreur est avalée
// (le moteur enveloppe chaque appel dans try/catch).
//
// Volontairement absents : les scriptlets « trusted-* » (écriture de
// contenu arbitraire), réservés aux listes de confiance de uBO.

/// nyx-pattern.fn
function nyxPattern(s) {
  s = String(s === undefined ? '' : s);
  let not = false;
  if (s.startsWith('!')) { not = true; s = s.slice(1); }
  let re;
  const m = /^\/(.+)\/([gimsu]*)$/.exec(s);
  if (m) { try { re = new RegExp(m[1], m[2].replace('g', '')); } catch (e) { re = /(?!)/; } }
  else if (s === '' || s === '*') { re = /^/; }
  else { re = new RegExp(s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')); }
  return { test(v) { return re.test(String(v)) !== not; }, any: s === '' || s === '*' };
}

/// nyx-chain.fn
function nyxChain(chain, onLeaf) {
  const parts = String(chain).split('.');
  const walk = (owner, i) => {
    if (owner === null || (typeof owner !== 'object' && typeof owner !== 'function')) return;
    const prop = parts[i];
    if (i === parts.length - 1) { onLeaf(owner, prop); return; }
    const cur = owner[prop];
    if (cur !== undefined && cur !== null) { walk(cur, i + 1); return; }
    // Maillon pas encore défini : on attend son affectation.
    let held;
    try {
      Object.defineProperty(owner, prop, {
        configurable: true,
        get() { return held; },
        set(v) { held = v; if (v instanceof Object) walk(v, i + 1); },
      });
    } catch (e) { }
  };
  walk(window, 0);
}

/// abort-on-property-read.js aopr.js deps=nyx-chain.fn
function abortOnPropertyRead(chain) {
  if (!chain) return;
  const err = new ReferenceError('nyx');
  nyxChain(chain, (owner, prop) => {
    try {
      Object.defineProperty(owner, prop, { configurable: false, get() { throw err; }, set() { } });
    } catch (e) { }
  });
}

/// abort-on-property-write.js aopw.js deps=nyx-chain.fn
function abortOnPropertyWrite(chain) {
  if (!chain) return;
  const err = new ReferenceError('nyx');
  nyxChain(chain, (owner, prop) => {
    try {
      delete owner[prop];
      Object.defineProperty(owner, prop, { configurable: false, get() { return undefined; }, set() { throw err; } });
    } catch (e) { }
  });
}

/// abort-on-stack-trace.js aost.js deps=nyx-chain.fn,nyx-pattern.fn
function abortOnStackTrace(chain, needle) {
  if (!chain) return;
  const pat = nyxPattern(needle);
  const err = new ReferenceError('nyx');
  nyxChain(chain, (owner, prop) => {
    let value = owner[prop];
    const hit = () => pat.test(new Error().stack || '');
    try {
      Object.defineProperty(owner, prop, {
        configurable: true,
        get() { if (hit()) throw err; return value; },
        set(v) { if (hit()) throw err; value = v; },
      });
    } catch (e) { }
  });
}

/// abort-current-script.js acs.js abort-current-inline-script.js acis.js deps=nyx-chain.fn,nyx-pattern.fn
function abortCurrentScript(chain, needle, context) {
  if (!chain) return;
  const pat = nyxPattern(needle);
  const ctx = nyxPattern(context);
  const err = new ReferenceError('nyx');
  const thisScript = document.currentScript;
  const matches = () => {
    const s = document.currentScript;
    if (!(s instanceof HTMLScriptElement) || s === thisScript) return false;
    const text = s.src ? s.src + '\n' + s.text : s.text;
    return pat.test(text) && ctx.test(s.src || text);
  };
  nyxChain(chain, (owner, prop) => {
    let value = owner[prop];
    const desc = Object.getOwnPropertyDescriptor(owner, prop);
    const getter = desc && desc.get;
    const setter = desc && desc.set;
    try {
      Object.defineProperty(owner, prop, {
        configurable: true,
        get() { if (matches()) throw err; return getter ? getter.call(this) : value; },
        set(v) { if (matches()) throw err; if (setter) setter.call(this, v); else value = v; },
      });
    } catch (e) { }
  });
}

/// set-constant.js set.js deps=nyx-chain.fn
function setConstant(chain, raw) {
  if (!chain) return;
  const noop = function () { };
  const table = {
    undefined: undefined, false: false, true: true, null: null, '': '',
    noopFunc: noop, trueFunc: () => true, falseFunc: () => false,
    emptyObj: {}, emptyArr: [], '{}': {}, '[]': [], "''": '', yes: 'yes', no: 'no',
  };
  let value;
  if (Object.prototype.hasOwnProperty.call(table, raw)) value = table[raw];
  else if (/^-?\d+(\.\d+)?$/.test(raw)) { value = Number(raw); if (Math.abs(value) > 0x7fff) return; }
  else return;
  nyxChain(chain, (owner, prop) => {
    try {
      Object.defineProperty(owner, prop, { configurable: false, get() { return value; }, set() { } });
    } catch (e) { }
  });
}

/// no-window-open-if.js nowoif.js window.open-defuser.js prevent-window-open.js deps=nyx-pattern.fn
function noWindowOpenIf(pattern) {
  const pat = nyxPattern(pattern);
  const original = window.open;
  const decoy = () => new Proxy({}, {
    get(t, k) { return k === 'closed' ? false : (k === 'document' || k === 'location' ? {} : () => { }); },
    set() { return true; },
  });
  window.open = new Proxy(original, {
    apply(target, self, args) {
      if (pat.test(args[0] === undefined ? '' : args[0])) return decoy();
      return Reflect.apply(target, self, args);
    },
  });
}

/// prevent-addEventListener.js aeld.js addEventListener-defuser.js prevent-add-event-listener.js deps=nyx-pattern.fn
function preventAddEventListener(type, pattern) {
  const t = nyxPattern(type);
  const p = nyxPattern(pattern);
  const proto = EventTarget.prototype;
  proto.addEventListener = new Proxy(proto.addEventListener, {
    apply(target, self, args) {
      let src = '';
      try { src = String(args[1] && (args[1].handleEvent || args[1])); } catch (e) { }
      if (t.test(args[0]) && p.test(src)) return undefined;
      return Reflect.apply(target, self, args);
    },
  });
}

/// no-setTimeout-if.js nostif.js prevent-setTimeout.js setTimeout-defuser.js deps=nyx-pattern.fn,nyx-timer.fn
function noSetTimeoutIf(pattern, delay) {
  nyxDefuseTimer('setTimeout', pattern, delay);
}

/// no-setInterval-if.js nosiif.js prevent-setInterval.js setInterval-defuser.js deps=nyx-pattern.fn,nyx-timer.fn
function noSetIntervalIf(pattern, delay) {
  nyxDefuseTimer('setInterval', pattern, delay);
}

/// nyx-timer.fn deps=nyx-pattern.fn
function nyxDefuseTimer(name, pattern, delay) {
  const p = nyxPattern(pattern);
  let not = false;
  let d = delay === undefined || delay === '' ? null : String(delay);
  if (d && d.startsWith('!')) { not = true; d = d.slice(1); }
  const wanted = d === null ? null : parseInt(d, 10);
  window[name] = new Proxy(window[name], {
    apply(target, self, args) {
      const src = String(args[0]);
      const delayHit = wanted === null || ((Number(args[1]) === wanted) !== not);
      if (p.test(src) && delayHit) return 0;
      return Reflect.apply(target, self, args);
    },
  });
}

/// nano-setInterval-booster.js nano-sib.js adjust-setInterval.js deps=nyx-pattern.fn,nyx-boost.fn
function nanoSetIntervalBooster(needle, delay, boost) {
  nyxBoostTimer('setInterval', needle, delay, boost);
}

/// nano-setTimeout-booster.js nano-stb.js adjust-setTimeout.js deps=nyx-pattern.fn,nyx-boost.fn
function nanoSetTimeoutBooster(needle, delay, boost) {
  nyxBoostTimer('setTimeout', needle, delay, boost);
}

/// nyx-boost.fn deps=nyx-pattern.fn
function nyxBoostTimer(name, needle, delay, boost) {
  const p = nyxPattern(needle === '*' ? '' : needle);
  const wanted = delay === undefined || delay === '' || delay === '*' ? 1000 : parseInt(delay, 10);
  let factor = parseFloat(boost);
  if (!(factor >= 0.001 && factor <= 50)) factor = 0.05;
  window[name] = new Proxy(window[name], {
    apply(target, self, args) {
      if ((delay === '*' || Number(args[1]) === wanted) && p.test(String(args[0]))) {
        args[1] = Number(args[1]) * factor;
      }
      return Reflect.apply(target, self, args);
    },
  });
}

/// no-requestAnimationFrame-if.js norafif.js prevent-requestAnimationFrame.js deps=nyx-pattern.fn
function noRequestAnimationFrameIf(pattern) {
  const p = nyxPattern(pattern);
  window.requestAnimationFrame = new Proxy(window.requestAnimationFrame, {
    apply(target, self, args) {
      if (p.test(String(args[0]))) return 0;
      return Reflect.apply(target, self, args);
    },
  });
}

/// noeval.js noeval-silent.js silent-noeval.js
function noEval() {
  window.eval = new Proxy(window.eval, { apply() { return undefined; } });
}

/// noeval-if.js prevent-eval-if.js deps=nyx-pattern.fn
function noEvalIf(pattern) {
  const p = nyxPattern(pattern);
  window.eval = new Proxy(window.eval, {
    apply(target, self, args) {
      if (p.test(String(args[0]))) return undefined;
      return Reflect.apply(target, self, args);
    },
  });
}

/// json-prune.js deps=nyx-prune.fn
function jsonPrune(props, required) {
  const prune = nyxPruner(props, required);
  if (!prune) return;
  JSON.parse = new Proxy(JSON.parse, {
    apply(target, self, args) { return prune(Reflect.apply(target, self, args)); },
  });
  if (window.Response) {
    Response.prototype.json = new Proxy(Response.prototype.json, {
      apply(target, self, args) { return Reflect.apply(target, self, args).then(prune); },
    });
  }
}

/// nyx-prune.fn
function nyxPruner(props, required) {
  const remove = String(props || '').split(/\s+/).filter(Boolean);
  const need = String(required || '').split(/\s+/).filter(Boolean);
  if (remove.length === 0) return null;
  const lookup = (obj, path, del) => {
    const parts = path.split('.');
    const go = (o, i) => {
      if (o === null || typeof o !== 'object') return false;
      const k = parts[i];
      if (k === '[]' || k === '*') {
        let hit = false;
        for (const key of Object.keys(o)) hit = go(o[key], i + 1) || hit;
        return i === parts.length - 1 ? Object.keys(o).length > 0 : hit;
      }
      if (!Object.prototype.hasOwnProperty.call(o, k)) return false;
      if (i === parts.length - 1) { if (del) delete o[k]; return true; }
      return go(o[k], i + 1);
    };
    return go(obj, 0);
  };
  return (obj) => {
    try {
      if (need.every((p) => lookup(obj, p, false))) remove.forEach((p) => lookup(obj, p, true));
    } catch (e) { }
    return obj;
  };
}

/// no-fetch-if.js prevent-fetch.js deps=nyx-pattern.fn
function noFetchIf(conditions) {
  if (!window.fetch) return;
  const conds = String(conditions || '').split(/\s+/).filter(Boolean).map((c) => {
    const i = c.indexOf(':');
    return i > 0 ? [c.slice(0, i), nyxPattern(c.slice(i + 1))] : ['url', nyxPattern(c)];
  });
  window.fetch = new Proxy(window.fetch, {
    apply(target, self, args) {
      let url = '', method = 'GET';
      try {
        const r = args[0];
        url = r instanceof Request ? r.url : String(r);
        method = (args[1] && args[1].method) || (r instanceof Request ? r.method : 'GET');
      } catch (e) { }
      const fields = { url, method };
      if (conds.every(([k, p]) => p.test(fields[k] === undefined ? '' : fields[k]))) {
        return Promise.resolve(new Response('', { status: 200, statusText: 'OK' }));
      }
      return Reflect.apply(target, self, args);
    },
  });
}

/// no-xhr-if.js prevent-xhr.js deps=nyx-pattern.fn
function noXhrIf(conditions) {
  const conds = String(conditions || '').split(/\s+/).filter(Boolean).map((c) => {
    const i = c.indexOf(':');
    return i > 0 ? [c.slice(0, i), nyxPattern(c.slice(i + 1))] : ['url', nyxPattern(c)];
  });
  const blocked = new WeakSet();
  const proto = XMLHttpRequest.prototype;
  proto.open = new Proxy(proto.open, {
    apply(target, self, args) {
      const fields = { method: String(args[0]), url: String(args[1]) };
      if (conds.every(([k, p]) => p.test(fields[k] === undefined ? '' : fields[k]))) blocked.add(self);
      return Reflect.apply(target, self, args);
    },
  });
  proto.send = new Proxy(proto.send, {
    apply(target, self, args) {
      if (!blocked.has(self)) return Reflect.apply(target, self, args);
      try {
        Object.defineProperty(self, 'readyState', { value: 4 });
        Object.defineProperty(self, 'status', { value: 200 });
        Object.defineProperty(self, 'responseText', { value: '' });
        Object.defineProperty(self, 'response', { value: '' });
      } catch (e) { }
      setTimeout(() => {
        for (const t of ['readystatechange', 'load', 'loadend']) self.dispatchEvent(new Event(t));
      }, 1);
      return undefined;
    },
  });
}

/// nyx-dom.fn
function nyxOnDom(fn) {
  let pending = false;
  const run = () => { pending = false; try { fn(); } catch (e) { } };
  const start = () => {
    run();
    new MutationObserver(() => { if (!pending) { pending = true; setTimeout(run, 50); } })
      .observe(document.documentElement, { childList: true, subtree: true, attributes: true });
  };
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', start, { once: true });
  else start();
}

/// remove-attr.js ra.js deps=nyx-dom.fn
function removeAttr(attrs, selector) {
  const names = String(attrs || '').split(/\s*\|\s*/).filter(Boolean);
  if (names.length === 0) return;
  const sel = selector || names.map((n) => '[' + CSS.escape(n) + ']').join(',');
  nyxOnDom(() => {
    for (const el of document.querySelectorAll(sel)) for (const n of names) el.removeAttribute(n);
  });
}

/// remove-class.js rc.js deps=nyx-dom.fn
function removeClass(classes, selector) {
  const names = String(classes || '').split(/\s*\|\s*/).filter(Boolean);
  if (names.length === 0) return;
  const sel = selector || names.map((n) => '.' + CSS.escape(n)).join(',');
  nyxOnDom(() => {
    for (const el of document.querySelectorAll(sel)) el.classList.remove(...names);
  });
}

/// set-attr.js deps=nyx-dom.fn
function setAttr(selector, attr, value) {
  if (!selector || !attr || /^on/i.test(attr)) return;
  value = value === undefined ? '' : String(value);
  if (!/^(|-?\d+|true|false|on|off)$/.test(value)) return;
  nyxOnDom(() => {
    for (const el of document.querySelectorAll(selector)) {
      if (el.getAttribute(attr) !== value) el.setAttribute(attr, value);
    }
  });
}

/// remove-node-text.js rmnt.js deps=nyx-pattern.fn
function removeNodeText(nodeName, pattern) {
  const name = nyxPattern(nodeName);
  const p = nyxPattern(pattern);
  const clean = (node) => {
    const parent = node.parentNode;
    const target = node.nodeType === 3 ? parent : node;
    if (!target || !name.test(target.nodeName.toLowerCase())) return;
    if (p.test(node.textContent)) node.textContent = '';
  };
  const obs = new MutationObserver((records) => {
    for (const r of records) for (const n of r.addedNodes) {
      clean(n);
      if (n.nodeType === 1) n.querySelectorAll('*').forEach(clean);
    }
  });
  obs.observe(document, { childList: true, subtree: true });
  if (document.readyState === 'complete') obs.disconnect();
  else window.addEventListener('load', () => obs.disconnect(), { once: true });
}

/// href-sanitizer.js deps=nyx-dom.fn
function hrefSanitizer(selector, source) {
  if (!selector) return;
  source = source || 'text';
  const pick = (a) => {
    if (source === 'text') return a.textContent.trim();
    if (source.startsWith('[') && source.endsWith(']')) return a.getAttribute(source.slice(1, -1));
    if (source.startsWith('?')) { try { return new URL(a.href).searchParams.get(source.slice(1)); } catch (e) { } }
    return null;
  };
  nyxOnDom(() => {
    for (const a of document.querySelectorAll(selector)) {
      const v = pick(a);
      if (v && /^https?:\/\//.test(v) && a.getAttribute('href') !== v) a.setAttribute('href', v);
    }
  });
}

/// refresh-defuser.js prevent-refresh.js
function refreshDefuser() {
  const kill = () => document.querySelectorAll('meta[http-equiv="refresh" i]').forEach((m) => m.remove());
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', kill, { once: true });
  else kill();
}

/// nowebrtc.js
function noWebrtc() {
  for (const name of ['RTCPeerConnection', 'webkitRTCPeerConnection']) {
    if (!window[name]) continue;
    const Fake = function () { };
    Fake.prototype = { close() { }, createDataChannel() { }, createOffer() { return Promise.reject(new Error('nyx')); }, setRemoteDescription() { } };
    window[name] = Fake;
  }
}

/// nobab.js bab-defuser.js nofab.js fuckadblock.js-3.2.0 nobab2.js
function noBlockAdblock() {
  const Fake = function () { };
  Fake.prototype = {
    check() { return this; }, emitEvent() { return this; }, clearEvent() { },
    on(detected, fn) { if (!detected) try { fn(); } catch (e) { } return this; },
    onDetected() { return this; },
    onNotDetected(fn) { try { fn(); } catch (e) { } return this; },
    setOption() { return this; },
  };
  for (const n of ['BlockAdBlock', 'FuckAdBlock', 'SniffAdBlock']) {
    try { Object.defineProperty(window, n, { value: Fake }); } catch (e) { }
    const inst = n.charAt(0).toLowerCase() + n.slice(1);
    try { Object.defineProperty(window, inst, { value: new Fake() }); } catch (e) { }
  }
}

/// popads-dummy.js
function popadsDummy() {
  try { delete window.PopAds; delete window.popns; } catch (e) { }
  try { Object.defineProperty(window, 'PopAds', { value: {} }); Object.defineProperty(window, 'popns', { value: {} }); } catch (e) { }
}

/// popads.net.js popads.js
function popadsNet() {
  for (const p of ['_pop', 'PopAds', 'popns']) {
    try { Object.defineProperty(window, p, { configurable: false, get() { throw new ReferenceError('nyx'); }, set() { } }); } catch (e) { }
  }
}

/// set-cookie.js deps=nyx-cookie.fn
function setCookie(name, value, path) {
  const ok = /^(true|false|yes|no|y|n|ok|accept|reject|allow|deny|on|off|necessary|required|essential|nonessential|hide|-?\d{1,5})$/i;
  if (!name || !ok.test(String(value))) return;
  nyxCookie(name, value, path);
}

/// remove-cookie.js cookie-remover.js deps=nyx-pattern.fn
function removeCookie(pattern) {
  const p = nyxPattern(pattern);
  const run = () => {
    for (const c of document.cookie.split(';')) {
      const n = c.split('=')[0].trim();
      if (n && p.test(n)) {
        document.cookie = encodeURIComponent(n) + '=; max-age=0; path=/';
        document.cookie = encodeURIComponent(n) + '=; max-age=0';
      }
    }
  };
  run();
  window.addEventListener('beforeunload', run);
}

/// nyx-cookie.fn
function nyxCookie(name, value, path) {
  const p = path === '' || path === undefined ? '; path=/' : (path === 'none' ? '' : '; path=' + path);
  document.cookie = encodeURIComponent(name) + '=' + encodeURIComponent(value) + p + '; max-age=31536000';
}

/// set-local-storage-item.js deps=nyx-storage.fn
function setLocalStorageItem(key, value) { nyxStorage('localStorage', key, value); }

/// set-session-storage-item.js deps=nyx-storage.fn
function setSessionStorageItem(key, value) { nyxStorage('sessionStorage', key, value); }

/// nyx-storage.fn
function nyxStorage(where, key, value) {
  if (!key) return;
  const table = { undefined: undefined, false: 'false', true: 'true', null: 'null', emptyObj: '{}', emptyArr: '[]', '': '', yes: 'yes', no: 'no', on: 'on', off: 'off' };
  let v;
  if (Object.prototype.hasOwnProperty.call(table, value)) v = table[value];
  else if (/^-?\d{1,5}$/.test(value)) v = value;
  else if (value === '$remove$') v = null;
  else return;
  try {
    const s = window[where];
    if (v === null || v === undefined) s.removeItem(key); else s.setItem(key, v);
  } catch (e) { }
}

/// nyx-rewrite.fn deps=nyx-pattern.fn
function nyxRewrite(urlPattern, transform) {
  // Réécrit le texte des réponses fetch / XHR dont l'URL correspond.
  // `transform(texte, url)` rend le nouveau texte, ou `null` (inchangé).
  const urlPat = nyxPattern(urlPattern);
  if (window.fetch) {
    window.fetch = new Proxy(window.fetch, {
      apply(target, self, args) {
        const p = Reflect.apply(target, self, args);
        let url = '';
        try { url = args[0] instanceof Request ? args[0].url : String(args[0]); } catch (e) { }
        if (!urlPat.test(url)) return p;
        return p.then((res) => res.clone().text().then((text) => {
          const out = transform(text, url);
          if (out === null || out === text) return res;
          return new Response(out, { status: res.status, statusText: res.statusText, headers: res.headers });
        }).catch(() => res));
      },
    });
  }
  const proto = XMLHttpRequest.prototype;
  const urls = new WeakMap();
  const done = new WeakMap();
  proto.open = new Proxy(proto.open, {
    apply(target, self, args) {
      try { urls.set(self, String(args[1])); done.delete(self); } catch (e) { }
      return Reflect.apply(target, self, args);
    },
  });
  const hook = (prop) => {
    const desc = Object.getOwnPropertyDescriptor(proto, prop);
    if (!desc || !desc.get) return;
    Object.defineProperty(proto, prop, {
      configurable: true,
      enumerable: desc.enumerable,
      get() {
        const v = desc.get.call(this);
        if (this.readyState !== 4 || typeof v !== 'string') return v;
        const url = urls.get(this);
        if (url === undefined || !urlPat.test(url)) return v;
        let c = done.get(this);
        if (!c || c.src !== v) {
          let out = null;
          try { out = transform(v, url); } catch (e) { }
          c = { src: v, out: out === null ? v : out };
          done.set(this, c);
        }
        return c.out;
      },
    });
  };
  hook('responseText');
  hook('response');
}

/// json-prune-fetch-response.js deps=nyx-json-rewrite.fn
function jsonPruneFetchResponse(props, required, key, value) {
  nyxJsonRewrite(props, required, key, value);
}

/// json-prune-xhr-response.js deps=nyx-json-rewrite.fn
function jsonPruneXhrResponse(props, required, key, value) {
  nyxJsonRewrite(props, required, key, value);
}

/// nyx-json-rewrite.fn deps=nyx-prune.fn,nyx-rewrite.fn,nyx-pattern.fn
function nyxJsonRewrite(props, required, key, value) {
  const prune = nyxPruner(props, required);
  if (!prune) return;
  // `propsToMatch, url:…` : seules les réponses de ces URL sont visées.
  const url = key === 'propsToMatch' && value ? String(value).replace(/^url:/, '') : '';
  nyxRewrite(url, (text) => {
    const t = text.trimStart();
    if (t[0] !== '{' && t[0] !== '[') return null;
    let obj;
    try { obj = JSON.parse(text); } catch (e) { return null; }
    return JSON.stringify(prune(obj));
  });
}

/// m3u-prune.js deps=nyx-rewrite.fn,nyx-pattern.fn
function m3uPrune(pattern, urlPattern) {
  // Segments publicitaires d'une liste HLS (.m3u8) : la ligne visée et son
  // #EXTINF (ou l'URI qui suit un #EXTINF visé) disparaissent. Une regex
  // multiligne (drapeaux s / m) s'applique au texte entier.
  if (!pattern) return;
  const m = /^\/(.+)\/([gimsu]*)$/.exec(String(pattern));
  let whole = null;
  if (m && (m[2].includes('s') || m[2].includes('m') || m[1].includes('\\n'))) {
    try { whole = new RegExp(m[1], m[2].includes('g') ? m[2] : m[2] + 'g'); } catch (e) { return; }
  }
  const line = nyxPattern(pattern);
  nyxRewrite(urlPattern, (text) => {
    if (!text.startsWith('#EXTM3U')) return null;
    if (whole) return text.replace(whole, '');
    const lines = text.split('\n');
    const out = [];
    for (let i = 0; i < lines.length; i++) {
      const l = lines[i];
      if (l === '' || !line.test(l)) { out.push(l); continue; }
      if (l.startsWith('#EXTINF')) { i++; continue; }
      if (!l.startsWith('#') && out.length && out[out.length - 1].startsWith('#EXTINF')) out.pop();
    }
    return out.join('\n');
  });
}

/// xml-prune.js deps=nyx-rewrite.fn,nyx-pattern.fn
function xmlPrune(selector, needle, urlPattern) {
  // VAST / VMAP / MPD : éléments publicitaires retirés de la réponse XML.
  // `needle` : sélecteur (ou texte) qui doit être présent pour agir.
  if (!selector) return;
  const xpath = /^xpath\((.+)\)$/.exec(selector);
  const need = needle ? String(needle) : '';
  nyxRewrite(urlPattern, (text) => {
    if (!/^\s*</.test(text)) return null;
    const doc = new DOMParser().parseFromString(text, 'text/xml');
    if (doc.getElementsByTagName('parsererror').length) return null;
    if (need) {
      let hit = null;
      try { hit = doc.querySelector(need); } catch (e) { }
      if (!hit && !text.includes(need)) return null;
    }
    let nodes = [];
    if (xpath) {
      const r = doc.evaluate(xpath[1], doc, null, 7, null);
      for (let i = 0; i < r.snapshotLength; i++) nodes.push(r.snapshotItem(i));
    } else {
      nodes = Array.from(doc.querySelectorAll(selector));
    }
    if (!nodes.length) return null;
    for (const n of nodes) {
      if (n.nodeType === 2) { if (n.ownerElement) n.ownerElement.removeAttribute(n.name); }
      else if (n.parentNode) n.parentNode.removeChild(n);
    }
    return new XMLSerializer().serializeToString(doc);
  });
}

/// spoof-css.js
function spoofCss(selector) {
  // getComputedStyle ment pour les éléments visés (appâts anti-bloqueur
  // masqués : « display », « visibility », « height »…).
  if (!selector) return;
  const pairs = Array.prototype.slice.call(arguments, 1);
  const table = Object.create(null);
  for (let i = 0; i + 1 < pairs.length; i += 2) {
    const k = String(pairs[i]).trim();
    if (k && k[0] !== '_') {
      table[k] = String(pairs[i + 1]);
      table[k.replace(/-([a-z])/g, (_, c) => c.toUpperCase())] = String(pairs[i + 1]);
    }
  }
  window.getComputedStyle = new Proxy(window.getComputedStyle, {
    apply(target, self, args) {
      const style = Reflect.apply(target, self, args);
      let hit = false;
      try { hit = args[0] instanceof Element && args[0].matches(selector); } catch (e) { }
      if (!hit) return style;
      return new Proxy(style, {
        get(t, prop) {
          if (prop === 'getPropertyValue') {
            return (name) => (Object.prototype.hasOwnProperty.call(table, name) ? table[name] : t.getPropertyValue(name));
          }
          if (typeof prop === 'string' && Object.prototype.hasOwnProperty.call(table, prop)) return table[prop];
          const v = t[prop];
          return typeof v === 'function' ? v.bind(t) : v;
        },
      });
    },
  });
}

/// prevent-innerHTML.js deps=nyx-pattern.fn
function preventInnerHTML(selector, pattern) {
  const p = nyxPattern(pattern);
  const desc = Object.getOwnPropertyDescriptor(Element.prototype, 'innerHTML');
  if (!desc || !desc.set) return;
  Object.defineProperty(Element.prototype, 'innerHTML', {
    configurable: true,
    enumerable: desc.enumerable,
    get: desc.get,
    set(v) {
      let hit = false;
      try { hit = (!selector || this.matches(selector)) && p.test(v); } catch (e) { }
      if (!hit) desc.set.call(this, v);
    },
  });
}

/// call-nothrow.js deps=nyx-chain.fn
function callNothrow(chain) {
  if (!chain) return;
  const wrap = (fn) => (typeof fn !== 'function' ? fn : new Proxy(fn, {
    apply(target, self, args) { try { return Reflect.apply(target, self, args); } catch (e) { return undefined; } },
  }));
  nyxChain(chain, (owner, prop) => {
    let value = wrap(owner[prop]);
    try {
      Object.defineProperty(owner, prop, { configurable: true, get() { return value; }, set(v) { value = wrap(v); } });
    } catch (e) { }
  });
}

/// disable-newtab-links.js
function disableNewtabLinks() {
  document.addEventListener('click', (ev) => {
    const a = ev.target && ev.target.closest ? ev.target.closest('a[target]') : null;
    if (!a) return;
    const t = (a.getAttribute('target') || '').toLowerCase();
    if (t === '' || t === '_self' || t === '_top' || t === '_parent') return;
    ev.preventDefault();
    ev.stopPropagation();
  }, true);
}

/// window-close-if.js close-window.js window.close-if.js deps=nyx-pattern.fn
function windowCloseIf(pattern) {
  const s = String(pattern || '');
  const full = /^\/.+\/[gimsu]*$/.test(s);
  const target = full ? location.href : location.pathname + location.search;
  if (s === '' || nyxPattern(s).test(target)) { try { window.close(); } catch (e) { } }
}

/// window.name-defuser.js
function windowNameDefuser() {
  if (window === window.top) { try { window.name = ''; } catch (e) { } }
}

/// alert-buster.js
function alertBuster() {
  window.alert = new Proxy(window.alert, { apply(t, self, args) { try { console.info(args[0]); } catch (e) { } } });
}

/// prevent-dialog.js deps=nyx-dom.fn
function preventDialog(selector) {
  const sel = selector ? 'dialog:is(' + selector + ')' : 'dialog';
  nyxOnDom(() => {
    for (const d of document.querySelectorAll(sel)) { try { if (d.open) d.close(); } catch (e) { } }
  });
}

/// prevent-canvas.js deps=nyx-pattern.fn
function preventCanvas(contextType) {
  const p = nyxPattern(contextType);
  const proto = HTMLCanvasElement.prototype;
  proto.getContext = new Proxy(proto.getContext, {
    apply(target, self, args) { return p.test(args[0]) ? null : Reflect.apply(target, self, args); },
  });
}

/// evaldata-prune.js deps=nyx-prune.fn
function evaldataPrune(props, required) {
  const prune = nyxPruner(props, required);
  if (!prune) return;
  window.eval = new Proxy(window.eval, {
    apply(target, self, args) {
      const r = Reflect.apply(target, self, args);
      return r !== null && typeof r === 'object' ? prune(r) : r;
    },
  });
}

/// prevent-navigation.js deps=nyx-pattern.fn
function preventNavigation(pattern) {
  // API Navigation (Chromium 102+) : navigations de la page vers une URL
  // visée annulées. « location.href » = la page elle-même (rechargement).
  if (!window.navigation || !pattern) return;
  const s = String(pattern);
  const here = location.href;
  const p = nyxPattern(s);
  window.navigation.addEventListener('navigate', (ev) => {
    if (!ev.cancelable) return;
    const url = ev.destination && ev.destination.url;
    if (s === 'location.href' ? url === here : p.test(url)) ev.preventDefault();
  });
}

/// set-cookie-reload.js deps=nyx-cookie.fn
function setCookieReload(name, value, path) {
  const ok = /^(true|false|yes|no|y|n|ok|accept|reject|allow|deny|on|off|necessary|required|essential|nonessential|hide|-?\d{1,5})$/i;
  if (!name || !ok.test(String(value))) return;
  const key = encodeURIComponent(name) + '=';
  const had = document.cookie.split(';').some((c) => c.trim().startsWith(key));
  nyxCookie(name, value, path);
  // Une seule fois : au rechargement, le cookie est déjà là.
  if (!had && document.cookie.split(';').some((c) => c.trim().startsWith(key))) {
    try { location.reload(); } catch (e) { }
  }
}

/// fingerprint2.js
function fingerprint2() {
  // Substitut de fingerprintjs2 : rien n'est calculé.
  const later = (f, ...a) => setTimeout(() => { try { f(...a); } catch (e) { } }, 1);
  const Fake = function () { };
  Fake.get = function (o, cb) { later(typeof o === 'function' ? o : cb, []); };
  Fake.getV18 = Fake.get;
  Fake.getPromise = () => Promise.resolve([]);
  Fake.x64hash128 = () => '';
  Fake.prototype = { get(cb) { later(cb, '', []); } };
  try { Object.defineProperty(window, 'Fingerprint2', { value: Fake }); } catch (e) { }
}

/// fingerprint3.js
function fingerprint3() {
  const agent = { get: () => Promise.resolve({ visitorId: '', components: {}, confidence: { score: 0 } }) };
  try { Object.defineProperty(window, 'FingerprintJS', { value: { load: () => Promise.resolve(agent), hashComponents: () => '' } }); } catch (e) { }
}
