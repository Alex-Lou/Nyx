/*
 * NyxGuard (extension) — lecture des listes Adblock Plus / uBlock Origin et
 * conversion en règles declarativeNetRequest (DNR).
 *
 * Un seul fichier, pur (aucune E/S), partagé par :
 *   • la construction (`extension/build.mjs`, Node) : listes → jeux de
 *     règles statiques + données cosmétiques + scriptlets par site ;
 *   • l'extension elle-même : règles perso de l'utilisateur et mise à jour
 *     des listes (règles dynamiques, cosmétique), toujours analysées
 *     localement — une liste est une donnée, jamais du code.
 *
 * Sémantique suivie : celle de uBlock Origin (comme le moteur `adblock` de
 * Nyx), traduite au plus près dans ce que DNR sait exprimer. Ce qui ne se
 * traduit pas est écarté AVEC une raison (journal de construction).
 *
 * Priorités DNR (la plus haute gagne ; à égalité : allow > allowAllRequests
 * > block > redirect) :
 *   1  blocage ordinaire
 *   2  exception `@@`, exception `$document` (allowAllRequests),
 *      substitution `$redirect=` (bat le blocage, perd contre l'exception)
 *   3  `$important` (bat les exceptions des listes)
 *   40 blocage perso de l'utilisateur · 50 exception perso
 *   100 site en pause (allowAllRequests)
 */
(function (root) {
  'use strict';

  const P = Object.freeze({ BLOCK: 1, ALLOW: 2, REDIRECT: 2, IMPORTANT: 3, USER_BLOCK: 40, USER_ALLOW: 50, PAUSE: 100 });

  // TLD courants pour les entités `site.*` (DNR ne connaît pas les jokers
  // de domaine) : une règle `google.*##…` vaut pour ces variantes.
  const ENTITY_TLDS = [
    'com', 'net', 'org', 'fr', 'de', 'it', 'es', 'nl', 'be', 'ch', 'at', 'co.uk', 'uk', 'ie', 'pt', 'pl', 'cz', 'sk',
    'se', 'no', 'dk', 'fi', 'gr', 'hu', 'ro', 'bg', 'hr', 'si', 'lt', 'lv', 'ee', 'ru', 'ua', 'tr', 'ca', 'us',
    'com.br', 'br', 'mx', 'com.mx', 'ar', 'com.ar', 'cl', 'co', 'pe', 'jp', 'co.jp', 'kr', 'co.kr', 'cn', 'tw',
    'com.tw', 'hk', 'in', 'co.in', 'id', 'co.id', 'my', 'sg', 'ph', 'th', 'vn', 'au', 'com.au', 'nz', 'co.nz',
    'za', 'co.za', 'eu', 'io', 'tv', 'me', 'cc', 'to', 'ws', 'info', 'biz', 'xyz', 'top', 'site', 'online',
    'live', 'club', 'pro', 'lol', 'ink', 'link', 'click', 'cam', 'is', 'lu', 'li', 'ma', 'dz', 'tn',
  ];

  // Types de ressource : option de liste → type DNR.
  const TYPE_MAP = {
    script: 'script', image: 'image', stylesheet: 'stylesheet', css: 'stylesheet',
    object: 'object', 'object-subrequest': 'object', xmlhttprequest: 'xmlhttprequest', xhr: 'xmlhttprequest',
    subdocument: 'sub_frame', frame: 'sub_frame', ping: 'ping', beacon: 'ping',
    websocket: 'websocket', font: 'font', media: 'media', other: 'other',
    document: 'main_frame', doc: 'main_frame',
  };
  const ALL_TYPES = ['main_frame', 'sub_frame', 'stylesheet', 'script', 'image', 'font', 'object',
    'xmlhttprequest', 'ping', 'media', 'websocket', 'other'];
  const SUB_TYPES = ALL_TYPES.filter((t) => t !== 'main_frame');

  // Options sans équivalent DNR (ou hors de la mission « protection
  // seulement ») : la règle entière est écartée, raison journalisée.
  const UNSUPPORTED = new Set([
    'csp', 'permissions', 'header', 'replace', 'urlskip', 'uritransform', 'urltransform', 'cname',
    'redirect-rule', 'webrtc', 'genericblock', 'ipaddress', 'app', 'network', 'extension', 'content',
    'jsinject', 'stealth', 'cookie', 'hls', 'jsonprune', 'xmlprune', 'inline-script', 'inline-font',
    'webtransport', 'responseheader', 'referrerpolicy', 'reason', 'urlblock', 'sitekey', 'rewrite-ignored',
  ]);

  const PROCEDURAL_OPS = ['has-text', 'upward', 'xpath', 'matches-css', 'matches-css-before', 'matches-css-after',
    'min-text-length', 'matches-path', 'matches-attr', 'remove', 'style', 'remove-attr', 'remove-class',
    // reconnus pour être écartés proprement :
    'watch-attr', 'matches-prop', 'shadow', 'others', 'matches-media', 'if-not', 'nth-ancestor', 'contains',
    '-abp-has', '-abp-contains', '-abp-properties', 'if'];

  // ── Petites aides ───────────────────────────────────────────────────────
  // cyrb53 : empreinte 53 bits, stable, suffisante pour reconnaître une
  // règle d'une version de liste à l'autre (mise à jour).
  function hash(str) {
    let h1 = 0xdeadbeef, h2 = 0x41c6ce57;
    for (let i = 0; i < str.length; i++) {
      const ch = str.charCodeAt(i);
      h1 = Math.imul(h1 ^ ch, 2654435761);
      h2 = Math.imul(h2 ^ ch, 1597334677);
    }
    h1 = Math.imul(h1 ^ (h1 >>> 16), 2246822507) ^ Math.imul(h2 ^ (h2 >>> 13), 3266489909);
    h2 = Math.imul(h2 ^ (h2 >>> 16), 2246822507) ^ Math.imul(h1 ^ (h1 >>> 13), 3266489909);
    return (4294967296 * (2097151 & h2) + (h1 >>> 0)).toString(36);
  }

  const HOST_RE = /^[a-z0-9_](?:[a-z0-9_-]*[a-z0-9_])?(?:\.[a-z0-9_](?:[a-z0-9_-]*[a-z0-9_])?)*$/;

  // Nom d'hôte en ASCII minuscule (punycode pour les IDN), ou null.
  function asciiHost(h) {
    h = String(h || '').trim().toLowerCase().replace(/\.$/, '');
    if (!h) return null;
    if (!/^[\x21-\x7e]*$/.test(h)) {
      try { h = new URL('http://' + h + '/').hostname; } catch (e) { return null; }
    }
    return HOST_RE.test(h) ? h : null;
  }

  // `a.com|~b.com|google.*` → { inc, exc, bad }. Les entités sont
  // développées pour DNR (qui ne connaît pas les jokers) ; côté page
  // (`keep`), elles restent `google.*` et hostChain() les retrouve, au lieu
  // de recopier chaque règle pour 90 extensions de pays.
  function domainList(text, sep, keep) {
    const inc = [], exc = [];
    let bad = '';
    for (let d of String(text).split(sep)) {
      d = d.trim();
      if (!d) continue;
      let neg = false;
      if (d.startsWith('~')) { neg = true; d = d.slice(1); }
      if (d.startsWith('/') && d.endsWith('/') && d.length > 2) { bad = 'domaine en expression régulière'; continue; }
      // Adresse IPv6 littérale : sans objet pour DNR, ignorée.
      if (d.startsWith('[')) continue;
      let hosts;
      if (d.endsWith('.*')) {
        const base = asciiHost(d.slice(0, -2));
        if (!base) { bad = 'domaine invalide'; continue; }
        hosts = keep ? [base + '.*'] : ENTITY_TLDS.map((t) => base + '.' + t);
      } else {
        const h = asciiHost(d.replace(/^\*\./, ''));
        if (!h) { bad = 'domaine invalide'; continue; }
        hosts = [h];
      }
      (neg ? exc : inc).push(...hosts);
    }
    return { inc: uniq(inc), exc: uniq(exc), bad };
  }

  function uniq(a) { return Array.from(new Set(a)); }

  // ── Pré-traitement (`!#if` de uBlock Origin) ────────────────────────────
  // Jetons vrais : ceux du navigateur visé (env_chromium / env_firefox),
  // env_mv3, ext_ublock. Tout autre jeton est faux (comme Nyx).
  function evalCondition(expr, env) {
    return expr.split('||').some((conj) => conj.split('&&').every((atom) => {
      atom = atom.trim().replace(/^\(+|\)+$/g, '');
      let neg = false;
      while (atom.startsWith('!')) { neg = !neg; atom = atom.slice(1).trim(); }
      return env.has(atom) !== neg;
    }));
  }

  function preprocess(text, envTokens) {
    const env = envTokens instanceof Set ? envTokens : new Set(envTokens || []);
    if (text.indexOf('!#if') < 0) return text.split(/\r?\n/);
    const out = [];
    const stack = []; // [actif, parentActif]
    const active = () => !stack.length || stack[stack.length - 1][0];
    for (const line of text.split(/\r?\n/)) {
      const t = line.trimStart();
      if (t.startsWith('!#if ')) {
        const parent = active();
        stack.push([parent && evalCondition(t.slice(5), env), parent]);
        continue;
      }
      if (t.startsWith('!#else')) {
        const top = stack[stack.length - 1];
        if (top) top[0] = top[1] && !top[0];
        continue;
      }
      if (t.startsWith('!#endif')) { stack.pop(); continue; }
      if (active()) out.push(line);
    }
    return out;
  }

  // ── Classement d'une ligne ──────────────────────────────────────────────
  const COSMETIC_RE = /^(.*?)(##|#@#|#\?#|#@\?#|#\$#|#@\$#|#%#|#@%#|\$\$|\$@\$)(.*)$/;

  function classify(line) {
    const t = line.trim();
    if (!t || t.startsWith('!') || t.startsWith('[') || (t.startsWith('#') && !t.startsWith('##') && !t.startsWith('#@#') && !t.startsWith('#?#') && !t.startsWith('#@?#') && !t.startsWith('#$#') && !t.startsWith('#%#'))) {
      return { kind: 'comment' };
    }
    const m = COSMETIC_RE.exec(t);
    // `##` doit précéder toute option réseau : `||a.com^$domain=x##y` n'existe
    // pas, mais une URL contenant `#` dans un motif réseau oui.
    if (m && /^[a-z0-9.*~,_\-\u0080-\uffff]*$/i.test(m[1]) && !/\*(?![,.]|$)/.test(m[1])) {
      return { kind: 'cosmetic', domains: m[1], sep: m[2], body: m[3] };
    }
    return { kind: 'network', text: t };
  }

  // ── Filtres réseau ──────────────────────────────────────────────────────
  // Position du `$` des options (le plus à droite dont la suite ressemble à
  // une liste d'options) ; -1 sans option.
  const KNOWN_OPTIONS = new Set(Object.keys(TYPE_MAP).concat(Array.from(UNSUPPORTED), [
    'third-party', '3p', 'first-party', '1p', 'strict3p', 'strict1p', 'important', 'match-case', 'popup', 'popunder',
    'all', 'domain', 'from', 'to', 'denyallow', 'method', 'redirect', 'rewrite', 'empty', 'mp4', 'removeparam',
    'queryprune', 'badfilter', 'elemhide', 'ehide', 'generichide', 'ghide', 'specifichide', 'shide', 'webrtc',
  ]));
  function looksLikeOptions(rest) {
    return splitOptions(rest).every((o) => {
      const m = /^~?([a-z0-9_-]+)(?:=|$)/i.exec(o);
      return m && KNOWN_OPTIONS.has(m[1].toLowerCase());
    });
  }
  function optionsStart(body) {
    let from = body.length;
    while (from > 0) {
      const i = body.lastIndexOf('$', from - 1);
      if (i < 0) return -1;
      const rest = body.slice(i + 1);
      if (/^~?[a-z0-9_-]+(?:=|,|$)/i.test(rest) && looksLikeOptions(rest)) return i;
      // Option inconnue mais bien formée hors d'une regex : options quand même
      // (la règle sera écartée avec sa raison).
      const wellFormed = /^~?[a-z0-9_-]+(?:=[^,]*)?(?:,~?[a-z0-9_-]+(?:=[^,]*)?)*$/i.test(rest);
      if (wellFormed && (!body.startsWith('/') || body.slice(0, i).endsWith('/'))) return i;
      from = i;
    }
    return -1;
  }

  function splitOptions(s) {
    const out = [];
    let cur = '', re = false;
    for (let i = 0; i < s.length; i++) {
      const c = s[i];
      if (c === '/' && (cur.endsWith('=') || re)) re = !re;
      if (c === ',' && !re) { out.push(cur); cur = ''; continue; }
      if (c === '\\' && i + 1 < s.length) { cur += c + s[++i]; continue; }
      cur += c;
    }
    out.push(cur);
    return out.map((o) => o.trim()).filter(Boolean);
  }

  // Analyse une ligne réseau en un filtre neutre, ou { skip: raison }.
  function parseNetwork(line) {
    let body = line.trim();
    const f = {
      raw: body, exception: false, pattern: '', regex: null, important: false, matchCase: false,
      party: '', types: [], notTypes: [], popup: false, domains: null, to: null, denyallow: null,
      methods: null, redirect: null, removeparam: null, badfilter: false, cosmeticException: null,
      document: false, all: false,
    };
    if (body.startsWith('@@')) { f.exception = true; body = body.slice(2); }
    const at = optionsStart(body);
    let opts = [];
    if (at >= 0) { opts = splitOptions(body.slice(at + 1)); body = body.slice(0, at); }
    for (let o of opts) {
      let neg = false;
      if (o.startsWith('~')) { neg = true; o = o.slice(1); }
      const eq = o.indexOf('=');
      const name = (eq >= 0 ? o.slice(0, eq) : o).toLowerCase();
      const value = eq >= 0 ? o.slice(eq + 1) : '';
      if (TYPE_MAP[name] && !value) {
        const t = TYPE_MAP[name];
        if (t === 'main_frame' && !neg) f.document = true;
        (neg ? f.notTypes : f.types).push(t);
        continue;
      }
      switch (name) {
        case 'third-party': case '3p': f.party = neg ? 'first' : 'third'; break;
        case 'first-party': case '1p': f.party = neg ? 'third' : 'first'; break;
        case 'strict3p': f.party = 'third'; break;
        case 'strict1p': f.party = 'first'; break;
        case 'important': f.important = true; break;
        case 'match-case': f.matchCase = true; break;
        case 'popup': case 'popunder': f.popup = true; break;
        case 'all': f.all = true; break;
        case 'domain': case 'from': f.domains = domainList(value, '|'); break;
        case 'to': f.to = domainList(value, '|'); break;
        case 'denyallow': f.denyallow = domainList(value, '|'); break;
        case 'method': {
          const inc = [], exc = [];
          for (let m of value.toLowerCase().split('|')) {
            const n = m.startsWith('~');
            m = m.replace(/^~/, '');
            if (!/^(connect|delete|get|head|options|patch|post|put|other)$/.test(m)) return { skip: 'méthode inconnue' };
            (n ? exc : inc).push(m);
          }
          f.methods = { inc, exc };
          break;
        }
        case 'redirect': case 'rewrite':
          f.redirect = value.replace(/^abp-resource:/, '').replace(/:\d+$/, '');
          break;
        case 'empty': f.redirect = 'empty'; break;
        case 'mp4': f.redirect = 'noop-1s.mp4'; break;
        case 'removeparam': case 'queryprune':
          f.removeparam = value;
          if (neg) return { skip: 'removeparam négatif' };
          break;
        case 'badfilter': f.badfilter = true; break;
        case 'elemhide': case 'ehide': f.cosmeticException = 'elemhide'; break;
        case 'generichide': case 'ghide': f.cosmeticException = 'generichide'; break;
        case 'specifichide': case 'shide': f.cosmeticException = 'specifichide'; break;
        default:
          if (UNSUPPORTED.has(name)) return { skip: 'option $' + name + ' sans équivalent DNR' };
          return { skip: 'option inconnue $' + name };
      }
    }
    // Motif.
    if (body.length > 2 && body.startsWith('/') && body.endsWith('/')) {
      f.regex = body.slice(1, -1);
    } else {
      // uBO : une ligne qui n'est qu'un nom d'hôte vaut `||hôte^`.
      if (!opts.length && !f.exception && /^[a-z0-9][a-z0-9.-]*\.[a-z]{2,}$/i.test(body) && !/^\d+\.\d+\.\d+\.\d+$/.test(body)) {
        body = '||' + body + '^';
      }
      f.pattern = body === '*' ? '' : body;
    }
    return f;
  }

  // Le motif `||hôte^` (éventuellement `^*`), fusionnable en requestDomains.
  function hostOnly(pattern) {
    const m = /^\|\|([^/^*|?:#]+)\^\*?$/.exec(pattern);
    return m ? asciiHost(m[1]) : null;
  }

  // Expression régulière acceptable par RE2 (moteur de Chrome) : ni
  // anticipation, ni rétro-référence, ni drapeaux en ligne exotiques.
  function regexProblem(re) {
    if (re.length > 1500) return 'expression régulière trop longue';
    if (/\(\?[=!<]/.test(re)) return 'expression régulière avec anticipation (RE2)';
    if (/\\[1-9]/.test(re)) return 'expression régulière avec rétro-référence (RE2)';
    if (/\(\?[a-z]*:|\(\?>/.test(re) && !/\(\?:/.test(re)) return 'groupe RE2 non pris en charge';
    if (/[^\x20-\x7e]/.test(re)) return 'expression régulière non ASCII';
    try { new RegExp(re); } catch (e) { return 'expression régulière invalide'; }
    return '';
  }

  function cleanUrlFilter(p, matchCase) {
    if (!p) return { value: '' };
    if (/[^\x20-\x7e]/.test(p)) {
      // Domaine IDN en tête : punycode ; ailleurs, non représentable.
      const m = /^\|\|([^/^*|?:#]+)(.*)$/.exec(p);
      const h = m && asciiHost(m[1]);
      if (!h || /[^\x20-\x7e]/.test(m[2])) return { problem: 'motif non ASCII' };
      p = '||' + h + m[2];
    }
    if (p.startsWith('||*')) p = p.slice(2);
    const lead = p.startsWith('||') ? 2 : p.startsWith('|') ? 1 : 0;
    if (p.slice(lead, p.length > lead && p.endsWith('|') ? -1 : undefined).includes('|')) return { problem: 'barre « | » au milieu du motif' };
    // Un motif d'un ou deux caractères attrape tout : écarté.
    const core = p.replace(/^\|\|?|\|$|\^|\*/g, '');
    if (core.length < 3 && !p.startsWith('||')) return { problem: 'motif trop court' };
    return { value: matchCase ? p : p.toLowerCase() };
  }

  /**
   * Filtre neutre → { rule, merge } (règle DNR sans id) ou { skip },
   * { popup }, { cosmeticException }. `ctx.redirects` : ressources de
   * substitution disponibles (nom ou alias → chemin dans l'extension).
   */
  function toDnr(f, ctx) {
    if (f.skip) return f;
    const out = {};
    if (f.cosmeticException) {
      if (!f.exception) return { skip: 'option cosmétique hors exception' };
      const h = hostOnly(f.pattern);
      const hosts = h ? [h] : (f.domains && !f.pattern ? f.domains.inc : []);
      if (!hosts.length) return { skip: 'exception cosmétique sans domaine' };
      return { cosmeticException: { what: f.cosmeticException, hosts } };
    }
    // Types.
    let types = uniq(f.types);
    const notTypes = uniq(f.notTypes);
    if (f.all) types = uniq(types.concat(ALL_TYPES));
    let popup = f.popup || f.all;
    if (f.popup && !types.length && !f.all) {
      // Règle « popup » seule : liste des domaines de fenêtres-pièges.
      const h = hostOnly(f.pattern);
      if (f.exception) return { skip: 'exception $popup (fenêtres gérées par la page)' };
      if (h && !f.domains) return { popup: [h] };
      return { skip: 'règle $popup non réductible à un domaine' };
    }
    // Nyx ne bloque jamais une page demandée (adresse tapée, lien) avec les
    // listes publicitaires : `main_frame` retiré des blocages.
    if (!f.exception && types.includes('main_frame')) {
      types = types.filter((t) => t !== 'main_frame');
      if (!types.length) return f.document && hostOnly(f.pattern) && !f.domains ? { popup: [hostOnly(f.pattern)] } : { skip: 'blocage de page entière (jamais une page demandée)' };
    }
    const cond = {};
    // Motif.
    let merge = null;
    if (f.regex !== null) {
      const problem = regexProblem(f.regex);
      if (problem) return { skip: problem };
      // Verdict du vrai moteur (isRegexSupported, à la construction) : une
      // seule expression refusée empêcherait Chrome de charger l'extension.
      if (ctx && ctx.regex) {
        if (ctx.regex.refused.has(f.regex)) return { skip: 'expression régulière refusée par Chrome (' + ctx.regex.refused.get(f.regex) + ')' };
        ctx.regex.seen.set(f.regex, !!f.matchCase);
      }
      cond.regexFilter = f.regex;
    } else {
      const h = hostOnly(f.pattern);
      if (h && !f.to) {
        merge = h;
      } else {
        const u = cleanUrlFilter(f.pattern, f.matchCase);
        if (u.problem) return { skip: u.problem };
        if (u.value) cond.urlFilter = u.value;
      }
    }
    if (cond.urlFilter || cond.regexFilter) cond.isUrlFilterCaseSensitive = !!f.matchCase;
    if (f.domains) {
      if (f.domains.bad && !f.domains.inc.length) return { skip: f.domains.bad };
      if (f.domains.bad) return { skip: f.domains.bad };
      if (f.domains.inc.length) cond.initiatorDomains = f.domains.inc;
      if (f.domains.exc.length) cond.excludedInitiatorDomains = f.domains.exc;
    }
    if (f.to) {
      if (f.to.bad) return { skip: f.to.bad };
      if (f.to.inc.length) cond.requestDomains = f.to.inc;
      if (f.to.exc.length) cond.excludedRequestDomains = f.to.exc;
    }
    if (f.denyallow) {
      if (f.denyallow.bad || !f.denyallow.inc.length) return { skip: 'denyallow invalide' };
      cond.excludedRequestDomains = uniq((cond.excludedRequestDomains || []).concat(f.denyallow.inc));
    }
    if (f.party) cond.domainType = f.party === 'third' ? 'thirdParty' : 'firstParty';
    if (f.methods) {
      if (f.methods.inc.length) cond.requestMethods = f.methods.inc;
      if (f.methods.exc.length) cond.excludedRequestMethods = f.methods.exc;
    }
    // Action.
    let action;
    let priority;
    if (f.exception) {
      if (f.removeparam !== null) return { skip: 'exception $removeparam' };
      if (f.redirect !== null) return { skip: 'exception $redirect' };
      if (f.document || (types.length === 1 && types[0] === 'main_frame')) {
        action = { type: 'allowAllRequests' };
        types = ['main_frame', 'sub_frame'];
      } else {
        action = { type: 'allow' };
      }
      priority = f.important ? P.IMPORTANT : P.ALLOW;
    } else if (f.removeparam !== null) {
      const v = f.removeparam;
      if (v.startsWith('/')) return { skip: 'removeparam en expression régulière' };
      if (v && !/^[\w.\-[\]%]+$/.test(v)) return { skip: 'removeparam : nom de paramètre inattendu' };
      action = { type: 'redirect', redirect: { transform: v ? { queryTransform: { removeParams: [v] } } : { query: '' } } };
      if (!types.length && !notTypes.length) types = ['main_frame', 'sub_frame', 'xmlhttprequest'];
      // Sans motif : seulement les adresses qui portent le paramètre.
      if (v && !merge && !cond.urlFilter && !cond.regexFilter) {
        cond.urlFilter = v.toLowerCase() + '=';
        cond.isUrlFilterCaseSensitive = false;
      }
      priority = P.BLOCK;
    } else if (f.redirect !== null && f.redirect !== 'none') {
      const path = ctx && ctx.redirects ? ctx.redirects[f.redirect] || ctx.redirects[f.redirect.replace(/\.js$/, '')] : null;
      if (path) {
        action = { type: 'redirect', redirect: { extensionPath: path } };
        priority = f.important ? P.IMPORTANT : P.REDIRECT;
      } else {
        action = { type: 'block' };
        priority = f.important ? P.IMPORTANT : P.BLOCK;
        out.note = 'redirection inconnue → blocage simple';
      }
    } else {
      action = { type: 'block' };
      priority = f.important ? P.IMPORTANT : P.BLOCK;
    }
    if (types.length) cond.resourceTypes = types;
    else if (notTypes.length) cond.excludedResourceTypes = uniq(notTypes.concat(action.type === 'allowAllRequests' ? [] : ['main_frame']));
    // Garde-fou : un blocage sans aucune condition bloquerait tout.
    if (action.type !== 'allow' && action.type !== 'allowAllRequests' && !merge && !cond.urlFilter && !cond.regexFilter &&
        !cond.initiatorDomains && !cond.requestDomains) {
      return { skip: 'règle trop large (aucun motif ni domaine)' };
    }
    if (action.type === 'allowAllRequests' && !merge && !cond.urlFilter && !cond.regexFilter && !cond.requestDomains && !cond.initiatorDomains) {
      return { skip: 'exception de page sans domaine' };
    }
    if (action.type === 'allowAllRequests' && cond.initiatorDomains && !merge && !cond.urlFilter) {
      // `@@$document,domain=x` : la page x entière.
      cond.requestDomains = cond.initiatorDomains;
      delete cond.initiatorDomains;
    }
    out.rule = { priority, action, condition: cond };
    out.merge = merge;
    if (popup && !f.exception) {
      const h = hostOnly(f.pattern);
      if (h && !f.domains) out.popup = [h];
    }
    return out;
  }

  // ── Filtres cosmétiques ─────────────────────────────────────────────────
  // Découpe un sélecteur étendu en étapes (format du moteur procédural de
  // NyxGuard, le même que `assets/nyxguard/content.js`). null = CSS pur.
  function proceduralSteps(sel) {
    const steps = [];
    let css = '', depth = 0, quote = '', bracket = 0, found = false, action = null;
    let i = 0;
    const flushCss = () => { if (css.trim()) steps.push({ type: 'css-selector', arg: css.trim() }); css = ''; };
    while (i < sel.length) {
      const c = sel[i];
      if (quote) { css += c; if (c === '\\') { css += sel[++i] || ''; } else if (c === quote) quote = ''; i++; continue; }
      if (c === '"' || c === "'") { quote = c; css += c; i++; continue; }
      if (c === '[') bracket++;
      if (c === ']') bracket--;
      if (c === '(') depth++;
      if (c === ')') depth--;
      if (c === ':' && bracket === 0) {
        const m = /^:(-abp-[a-z]+|[a-z-]+)\(/.exec(sel.slice(i));
        if (m && depth === 0 && (m[1] === 'has' || m[1] === '-abp-has' || m[1] === 'if')) {
          // `:has(…)` qui contient un opérateur procédural : étape « has »
          // (sous-sélecteur évalué depuis chaque nœud) ; sinon CSS natif.
          let j = i + m[0].length, d = 1, q = '';
          for (; j < sel.length && d > 0; j++) {
            const x = sel[j];
            if (x === '\\') { j++; continue; }
            if (q) { if (x === q) q = ''; continue; }
            if (x === '"' || x === "'") { q = x; continue; }
            if (x === '(') d++;
            else if (x === ')') d--;
          }
          if (d !== 0) return { skip: 'parenthèses déséquilibrées' };
          const arg = sel.slice(i + m[0].length, j - 1);
          const inner = proceduralSteps(arg);
          if (inner === null) { css += ':has(' + arg + ')'; i = j; continue; }
          if (inner.skip) return inner;
          if (inner.action) return { skip: 'action dans :has()' };
          flushCss();
          steps.push({ type: 'has', arg: inner.selector });
          found = true;
          i = j;
          continue;
        }
        if (m && PROCEDURAL_OPS.includes(m[1])) {
          if (depth > 0) return { skip: 'opérateur procédural imbriqué' };
          // Argument équilibré.
          let j = i + m[0].length, d = 1, q = '';
          for (; j < sel.length && d > 0; j++) {
            const x = sel[j];
            if (x === '\\') { j++; continue; }
            if (q) { if (x === q) q = ''; continue; }
            if (x === '"' || x === "'") { if (m[1] !== 'has-text' && m[1] !== 'contains' && m[1] !== '-abp-contains') q = x; continue; }
            if (x === '(') d++;
            else if (x === ')') d--;
          }
          if (d !== 0) return { skip: 'parenthèses déséquilibrées' };
          let arg = sel.slice(i + m[0].length, j - 1);
          let op = m[1];
          i = j;
          found = true;
          if (op === '-abp-contains' || op === 'contains') op = 'has-text';
          if (op === 'nth-ancestor') op = 'upward';
          if (['watch-attr', 'matches-prop', 'shadow', 'others', 'matches-media', 'if-not', '-abp-properties'].includes(op)) {
            return { skip: 'opérateur :' + op + '() non pris en charge' };
          }
          if (op === 'remove' || op === 'style' || op === 'remove-attr' || op === 'remove-class') {
            if (sel.slice(i).trim()) return { skip: 'action suivie d\'un sélecteur' };
            if (op === 'style') {
              if (/[{}<\\]|url\(|@import|expression\(/i.test(arg)) return { skip: ':style() dangereux' };
            }
            action = { type: op, arg: op === 'remove' ? '' : arg.replace(/^["']|["']$/g, '') };
            continue;
          }
          flushCss();
          if (op === 'has-text' || op === 'matches-path' || op === 'matches-attr') arg = arg.replace(/^"(.*)"$/, '$1');
          if (op.startsWith('matches-css') && !/^\s*[\w-]+\s*:/.test(arg)) return { skip: ':matches-css() mal formé' };
          if (op === 'upward' && !arg.trim()) return { skip: ':upward() vide' };
          steps.push({ type: op, arg });
          continue;
        }
      }
      css += c;
      i++;
    }
    if (quote || depth !== 0 || bracket !== 0) return { skip: 'sélecteur mal formé' };
    if (!found) return null;
    flushCss();
    if (!steps.length) return { skip: 'sélecteur vide' };
    return { selector: steps, action };
  }

  function badCss(sel) {
    if (!sel || sel.length > 4000) return 'sélecteur vide ou trop long';
    if (/[{}]/.test(sel.replace(/"[^"]*"|'[^']*'/g, ''))) return 'accolade dans un sélecteur';
    if (/^\s*[>+~]/.test(sel)) return 'sélecteur relatif';
    if (/<\/?style|@import|expression\(/i.test(sel)) return 'sélecteur dangereux';
    let depth = 0, br = 0, q = '';
    for (let i = 0; i < sel.length; i++) {
      const c = sel[i];
      if (q) { if (c === '\\') i++; else if (c === q) q = ''; continue; }
      if (c === '"' || c === "'") q = c;
      else if (c === '(') depth++;
      else if (c === ')') depth--;
      else if (c === '[') br++;
      else if (c === ']') br--;
      if (depth < 0 || br < 0) return 'sélecteur mal formé';
    }
    if (depth || br || q) return 'sélecteur mal formé';
    return '';
  }

  // Clé d'index d'un sélecteur générique : `.classe` ou `#id` en tête.
  function genericKey(sel) {
    const m = /^([.#])((?:[\w-]|\\.)+)(.*)$/.exec(sel);
    if (!m) return null;
    const rest = m[3];
    // `.a , .b` : liste de sélecteurs → complexe.
    if (/,/.test(rest.replace(/\([^)]*\)|\[[^\]]*\]/g, ''))) return null;
    return { kind: m[1] === '.' ? 'c' : 'i', name: m[2].replace(/\\(.)/g, '$1') };
  }

  function parseScriptlet(body) {
    // `+js(nom, arg1, arg2)` — virgules échappées `\,`, arguments entre
    // guillemets acceptés.
    const m = /^\+js\(([\s\S]*)\)$/.exec(body.trim());
    if (!m) return null;
    const inner = m[1];
    if (!inner.trim()) return { name: '', args: [] };
    const parts = [];
    let cur = '', q = '';
    for (let i = 0; i < inner.length; i++) {
      const c = inner[i];
      if (c === '\\' && inner[i + 1] === ',') { cur += ','; i++; continue; }
      if (q) { if (c === q) q = ''; cur += c; continue; }
      if ((c === '"' || c === "'" || c === '`') && !cur.trim()) { q = c; cur += c; continue; }
      if (c === ',') { parts.push(cur); cur = ''; continue; }
      cur += c;
    }
    parts.push(cur);
    const args = parts.map((p) => {
      p = p.trim();
      const qm = /^(["'`])([\s\S]*)\1$/.exec(p);
      return qm ? qm[2] : p;
    });
    return { name: args.shift().replace(/\.js$/, ''), args };
  }

  /**
   * Lit une liste. Rend { network: [{f, line}], cosmetic: {...}, skipped:
   * [{line, reason}], badfilters: Set }.
   * Données cosmétiques (format compact, par liste) :
   *   g:  { c: {classe: [sél]}, i: {id: [sél]}, x: [sél complexes] }
   *   ge: [exceptions génériques `#@#sél`]
   *   s:  { hôte: [sél] }  e: { hôte: [sél] }  (exceptions)
   *   p:  { hôte: [json procédural] }
   *   gh / eh / sh : hôtes `$generichide` / `$elemhide` / `$specifichide`
   *   js: { hôte: [[nom, …args]] }  jx: { hôte: [nom ou ''] }
   */
  function parseList(text, opts) {
    opts = opts || {};
    const lines = preprocess(text, opts.env || []);
    const network = [];
    const skipped = [];
    const badfilters = new Set();
    const cos = { g: { c: {}, i: {}, x: [] }, ge: [], s: {}, e: {}, p: {}, gh: [], eh: [], sh: [], js: {}, jx: {} };
    const push = (map, key, v) => { (map[key] || (map[key] = [])).push(v); };
    const skip = (line, reason) => { skipped.push({ line, reason }); };
    for (const raw of lines) {
      const line = raw.trim();
      const c = classify(line);
      if (c.kind === 'comment') continue;
      if (c.kind === 'network') {
        if (line.length > 65536) { skip(line, 'ligne trop longue'); continue; }
        const f = parseNetwork(line);
        if (f.skip) { skip(line, f.skip); continue; }
        if (f.badfilter) { badfilters.add(normalizeBad(line)); continue; }
        network.push({ f, line });
        continue;
      }
      // Cosmétique.
      const { sep } = c;
      let body = c.body.trim();
      if (sep === '$$' || sep === '$@$') { skip(line, 'filtrage HTML (indisponible en MV3)'); continue; }
      if (sep === '#%#' || sep === '#@%#') { skip(line, 'script AdGuard (jamais de code des listes)'); continue; }
      if (sep === '#$#' || sep === '#@$#') { skip(line, 'injection CSS AdGuard'); continue; }
      const exception = sep === '#@#' || sep === '#@?#';
      const dl = c.domains ? domainList(c.domains, ',', true) : { inc: [], exc: [], bad: '' };
      if (dl.bad && !dl.inc.length && !dl.exc.length) { skip(line, dl.bad); continue; }
      if (body.startsWith('+js(')) {
        const s = parseScriptlet(body);
        if (!s) { skip(line, 'scriptlet mal formé'); continue; }
        if (exception) {
          if (!dl.inc.length) { skip(line, 'exception de scriptlet générique'); continue; }
          for (const h of dl.inc) push(cos.jx, h, s.name);
          continue;
        }
        if (!dl.inc.length) { skip(line, 'scriptlet générique (jamais partout)'); continue; }
        if (s.name.startsWith('trusted-')) { skip(line, 'scriptlet « trusted » (réservé à uBO)'); continue; }
        if (opts.knownScriptlet && !opts.knownScriptlet(s.name)) { skip(line, 'scriptlet inconnu de NyxGuard : ' + s.name); continue; }
        for (const h of dl.inc) push(cos.js, h, [s.name].concat(s.args));
        for (const h of dl.exc) push(cos.jx, h, s.name);
        continue;
      }
      if (body.startsWith('^')) { skip(line, 'filtrage HTML (indisponible en MV3)'); continue; }
      // ABP : `#?#` = sélecteur étendu ; uBO accepte les mêmes en `##`.
      const proc = proceduralSteps(body);
      if (proc && proc.skip) { skip(line, proc.skip); continue; }
      if (proc) {
        if (exception) {
          if (!dl.inc.length) { skip(line, 'exception procédurale générique'); continue; }
          for (const h of dl.inc) push(cos.e, h, body);
          continue;
        }
        if (!dl.inc.length) { skip(line, 'filtre procédural générique (trop coûteux partout)'); continue; }
        // Action de style pure sur un sélecteur CSS : feuille de style.
        let entry = Object.assign({ raw: body }, proc);
        if (proc.action && proc.action.type === 'style' && proc.selector.length === 1 && proc.selector[0].type === 'css-selector') {
          entry = { raw: body, css: proc.selector[0].arg, style: proc.action.arg };
        }
        const json = JSON.stringify(entry);
        for (const h of dl.inc) push(cos.p, h, json);
        for (const h of dl.exc) push(cos.e, h, body);
        continue;
      }
      // `sélecteur { propriétés }` : style injecté (forme AdGuard / ABP).
      const inj = /^([^{}]+?)\s*\{\s*([^{}]+?)\s*\}$/.exec(body);
      if (inj && !exception) {
        const style = inj[2];
        if (/[<\\]|url\(|@import|expression\(/i.test(style)) { skip(line, 'style dangereux'); continue; }
        if (badCss(inj[1])) { skip(line, badCss(inj[1])); continue; }
        if (!dl.inc.length) { skip(line, 'style générique (jamais partout)'); continue; }
        const json = JSON.stringify({ raw: body, css: inj[1], style });
        for (const h of dl.inc) push(cos.p, h, json);
        continue;
      }
      const bad = badCss(body);
      if (bad) { skip(line, bad); continue; }
      if (exception) {
        if (!dl.inc.length) { cos.ge.push(body); continue; }
        for (const h of dl.inc) push(cos.e, h, body);
        continue;
      }
      if (dl.inc.length) {
        for (const h of dl.inc) push(cos.s, h, body);
        for (const h of dl.exc) push(cos.e, h, body);
        continue;
      }
      // Générique (éventuellement avec des domaines exclus).
      const k = genericKey(body);
      if (k) push(cos.g[k.kind], k.name, body);
      else cos.g.x.push(body);
      for (const h of dl.exc) push(cos.e, h, body);
    }
    return { network, cosmetic: cos, skipped, badfilters };
  }

  // Forme normalisée pour `$badfilter` : options triées, sans badfilter.
  function normalizeBad(line) {
    let body = line.trim();
    let pre = '';
    if (body.startsWith('@@')) { pre = '@@'; body = body.slice(2); }
    const at = optionsStart(body);
    if (at < 0) return pre + body;
    const opts = splitOptions(body.slice(at + 1)).filter((o) => o !== 'badfilter').sort();
    return pre + body.slice(0, at) + (opts.length ? '$' + opts.join(',') : '');
  }

  // Ajoute les données cosmétiques `b` à `a` (même format).
  function mergeCosmetic(a, b) {
    const m = (x, y) => { for (const k in y) (x[k] || (x[k] = [])).push(...y[k]); };
    m(a.g.c, b.g.c); m(a.g.i, b.g.i); a.g.x.push(...b.g.x);
    a.ge.push(...b.ge); m(a.s, b.s); m(a.e, b.e); m(a.p, b.p);
    a.gh.push(...b.gh); a.eh.push(...b.eh); a.sh.push(...b.sh);
    m(a.js, b.js); m(a.jx, b.jx);
    return a;
  }

  function emptyCosmetic() {
    return { g: { c: {}, i: {}, x: [] }, ge: [], s: {}, e: {}, p: {}, gh: [], eh: [], sh: [], js: {}, jx: {} };
  }

  // Déduplique les tableaux d'une donnée cosmétique (sur place).
  function dedupeCosmetic(c) {
    const d = (map) => { for (const k in map) map[k] = uniq(map[k]); };
    d(c.g.c); d(c.g.i); c.g.x = uniq(c.g.x); c.ge = uniq(c.ge); d(c.s); d(c.e); d(c.p);
    c.gh = uniq(c.gh); c.eh = uniq(c.eh); c.sh = uniq(c.sh); d(c.jx);
    for (const k in c.js) {
      const seen = new Set();
      c.js[k] = c.js[k].filter((x) => { const s = JSON.stringify(x); if (seen.has(s)) return false; seen.add(s); return true; });
    }
    return c;
  }

  /**
   * Convertit des filtres réseau en règles DNR (sans id), fusionne les
   * blocages de domaines entiers en `requestDomains`, et rend aussi les
   * exceptions cosmétiques et les domaines de fenêtres-pièges.
   * entries : [{ f, line, list, category }]
   */
  function convertNetwork(entries, ctx) {
    const rules = [];      // { rule, line, list, category, kind }
    const skipped = [];
    const popups = new Set();
    const cosmeticExceptions = [];
    const groups = new Map(); // clé de fusion → { rule, hosts:Set, lines:[] }
    const bad = (ctx && ctx.badfilters) || new Set();
    for (const e of entries) {
      if (bad.size && bad.has(normalizeBad(e.line))) { skipped.push({ line: e.line, list: e.list, reason: 'annulée par $badfilter' }); continue; }
      const r = toDnr(e.f, ctx);
      if (r.skip) { skipped.push({ line: e.line, list: e.list, reason: r.skip }); continue; }
      if (r.popup) r.popup.forEach((h) => popups.add(h));
      if (r.cosmeticException) { cosmeticExceptions.push(Object.assign({ list: e.list }, r.cosmeticException)); continue; }
      if (!r.rule) continue;
      const kind = r.rule.action.type === 'allow' || r.rule.action.type === 'allowAllRequests' ? 'allow'
        : r.rule.condition.regexFilter ? 'regex'
          : r.merge ? 'domain' : r.rule.priority === P.IMPORTANT ? 'important' : 'pattern';
      if (r.merge) {
        const key = e.category + '|' + JSON.stringify([r.rule.action, r.rule.priority, r.rule.condition]);
        let g = groups.get(key);
        if (!g) {
          g = { rule: r.rule, hosts: new Set(), lines: [], list: e.list, category: e.category, kind };
          groups.set(key, g);
          rules.push(g);
        }
        g.hosts.add(r.merge);
        g.lines.push(e.line);
        continue;
      }
      rules.push({ rule: r.rule, line: e.line, list: e.list, category: e.category, kind, note: r.note });
    }
    for (const g of groups.values()) {
      // Un sous-domaine d'un domaine déjà présent est redondant.
      const hosts = Array.from(g.hosts).sort((a, b) => a.length - b.length);
      const set = new Set();
      for (const h of hosts) {
        let covered = false;
        for (let i = h.indexOf('.'); i >= 0; i = h.indexOf('.', i + 1)) {
          if (set.has(h.slice(i + 1))) { covered = true; break; }
        }
        if (!covered) set.add(h);
      }
      g.rule = Object.assign({}, g.rule, { condition: Object.assign({}, g.rule.condition, { requestDomains: Array.from(set).sort() }) });
      g.domains = set.size;
    }
    return { rules, skipped, popups, cosmeticExceptions };
  }

  // Utilité d'une règle, pour garder les plus utiles quand un jeu dépasse
  // son budget : exceptions (évitent la casse) > domaines entiers (une
  // règle, des milliers de domaines) > $important > motifs génériques >
  // motifs propres à un site > expressions régulières (budget séparé).
  function utility(r) {
    const c = r.rule.condition;
    switch (r.kind) {
      case 'allow': return 100;
      case 'domain': return 90;
      case 'important': return 80;
      case 'regex': return 10;
      default: {
        let s = c.initiatorDomains ? 40 : 60;
        if (c.domainType === 'thirdParty') s += 5;
        if (r.rule.action.type === 'redirect') s += 2;
        return s;
      }
    }
  }

  /**
   * Répartit les règles converties dans un jeu, sous budget. Rend
   * { rules: [règle DNR avec id], kept, dropped: [{line, reason}], regex }.
   */
  function packRuleset(items, budget, regexBudget, firstId) {
    const indexed = items.map((r, i) => ({ r, i, u: utility(r) }));
    indexed.sort((a, b) => b.u - a.u || a.i - b.i);
    const out = [];
    const dropped = [];
    const seen = new Map();
    let regex = 0, id = firstId || 1;
    for (const { r } of indexed) {
      const key = JSON.stringify(r.rule);
      if (seen.has(key)) { r.dupOf = seen.get(key); continue; }
      if (r.kind === 'regex') {
        if (regex >= regexBudget) { dropped.push({ line: r.line, list: r.list, reason: 'budget d\'expressions régulières atteint' }); continue; }
      }
      if (out.length >= budget) { dropped.push({ line: r.line || (r.lines || []).join(' '), list: r.list, reason: 'budget de règles du jeu atteint' }); continue; }
      if (r.kind === 'regex') regex++;
      const rule = Object.assign({ id: id++ }, r.rule);
      r.id = rule.id;
      seen.set(key, rule.id);
      out.push(rule);
    }
    return { rules: out, dropped, regex };
  }

  // ── Règles perso (Réglages) ─────────────────────────────────────────────
  /**
   * Quelques lignes au format Adblock → règles dynamiques DNR, validées.
   * Rend { rules: [règles sans id], cosmetic, errors: [{n, line, reason}] }.
   * Les règles perso passent avant les listes (priorités 40 / 50).
   */
  function parseUserRules(text, ctx) {
    const errors = [];
    const rules = [];
    const lines = String(text || '').split(/\r?\n/);
    const cos = emptyCosmetic();
    lines.forEach((raw, n) => {
      const line = raw.trim();
      if (!line || line.startsWith('!')) return;
      const c = classify(line);
      if (c.kind === 'cosmetic') {
        const one = parseList(line, { env: ctx && ctx.env, knownScriptlet: () => false });
        if (one.skipped.length) { errors.push({ n: n + 1, line, reason: one.skipped[0].reason }); return; }
        mergeCosmetic(cos, one.cosmetic);
        return;
      }
      if (c.kind !== 'network') return;
      const f = parseNetwork(line);
      if (f.skip) { errors.push({ n: n + 1, line, reason: f.skip }); return; }
      if (f.badfilter) { errors.push({ n: n + 1, line, reason: '$badfilter non pris en charge ici' }); return; }
      // Règle perso : une page demandée peut être bloquée si on le demande
      // explicitement ($document).
      const r = toDnr(f, ctx);
      if (r.skip) { errors.push({ n: n + 1, line, reason: r.skip }); return; }
      if (r.cosmeticException) { errors.push({ n: n + 1, line, reason: 'exception cosmétique : utilise #@#' }); return; }
      if (!r.rule) { errors.push({ n: n + 1, line, reason: 'règle $popup seule (sans effet ici)' }); return; }
      const rule = JSON.parse(JSON.stringify(r.rule));
      if (r.merge) rule.condition.requestDomains = [r.merge];
      const allow = rule.action.type === 'allow' || rule.action.type === 'allowAllRequests';
      rule.priority = allow ? P.USER_ALLOW : P.USER_BLOCK;
      rules.push({ rule, line });
    });
    return { rules, cosmetic: dedupeCosmetic(cos), errors };
  }

  // ── Consultation cosmétique (extension) ─────────────────────────────────
  // Suffixes d'un hôte (a.b.c → a.b.c, b.c, c), puis ses formes « entité »
  // (a.b.c → a.b.*, a.*, b.*) : `site.*` vaut pour toute extension de pays.
  function hostChain(host) {
    const out = [];
    host = String(host || '').toLowerCase();
    for (let h = host; h;) {
      out.push(h);
      const i = h.indexOf('.');
      if (i < 0) break;
      h = h.slice(i + 1);
    }
    const n = out.length;
    for (let k = 0; k < n - 1; k++) {
      const h = out[k];
      for (let i = h.indexOf('.'); i > 0; i = h.indexOf('.', i + 1)) out.push(h.slice(0, i) + '.*');
    }
    return out;
  }

  const api = {
    P, ENTITY_TLDS, ALL_TYPES, SUB_TYPES, hash, asciiHost, domainList, preprocess, evalCondition, classify,
    parseNetwork, toDnr, proceduralSteps, genericKey, parseScriptlet, parseList, normalizeBad,
    mergeCosmetic, emptyCosmetic, dedupeCosmetic, convertNetwork, packRuleset, parseUserRules, hostChain,
    regexProblem, utility,
  };
  if (typeof module === 'object' && module.exports) module.exports = api;
  else root.NyxAbp = api;
})(typeof globalThis !== 'undefined' ? globalThis : this);
