/*
 * NyxGuard (extension) — arrière-plan (service worker sous Chromium, page
 * d'arrière-plan non persistante sous Firefox). Précédé, dans le fichier
 * construit, de shared/abp.js (NyxAbp) et shared/common.js (NyxCommon).
 *
 * Rôles :
 *   • jeux de règles statiques DNR activés selon les Réglages ;
 *   • règles dynamiques : sites en pause (allowAllRequests), règles perso,
 *     ajouts venus de la mise à jour des listes ;
 *   • scripts de page enregistrés (scripting.registerContentScripts), sauf
 *     sur les sites en pause ;
 *   • cosmétique : feuille de style par site et règles génériques par
 *     classe / id, injectées par scripting.insertCSS (origine « user ») ;
 *   • compteurs (page, depuis l'installation), badge, signalements ;
 *   • mise à jour des listes depuis leurs sources officielles, analysées
 *     ici même : seulement des données, jamais du code.
 *
 * Aucune autre requête réseau. Aucune télémétrie.
 */
'use strict';

const A = globalThis.NyxAbp;
const C = globalThis.NyxCommon;
const dnr = chrome.declarativeNetRequest;
const P = A.P;

// Identifiants des règles dynamiques.
const ID_PAUSE = 1;            // 1 … 9 999 : sites en pause
const ID_USER = 10000;         // 10 000 … 29 999 : règles perso
const ID_UPDATE = 1000000;     // 1 000 000 × (rang de catégorie + 1) + n : mises à jour
const MAX_USER_RULES = 2000;
const MAX_UPDATE_RULES = 4000;       // sous les 5 000 règles « non sûres » garanties
const MAX_UPDATE_REGEX = 100;
const UPDATE_PERIOD = 7 * 24 * 3600 * 1000;
const MAX_LIST_BYTES = 6 * 1024 * 1024;
const MAX_TOTAL_BYTES = 12 * 1024 * 1024;

// Catégorie de compteur d'un jeu de règles : Pubs ou Traqueurs. Le jeu
// « nyx » ne porte, côté réseau, que le retrait des identifiants de
// pistage des adresses : compté en traqueurs.
const COUNT_OF = { ads: 'ads', annoyances: 'ads', cookies: 'ads', nyx: 'trackers', trackers: 'trackers' };
// Rapports de la page → compteur.
const KIND_OF = { pop: 'popups', click: 'popups', tab: 'popups', hist: 'popups', clip: 'popups', sticky: 'ads', catcher: 'ads', cookie: 'ads' };

// ── Réglages ───────────────────────────────────────────────────────────────
let settingsCache = null;
async function getSettings() {
  if (!settingsCache) {
    const { settings } = await chrome.storage.local.get('settings');
    settingsCache = C.sanitizeSettings(settings);
  }
  return settingsCache;
}
async function setSettings(next) {
  settingsCache = C.sanitizeSettings(next);
  await chrome.storage.local.set({ settings: settingsCache });
  await applyAll();
  return settingsCache;
}
function catOn(s, cat) { return cat === 'base' || cat === 'user' || !!s.rulesets[cat]; }

let metaP = null;
function meta() {
  if (!metaP) metaP = fetch(chrome.runtime.getURL('rules/meta.json')).then((r) => r.json());
  return metaP;
}
let redirectsP = null;
function redirectAliases() {
  if (!redirectsP) redirectsP = fetch(chrome.runtime.getURL('rules/redirects.json')).then((r) => r.json());
  return redirectsP;
}

// Une seule application des réglages à la fois.
let queue = Promise.resolve();
function serial(fn) {
  const p = queue.then(fn, fn);
  queue = p.catch(() => { });
  return p;
}

// Scripts de page : une seule synchro à la fois, et une seule en attente
// (toujours avec les réglages les plus récents).
let scriptsRunning = null, scriptsAgain = false;
function scheduleScripts() {
  if (scriptsRunning) { scriptsAgain = true; return scriptsRunning; }
  scriptsRunning = (async () => {
    do {
      scriptsAgain = false;
      await syncScripts(await getSettings()).catch((e) => note('scripts', e));
    } while (scriptsAgain);
    scriptsRunning = null;
  })();
  return scriptsRunning;
}

function applyAll() {
  return serial(async () => {
    const s = await getSettings();
    await syncRulesets(s).catch((e) => note('jeux', e));
    await syncDynamic(s).catch((e) => note('règles dynamiques', e));
    await syncStaticDisables(s).catch((e) => note('règles désactivées', e));
    cosmeticP = null;
    hostCache.clear();
    await refreshBadges().catch(() => { });
    // Scripts de page ensuite, sans faire attendre la fenêtre ni les
    // Réglages : les règles réseau sont déjà en place.
    // File à part : la pause d'un site ou un réglage n'attend jamais un
    // enregistrement de scripts en cours (plusieurs secondes au démarrage).
    scheduleScripts();
  });
}

async function note(where, e) {
  const msg = where + ' : ' + (e && e.message ? e.message : String(e));
  console.warn('NyxGuard', msg);
  const { errors = [] } = await chrome.storage.local.get('errors');
  errors.unshift({ at: Date.now(), msg });
  await chrome.storage.local.set({ errors: errors.slice(0, 20) });
}

async function syncRulesets(s) {
  const m = await meta();
  const want = m.rulesets.filter((r) => r.always || s.rulesets[r.id]).map((r) => r.id);
  const cur = await dnr.getEnabledRulesets();
  const enableRulesetIds = want.filter((x) => !cur.includes(x));
  const disableRulesetIds = cur.filter((x) => !want.includes(x));
  if (enableRulesetIds.length || disableRulesetIds.length) await dnr.updateEnabledRulesets({ enableRulesetIds, disableRulesetIds });
}

// ── Règles dynamiques ──────────────────────────────────────────────────────
function pauseRules(s) {
  return s.paused.slice(0, ID_USER - ID_PAUSE).map((d, i) => ({
    id: ID_PAUSE + i,
    priority: P.PAUSE,
    action: { type: 'allowAllRequests' },
    condition: { requestDomains: [d], resourceTypes: ['main_frame', 'sub_frame'] },
  }));
}

async function userRules(s) {
  const parsed = A.parseUserRules(s.custom, { redirects: await redirectAliases() });
  return parsed.rules.slice(0, MAX_USER_RULES).map((r, i) => Object.assign({ id: ID_USER + i }, r.rule));
}

// Une expression refusée par le moteur ferait échouer TOUTE la mise à jour
// des règles dynamiques : on la vérifie d'abord (verdicts gardés en mémoire).
const regexVerdicts = new Map();
async function regexOk(cond) {
  const dnr = chrome.declarativeNetRequest;
  if (!dnr.isRegexSupported) return true;
  const key = (cond.isUrlFilterCaseSensitive ? '1' : '0') + cond.regexFilter;
  if (!regexVerdicts.has(key)) {
    let ok = false;
    try { ok = !!(await dnr.isRegexSupported({ regex: cond.regexFilter, isCaseSensitive: !!cond.isUrlFilterCaseSensitive })).isSupported; } catch (e) { }
    regexVerdicts.set(key, ok);
  }
  return regexVerdicts.get(key);
}

async function updateRules(s) {
  const out = [];
  const m = await meta();
  const store = await chrome.storage.local.get(m.lists.map((l) => 'upd:' + l.id));
  const counters = {};
  let regex = 0;
  for (const l of m.lists) {
    const u = store['upd:' + l.id];
    if (!u || !Array.isArray(u.rules)) continue;
    for (const r of u.rules) {
      if (out.length >= MAX_UPDATE_RULES) break;
      if (!catOn(s, r.c)) continue;
      if (r.rule.condition.regexFilter) {
        if (regex >= MAX_UPDATE_REGEX || !(await regexOk(r.rule.condition))) continue;
        regex++;
      }
      const rank = C.CATEGORIES.indexOf(r.c) + 1; // 0 = exceptions (base)
      counters[rank] = (counters[rank] || 0) + 1;
      out.push(Object.assign({ id: ID_UPDATE * (rank + 1) + counters[rank] }, r.rule));
    }
  }
  return out;
}

async function syncDynamic(s) {
  const old = await dnr.getDynamicRules();
  const removeRuleIds = old.map((r) => r.id);
  const pause = pauseRules(s);
  const user = await userRules(s).catch(() => []);
  const upd = await updateRules(s).catch(() => []);
  // Du plus complet au plus sûr : une règle refusée par le navigateur ne
  // doit jamais emporter les pauses.
  for (const addRules of [pause.concat(user, upd), pause.concat(user), pause]) {
    try {
      await dnr.updateDynamicRules({ removeRuleIds, addRules });
      return;
    } catch (e) {
      await note('règles dynamiques refusées', e);
    }
  }
}

// Règles statiques retirées des listes officielles depuis la construction
// (mise à jour) : désactivées une à une (Chrome 111+).
async function syncStaticDisables(s) {
  if (typeof dnr.updateStaticRules !== 'function') return;
  const m = await meta();
  const store = await chrome.storage.local.get(m.lists.map((l) => 'upd:' + l.id));
  const want = {};
  for (const l of m.lists) {
    const u = store['upd:' + l.id];
    if (!u || !Array.isArray(u.disable)) continue;
    for (const [rs, id] of u.disable) (want[rs] || (want[rs] = new Set())).add(id);
  }
  for (const r of m.rulesets) {
    const cur = new Set(await dnr.getDisabledRuleIds({ rulesetId: r.id }).catch(() => []));
    const w = want[r.id] || new Set();
    const disableRuleIds = Array.from(w).filter((x) => !cur.has(x)).slice(0, 4000);
    const enableRuleIds = Array.from(cur).filter((x) => !w.has(x));
    if (disableRuleIds.length || enableRuleIds.length) await dnr.updateStaticRules({ rulesetId: r.id, disableRuleIds, enableRuleIds });
  }
}

// ── Scripts de page ────────────────────────────────────────────────────────
const MATCH_TLDS = ['com', 'net', 'org', 'fr', 'de', 'it', 'es', 'nl', 'be', 'ch', 'co.uk', 'pl', 'ru', 'com.br', 'io', 'tv', 'to', 'cc', 'me', 'xyz', 'top', 'site', 'online', 'click', 'lol'];
function hostPatterns(hosts) {
  const out = [];
  for (const h of hosts) {
    if (/^\d+\.\d+\.\d+\.\d+$/.test(h)) out.push(`*://${h}/*`);
    else if (/^[a-z0-9-]+(\.[a-z0-9-]+)+$/.test(h)) out.push(`*://*.${h}/*`);
    // Entité `site.*` : les motifs d'adresse ne connaissent pas les jokers
    // de domaine, on la décline ici sur les extensions de pays les plus
    // courantes (le script, lui, reste compact et vaut pour toutes).
    // Enregistrer chaque variante coûtait des dizaines de secondes.
    else if (/^[a-z0-9-]+(\.[a-z0-9-]+)*\.\*$/.test(h)) for (const t of MATCH_TLDS) out.push(`*://*.${h.slice(0, -1)}${t}/*`);
  }
  return out;
}

let scriptletHostsP = null;
function scriptletHosts() {
  if (!scriptletHostsP) scriptletHostsP = fetch(chrome.runtime.getURL('rules/scriptlets.json')).then((r) => r.json());
  return scriptletHostsP;
}

async function syncScripts(s) {
  const web = ['http://*/*', 'https://*/*'];
  const exclude = hostPatterns(s.paused);
  const base = { runAt: 'document_start', allFrames: true, persistAcrossSessions: true };
  const scripts = [Object.assign({ id: 'ng-isolated', js: ['content/isolated.js'], matches: web, world: 'ISOLATED' }, base)];
  if (s.popups) scripts.push(Object.assign({ id: 'ng-popups', js: ['content/popups.js'], matches: web, world: 'MAIN' }, base));
  if (s.rulesets.nyx) scripts.push(Object.assign({ id: 'ng-guard', js: ['content/guard.js'], matches: web, world: 'MAIN' }, base));
  const sl = await scriptletHosts();
  for (const [cat, hosts] of Object.entries(sl)) {
    if (!catOn(s, cat) || !hosts.length) continue;
    scripts.push(Object.assign({ id: 'ng-sl-' + cat, js: [`content/scriptlets-${cat}.js`], matches: hostPatterns(hosts), world: 'MAIN' }, base));
  }
  if (exclude.length) for (const sc of scripts) sc.excludeMatches = exclude;
  // Seuls les scripts qui ont changé sont réenregistrés : un jeu de
  // scriptlets porte des dizaines de milliers d'adresses, l'enregistrer
  // coûte plusieurs secondes au navigateur.
  const sigs = {};
  for (const sc of scripts) sigs[sc.id] = A.hash(JSON.stringify(sc));
  const { scriptSigs: old = {} } = await chrome.storage.local.get('scriptSigs');
  const cur = await chrome.scripting.getRegisteredContentScripts();
  const have = new Set(cur.map((c) => c.id));
  const drop = cur.filter((c) => sigs[c.id] !== old[c.id]).map((c) => c.id);
  const add = scripts.filter((sc) => !have.has(sc.id) || sigs[sc.id] !== old[sc.id]);
  if (!drop.length && !add.length) return;
  if (drop.length) await chrome.scripting.unregisterContentScripts({ ids: drop });
  await chrome.storage.local.set({ scriptSigs: {} });
  if (add.length) {
    try {
      await chrome.scripting.registerContentScripts(add);
    } catch (e) {
      // Firefox sans `persistAcrossSessions` : réenregistré à chaque démarrage.
      await note('enregistrement des scripts', e);
      await chrome.scripting.registerContentScripts(add.map((sc) => { const c = Object.assign({}, sc); delete c.persistAcrossSessions; return c; }));
    }
  }
  await chrome.storage.local.set({ scriptSigs: sigs });
}

// ── Cosmétique ─────────────────────────────────────────────────────────────
let cosmeticP = null;
const hostCache = new Map();

async function loadCosmetics() {
  const s = await getSettings();
  const m = await meta();
  const store = await chrome.storage.local.get(m.lists.map((l) => 'updc:' + l.id));
  const parts = [];
  for (const c of m.cosmetic) {
    if (!catOn(s, c.category)) continue;
    const upd = store['updc:' + c.list];
    let data = upd && upd[c.category];
    if (!data && upd && upd.replaced) continue; // la liste mise à jour n'a plus cette partie
    if (!data) data = await fetch(chrome.runtime.getURL(c.file)).then((r) => r.json()).catch(() => null);
    if (data) parts.push({ category: c.category, data });
  }
  // Parties apparues dans une liste mise à jour (absentes à la construction).
  for (const l of m.lists) {
    const upd = store['updc:' + l.id];
    if (!upd) continue;
    for (const cat of Object.keys(upd)) {
      if (cat === 'replaced' || !catOn(s, cat)) continue;
      if (!m.cosmetic.some((c) => c.list === l.id && c.category === cat)) parts.push({ category: cat, data: upd[cat] });
    }
  }
  const user = A.parseUserRules(s.custom, {}).cosmetic;
  parts.push({ category: 'user', data: user });
  const ge = new Set();
  for (const p of parts) for (const x of p.data.ge) ge.add(x);
  return { parts, ge };
}
function cosmetics() {
  if (!cosmeticP) cosmeticP = loadCosmetics();
  return cosmeticP;
}

// Feuille du site + génériques complexes + procéduraux, pour un hôte.
async function cosmeticFor(host) {
  const hit = hostCache.get(host);
  if (hit) return hit;
  const { parts, ge } = await cosmetics();
  const chain = A.hostChain(host);
  const exc = new Set();
  let gh = false, eh = false, sh = false;
  for (const { data } of parts) {
    for (const h of chain) {
      const e = data.e[h];
      if (e) for (const x of e) exc.add(x);
    }
    if (!gh && data.gh.length && chain.some((h) => data.gh.includes(h))) gh = true;
    if (!eh && data.eh.length && chain.some((h) => data.eh.includes(h))) eh = true;
    if (!sh && data.sh.length && chain.some((h) => data.sh.includes(h))) sh = true;
  }
  const out = { css: '', proc: [], gh: gh || eh, exc, off: eh };
  if (!eh) {
    const sels = new Set();
    const styles = [];
    for (const { data } of parts) {
      if (!sh) for (const h of chain) { const s = data.s[h]; if (s) for (const x of s) sels.add(x); }
      if (!gh) for (const x of data.g.x) sels.add(x);
      for (const h of chain) {
        const p = data.p[h];
        if (!p) continue;
        for (const json of p) {
          let f;
          try { f = JSON.parse(json); } catch (e) { continue; }
          if (exc.has(f.raw)) continue;
          if (f.css) styles.push(f.css + '{' + f.style + '}');
          else out.proc.push({ selector: f.selector, action: f.action });
        }
      }
    }
    const css = [];
    for (const x of sels) if (!exc.has(x) && !ge.has(x)) css.push(x + '{display:none!important}');
    out.css = css.concat(styles).join('\n');
  }
  if (hostCache.size > 64) hostCache.delete(hostCache.keys().next().value);
  hostCache.set(host, out);
  return out;
}

async function genericFor(host, classes, ids) {
  const { parts, ge } = await cosmetics();
  const info = await cosmeticFor(host);
  if (info.gh) return '';
  const css = [];
  const add = (x) => { if (!info.exc.has(x) && !ge.has(x)) css.push(x + '{display:none!important}'); };
  for (const { data } of parts) {
    for (const c of classes) { const l = data.g.c[c]; if (l) l.forEach(add); }
    for (const i of ids) { const l = data.g.i[i]; if (l) l.forEach(add); }
  }
  return css.join('\n');
}

async function inject(sender, css) {
  if (!css || !sender.tab) return;
  const target = sender.documentId ? { tabId: sender.tab.id, documentIds: [sender.documentId] } : { tabId: sender.tab.id, frameIds: [sender.frameId || 0] };
  try {
    await chrome.scripting.insertCSS({ target, css, origin: 'USER' });
  } catch (e) { /* cadre parti entre-temps */ }
}

// Hôte réel d'un cadre (jamais celui que la page déclarerait).
function senderHost(sender) {
  return C.hostOf(sender.url) || (sender.tab ? C.hostOf(sender.tab.url) : '');
}

// ── Compteurs ──────────────────────────────────────────────────────────────
// Choix : getMatchedRules (permission declarativeNetRequestFeedback) donne,
// pour chaque requête bloquée, le jeu de règles responsable — d'où le
// détail Pubs / Traqueurs, et un total exact depuis l'installation. Chrome
// limite ses appels (20 par 10 minutes) : relève groupée chaque minute
// (alarme) et à l'ouverture de la fenêtre, sous un plafond de 18 appels.
// Le badge, lui, est tenu par le navigateur (displayActionCountAsBadgeText,
// exact et immédiat) ; les blocages faits dans la page (fenêtres, stickers)
// y sont ajoutés (tabUpdate.increment). Sans ces API (Firefox ancien), le
// badge est écrit à partir des mêmes relevés.
let actionCount = false;
const sess = chrome.storage.session;

// État d'un onglet : début de la page (performance.timeOrigin, donné par
// le script du cadre principal), blocages réseau récents [horodatage,
// catégorie] (bornés), blocages faits dans la page.
const ZERO = () => ({ ads: 0, trackers: 0, popups: 0 });
async function tabState(tabId) {
  const k = 'tab:' + tabId;
  const v = (await sess.get(k))[k];
  return v && Array.isArray(v.dnr) ? v : { start: 0, host: '', dnr: [], page: ZERO() };
}
async function setTabState(tabId, st) { await sess.set({ ['tab:' + tabId]: st }); }
function counts(st) {
  const c = Object.assign(ZERO(), st.page);
  for (const [ts, cat] of st.dnr) if (ts >= st.start) c[cat]++;
  return c;
}
async function newPage(tabId, host, origin) {
  await withStats(async () => {
    const st = await tabState(tabId);
    await setTabState(tabId, { start: origin, host, dnr: st.dnr.filter((x) => x[0] >= origin), page: ZERO() });
  });
}

let statsLock = Promise.resolve();
function withStats(fn) {
  const p = statsLock.then(fn, fn);
  statsLock = p.catch(() => { });
  return p;
}

async function addTotals(delta) {
  const { stats } = await chrome.storage.local.get('stats');
  const s = Object.assign({ total: 0, ads: 0, trackers: 0, popups: 0, since: Date.now() }, stats);
  for (const k of ['ads', 'trackers', 'popups']) { s[k] += delta[k] || 0; s.total += delta[k] || 0; }
  await chrome.storage.local.set({ stats: s });
  return s;
}

function categoryOfMatch(rule) {
  if (rule.rulesetId === '_dynamic') {
    if (rule.ruleId < ID_UPDATE) return rule.ruleId >= ID_USER ? 'ads' : null;
    const rank = Math.floor(rule.ruleId / ID_UPDATE) - 2;
    return rank < 0 ? null : COUNT_OF[C.CATEGORIES[rank]] || 'ads';
  }
  if (rule.rulesetId === 'base' || rule.rulesetId === '_session') return null;
  return COUNT_OF[rule.rulesetId] || 'ads';
}

async function syncMatches() {
  if (typeof dnr.getMatchedRules !== 'function') return false;
  return withStats(async () => {
    const now = Date.now();
    const { mr = { last: 0, keys: [], calls: [] } } = await sess.get('mr');
    mr.calls = mr.calls.filter((t) => now - t < 10 * 60 * 1000);
    if (mr.calls.length >= 18) return false;
    if (!mr.last) {
      const { stats } = await chrome.storage.local.get('stats');
      mr.last = (stats && stats.since) || now - 5 * 60 * 1000;
    }
    mr.calls.push(now);
    let info;
    try {
      info = (await dnr.getMatchedRules({ minTimeStamp: mr.last })).rulesMatchedInfo || [];
    } catch (e) {
      await sess.set({ mr });
      return false;
    }
    const lastKeys = new Set(mr.keys);
    const delta = { ads: 0, trackers: 0 };
    const perTab = new Map();
    let max = mr.last;
    const atMax = [];
    for (const m of info) {
      const key = m.tabId + ':' + m.rule.rulesetId + ':' + m.rule.ruleId + ':' + m.timeStamp;
      if (m.timeStamp < mr.last || (m.timeStamp === mr.last && lastKeys.has(key))) continue;
      if (m.timeStamp > max) { max = m.timeStamp; atMax.length = 0; }
      if (m.timeStamp === max) atMax.push(key);
      const cat = categoryOfMatch(m.rule);
      if (!cat) continue;
      delta[cat]++;
      if (m.tabId >= 0) {
        const l = perTab.get(m.tabId) || [];
        l.push({ cat, ts: m.timeStamp });
        perTab.set(m.tabId, l);
      }
    }
    mr.keys = max === mr.last ? mr.keys.concat(atMax) : atMax;
    mr.last = max;
    await sess.set({ mr });
    for (const [tabId, list] of perTab) {
      const st = await tabState(tabId);
      for (const x of list) st.dnr.push([x.ts, x.cat]);
      if (st.dnr.length > 500) st.dnr = st.dnr.slice(-500);
      await setTabState(tabId, st);
      if (!actionCount) await paintBadge(tabId, st);
    }
    if (delta.ads || delta.trackers) await addTotals(delta);
    return true;
  });
}

async function countPage(tabId, kind) {
  const cat = KIND_OF[kind];
  if (!cat) return;
  await withStats(async () => {
    const st = await tabState(tabId);
    st.page[cat]++;
    await setTabState(tabId, st);
    await addTotals({ [cat]: 1 });
    if (actionCount) {
      try { await dnr.setExtensionActionOptions({ tabUpdate: { tabId, increment: 1 } }); } catch (e) { }
    } else {
      await paintBadge(tabId, st);
    }
  });
}

// ── Badge et icône ─────────────────────────────────────────────────────────
const ICONS_ON = { 16: '/icons/nyxguard-16.png', 32: '/icons/nyxguard-32.png', 48: '/icons/nyxguard-48.png' };
const ICONS_OFF = { 16: '/icons/nyxguard-off-16.png', 32: '/icons/nyxguard-off-32.png', 48: '/icons/nyxguard-off-48.png' };

async function setupBadge() {
  try { await chrome.action.setBadgeBackgroundColor({ color: '#4af2c8' }); } catch (e) { }
  try { if (chrome.action.setBadgeTextColor) await chrome.action.setBadgeTextColor({ color: '#05070b' }); } catch (e) { }
  try {
    await dnr.setExtensionActionOptions({ displayActionCountAsBadgeText: true });
    actionCount = true;
  } catch (e) { actionCount = false; }
}

async function paintBadge(tabId, st) {
  const s = await getSettings();
  if (C.isPaused(st.host, s.paused)) return;
  const c = counts(st);
  const n = c.ads + c.trackers + c.popups;
  try { await chrome.action.setBadgeText({ tabId, text: n ? (n > 999 ? '999+' : String(n)) : '' }); } catch (e) { }
}

// État « en pause » d'un onglet : badge « off », icône grisée.
async function markTab(tabId, url) {
  const s = await getSettings();
  const host = C.hostOf(url);
  const paused = !!host && C.isPaused(host, s.paused);
  try {
    if (paused) {
      await chrome.action.setBadgeText({ tabId, text: 'off' });
      await chrome.action.setBadgeBackgroundColor({ tabId, color: '#8f96bf' });
      await chrome.action.setIcon({ tabId, path: ICONS_OFF });
    } else {
      await chrome.action.setBadgeText({ tabId, text: null });
      await chrome.action.setBadgeBackgroundColor({ tabId, color: '#4af2c8' });
      await chrome.action.setIcon({ tabId, path: ICONS_ON });
      if (!actionCount) await paintBadge(tabId, await tabState(tabId));
    }
  } catch (e) { /* onglet fermé */ }
}

async function refreshBadges() {
  const tabs = await chrome.tabs.query({});
  for (const t of tabs) if (t.id >= 0 && t.url) await markTab(t.id, t.url);
}

chrome.tabs.onUpdated.addListener((tabId, info, tab) => {
  if (info.status === 'loading') {
    // Le compteur de la page repart au début du document, signalé par le
    // script du cadre principal (performance.timeOrigin) : plus juste que
    // cet événement, qui arrive après les premières requêtes.
    const url = info.url || tab.url || '';
    markTab(tabId, url);
    if (info.url) checkPopupTab(tabId, info.url);
  } else if (info.status === 'complete') {
    markTab(tabId, tab.url || '');
  }
});
chrome.tabs.onRemoved.addListener((tabId) => { sess.remove('tab:' + tabId); });

// ── Fenêtres-pièges (onglets ouverts par une page vers une régie) ──────────
let popupSetP = null;
async function popupSet() {
  if (!popupSetP) {
    popupSetP = (async () => {
      const list = await fetch(chrome.runtime.getURL('rules/popups.json')).then((r) => r.json());
      const m = await meta();
      const store = await chrome.storage.local.get(m.lists.map((l) => 'upd:' + l.id));
      for (const l of m.lists) { const u = store['upd:' + l.id]; if (u && Array.isArray(u.popups)) list.push(...u.popups); }
      return new Set(list);
    })();
  }
  return popupSetP;
}
const fresh = new Map(); // onglet → { opener, at }

chrome.tabs.onCreated.addListener((tab) => {
  if (tab.openerTabId === undefined || tab.id === undefined) return;
  fresh.set(tab.id, { opener: tab.openerTabId, at: Date.now() });
  if (fresh.size > 50) fresh.delete(fresh.keys().next().value);
  const url = tab.pendingUrl || tab.url;
  if (url) checkPopupTab(tab.id, url);
});

async function checkPopupTab(tabId, url) {
  const f = fresh.get(tabId);
  if (!f || Date.now() - f.at > 3000) return;
  const s = await getSettings();
  if (!s.popups) return;
  const host = C.hostOf(url);
  if (!host) return;
  let opener;
  try { opener = await chrome.tabs.get(f.opener); } catch (e) { return; }
  const oh = C.hostOf(opener.url || '');
  if (!oh || C.isPaused(oh, s.paused)) return;
  if (siteKey(oh) === siteKey(host)) return;
  const set = await popupSet();
  if (!A.hostChain(host).some((h) => set.has(h))) return;
  fresh.delete(tabId);
  try { await chrome.tabs.remove(tabId); } catch (e) { return; }
  await countPage(f.opener, 'pop');
}

function siteKey(h) {
  const p = String(h).split('.');
  if (p.length <= 2) return p.join('.');
  const n = p[p.length - 2].length <= 3 && p[p.length - 1].length === 2 ? 3 : 2;
  return p.slice(-n).join('.');
}

// ── Mise à jour des listes (sources officielles, analyse locale) ───────────
function looksLikeList(text) {
  const head = text.trimStart().slice(0, 512).toLowerCase();
  return head.length > 0 && !head.startsWith('<!doctype') && !head.startsWith('<html');
}

async function fetchList(url) {
  if (!url.startsWith('https://')) throw new Error('HTTPS seulement');
  const res = await fetch(url, { credentials: 'omit', cache: 'no-cache', redirect: 'follow', signal: AbortSignal.timeout(60000) });
  if (!res.ok) throw new Error('HTTP ' + res.status);
  const reader = res.body.getReader();
  const chunks = [];
  let size = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    size += value.length;
    if (size > MAX_LIST_BYTES) { reader.cancel(); throw new Error('liste trop grande'); }
    chunks.push(value);
  }
  const buf = new Uint8Array(size);
  let o = 0;
  for (const c of chunks) { buf.set(c, o); o += c.length; }
  return new TextDecoder().decode(buf);
}

async function downloadList(def) {
  let last = 'aucune source';
  for (const url of def.urls || []) {
    try {
      const text = await fetchList(url);
      if (!looksLikeList(text)) { last = 'contenu inattendu'; continue; }
      if (!text.includes('!#include ')) return text;
      const base = url.slice(0, url.lastIndexOf('/') + 1);
      let out = '', n = 0;
      for (const line of text.split(/\r?\n/)) {
        const m = /^!#include ([A-Za-z0-9][A-Za-z0-9._-]*)$/.exec(line.trim());
        if (m) {
          if (n++ < 24 && out.length < MAX_TOTAL_BYTES) {
            try { const sub = await fetchList(base + m[1]); if (looksLikeList(sub)) out += sub + '\n'; } catch (e) { }
          }
          continue;
        }
        out += line + '\n';
      }
      if (out.length > MAX_TOTAL_BYTES) throw new Error('liste trop grande');
      return out;
    } catch (e) { last = e.message || String(e); }
  }
  throw new Error(last);
}

function chunksOf(def, text) {
  if (!def.sections) return [{ category: def.category, text }];
  const parts = new Map();
  let cat = def.category;
  for (const line of text.split(/\r?\n/)) {
    const m = /^! \*\*\* (.+?) \*\*\*/.exec(line);
    if (m) {
      cat = def.category;
      for (const [key, c] of Object.entries(def.sections)) if (m[1].toLowerCase().includes(key)) cat = c;
    }
    if (!parts.has(cat)) parts.set(cat, []);
    parts.get(cat).push(line);
  }
  return Array.from(parts, ([category, lines]) => ({ category, text: lines.join('\n') }));
}

const IS_FIREFOX = /firefox/i.test(navigator.userAgent);

async function updateList(def) {
  const text = await downloadList(def);
  const env = [IS_FIREFOX ? 'env_firefox' : 'env_chromium', 'env_mv3', 'ext_ublock', 'cap_user_stylesheet'];
  const keys = await fetch(chrome.runtime.getURL(`rules/keys/${def.id}.json`)).then((r) => r.json()).catch(() => ({ all: '', map: {} }));
  const built = new Set(keys.all ? keys.all.split(',') : []);
  const redirects = await redirectAliases();
  const entries = [];
  const current = new Set();
  const cosmetic = { replaced: true };
  for (const ch of chunksOf(def, text)) {
    const p = A.parseList(ch.text, { env, knownScriptlet: () => false });
    for (const n of p.network) {
      const h = A.hash(n.line);
      current.add(h);
      if (!built.has(h)) entries.push({ f: n.f, line: n.line, list: def.id, category: ch.category });
    }
    const c = A.dedupeCosmetic(p.cosmetic);
    c.js = {}; c.jx = {};
    cosmetic[ch.category] = cosmetic[ch.category] ? A.mergeCosmetic(cosmetic[ch.category], c) : c;
  }
  const conv = A.convertNetwork(entries, { redirects });
  for (const e of conv.cosmeticExceptions) {
    const k = { elemhide: 'eh', generichide: 'gh', specifichide: 'sh' }[e.what];
    const cat = def.category;
    if (cosmetic[cat]) cosmetic[cat][k].push(...e.hosts);
  }
  const rules = conv.rules.map((r) => ({ c: r.kind === 'allow' ? 'base' : r.category, rule: r.rule }));
  // Disparues de la liste : désactivées si elles avaient leur propre règle.
  const disable = [];
  for (const [h, target] of Object.entries(keys.map || {})) if (!current.has(h)) disable.push(target);
  const info = { at: Date.now(), modified: (/^! Last modified:\s*(.+)$/m.exec(text.slice(0, 4000)) || [])[1] || '', added: rules.length, removed: disable.length, size: text.length };
  await chrome.storage.local.set({
    ['upd:' + def.id]: { rules: rules.slice(0, MAX_UPDATE_RULES), disable, popups: Array.from(conv.popups), info },
    ['updc:' + def.id]: cosmetic,
  });
  return info;
}

async function updateLists(force) {
  const s = await getSettings();
  if (!force && !s.autoUpdate) return { skipped: true };
  const m = await meta();
  const results = {};
  const store = await chrome.storage.local.get(m.lists.map((l) => 'upd:' + l.id));
  for (const l of m.lists) {
    if (!l.urls || !l.urls.length) continue;
    // Seules les listes réellement intégrées à la construction ont des
    // règles statiques de référence ; les autres attendent la prochaine
    // version de l'extension.
    if (!l.present) continue;
    if (!force) {
      const u = store['upd:' + l.id];
      const last = u && u.info ? u.info.at : Date.parse(m.built);
      if (Date.now() - last < UPDATE_PERIOD) continue;
    }
    try { results[l.id] = await updateList(l); } catch (e) { results[l.id] = { error: e.message || String(e) }; }
  }
  await chrome.storage.local.set({ lastUpdate: { at: Date.now(), results } });
  popupSetP = null;
  await applyAll();
  return results;
}

// ── Messages ───────────────────────────────────────────────────────────────
async function pageState(tabId) {
  const s = await getSettings();
  let tab = null;
  try { tab = await chrome.tabs.get(tabId); } catch (e) { }
  const url = (tab && tab.url) || '';
  const host = C.hostOf(url);
  await syncMatches().catch(() => false);
  const st = await tabState(tabId);
  const same = st.host === host;
  const c = counts(st);
  const { stats } = await chrome.storage.local.get('stats');
  return {
    host, site: C.siteOf(host), supported: !!host, paused: !!host && C.isPaused(host, s.paused),
    page: same ? c : ZERO(),
    total: (stats && stats.total) || 0,
    opts: { popups: s.popups, cookies: s.rulesets.cookies, trackers: s.rulesets.trackers },
  };
}

async function setPaused(domain, paused) {
  const s = await getSettings();
  const d = C.normalizeDomain(domain);
  if (!d) throw new Error('domaine');
  const set = new Set(s.paused);
  if (paused) set.add(d); else set.delete(d);
  return setSettings(Object.assign({}, s, { paused: Array.from(set) }));
}

async function addReport(tabId) {
  let tab;
  try { tab = await chrome.tabs.get(tabId); } catch (e) { return null; }
  const host = C.hostOf(tab.url || '');
  if (!host) return null;
  const s = await getSettings();
  const { reports = [] } = await chrome.storage.local.get('reports');
  // Domaine seulement : ni chemin, ni paramètres, ni titre de page.
  const r = {
    domain: C.siteOf(host), at: new Date().toISOString(), version: chrome.runtime.getManifest().version,
    rulesets: C.CATEGORIES.filter((c) => s.rulesets[c]), popups: s.popups, paused: C.isPaused(host, s.paused),
  };
  reports.unshift(r);
  await chrome.storage.local.set({ reports: reports.slice(0, 200) });
  return r;
}

async function validateCustom(text) {
  const parsed = A.parseUserRules(text, { redirects: await redirectAliases() });
  const errors = parsed.errors.slice();
  if (typeof dnr.isRegexSupported === 'function') {
    for (const r of parsed.rules) {
      const re = r.rule.condition.regexFilter;
      if (!re) continue;
      const v = await dnr.isRegexSupported({ regex: re, isCaseSensitive: !!r.rule.condition.isUrlFilterCaseSensitive });
      if (!v.isSupported) errors.push({ n: 0, line: r.line, reason: 'expression régulière refusée par le navigateur (' + v.reason + ')' });
    }
  }
  return { rules: parsed.rules.length, errors, cosmetic: Object.keys(parsed.cosmetic.s).length + parsed.cosmetic.g.x.length + Object.keys(parsed.cosmetic.g.c).length + Object.keys(parsed.cosmetic.g.i).length };
}

const handlers = {
  // Script de page (cadre réel donné par le navigateur, jamais par la page).
  async init(m, sender) {
    const s = await getSettings();
    const host = senderHost(sender);
    const topHost = sender.tab ? C.hostOf(sender.tab.url) : host;
    if (!host || C.isPaused(topHost || host, s.paused)) return { off: true };
    if (m.top && sender.tab && sender.frameId === 0) {
      const now = Date.now();
      const origin = typeof m.origin === 'number' && m.origin > now - 120000 && m.origin <= now + 1000 ? m.origin : now;
      await newPage(sender.tab.id, host, origin);
    }
    const info = await cosmeticFor(host);
    if (info.off) return { off: true, cosmetic: false };
    await inject(sender, info.css);
    return { off: false, proc: info.proc, gh: info.gh, nyx: s.rulesets.nyx, cookies: s.rulesets.cookies };
  },
  async ids(m, sender) {
    const host = senderHost(sender);
    if (!host) return {};
    const classes = Array.isArray(m.c) ? m.c.slice(0, 1000).filter((x) => typeof x === 'string' && x.length < 200) : [];
    const ids = Array.isArray(m.i) ? m.i.slice(0, 1000).filter((x) => typeof x === 'string' && x.length < 200) : [];
    await inject(sender, await genericFor(host, classes, ids));
    return {};
  },
  async count(m, sender) {
    if (sender.tab && typeof m.k === 'string') await countPage(sender.tab.id, m.k);
    return {};
  },
  // Fenêtre (popup).
  async state(m) { return pageState(m.tabId); },
  async site(m) {
    let tab;
    try { tab = await chrome.tabs.get(m.tabId); } catch (e) { return pageState(m.tabId); }
    await setPaused(C.siteOf(C.hostOf(tab.url || '')), !m.on);
    return pageState(m.tabId);
  },
  async opt(m) {
    const s = await getSettings();
    const n = JSON.parse(JSON.stringify(s));
    if (m.key === 'popups') n.popups = !!m.on;
    else if (C.CATEGORIES.includes(m.key)) n.rulesets[m.key] = !!m.on;
    else if (m.key === 'autoUpdate') n.autoUpdate = !!m.on;
    else throw new Error('option');
    await setSettings(n);
    return m.tabId !== undefined ? pageState(m.tabId) : { settings: await getSettings() };
  },
  async report(m) { return { report: await addReport(m.tabId) }; },
  // Réglages.
  async all() {
    const store = await chrome.storage.local.get(['stats', 'reports', 'lastUpdate', 'errors']);
    const m = await meta();
    const upd = await chrome.storage.local.get(m.lists.map((l) => 'upd:' + l.id));
    const updates = {};
    for (const l of m.lists) { const u = upd['upd:' + l.id]; if (u && u.info) updates[l.id] = u.info; }
    const enabled = await dnr.getEnabledRulesets();
    const dynamic = (await dnr.getDynamicRules()).length;
    return { settings: await getSettings(), meta: m, stats: store.stats || null, reports: store.reports || [], lastUpdate: store.lastUpdate || null, errors: store.errors || [], updates, enabled, dynamic, version: chrome.runtime.getManifest().version };
  },
  async pause(m) { return { settings: await setPaused(m.domain, m.on !== false) }; },
  async validate(m) { return validateCustom(String(m.text || '')); },
  async custom(m) {
    const s = await getSettings();
    const v = await validateCustom(String(m.text || ''));
    await setSettings(Object.assign({}, s, { custom: String(m.text || '') }));
    return v;
  },
  async import(m) {
    const next = C.parseImport(String(m.text || ''));
    return { settings: await setSettings(next) };
  },
  async export() {
    return { text: C.exportSettings(await getSettings(), chrome.runtime.getManifest().version) };
  },
  async resetStats() {
    await withStats(async () => {
      await chrome.storage.local.set({ stats: { total: 0, ads: 0, trackers: 0, popups: 0, since: Date.now() } });
      const all = await sess.get(null);
      const keep = {};
      for (const [k, v] of Object.entries(all)) if (k.startsWith('tab:')) keep[k] = Object.assign({}, v, { dnr: [], page: ZERO() });
      await sess.set(keep);
    });
    return {};
  },
  async clearReports() { await chrome.storage.local.set({ reports: [] }); return {}; },
  async updateNow() { return { results: await updateLists(true) }; },
};

chrome.runtime.onMessage.addListener((m, sender, reply) => {
  if (!m || typeof m.t !== 'string' || !Object.prototype.hasOwnProperty.call(handlers, m.t)) return false;
  // Les messages des pages web n'ont accès qu'aux trois premiers.
  const fromExtension = sender.id === chrome.runtime.id && (!sender.tab || (sender.url || '').startsWith(chrome.runtime.getURL('')));
  if (!fromExtension && !['init', 'ids', 'count'].includes(m.t)) return false;
  handlers[m.t](m, sender).then(reply, (e) => reply({ error: e.message || String(e) }));
  return true;
});

// ── Démarrage ─────────────────────────────────────────────────────────────
chrome.runtime.onInstalled.addListener(async (d) => {
  if (d.reason === 'install') {
    await chrome.storage.local.set({ stats: { total: 0, ads: 0, trackers: 0, popups: 0, since: Date.now() } });
  }
  await setupBadge();
  await applyAll();
  chrome.alarms.create('matches', { periodInMinutes: 1 });
  chrome.alarms.create('lists', { periodInMinutes: 6 * 60, delayInMinutes: 30 });
});
chrome.runtime.onStartup.addListener(async () => {
  await setupBadge();
  await applyAll();
});
chrome.alarms.onAlarm.addListener((a) => {
  if (a.name === 'matches') syncMatches().catch(() => { });
  else if (a.name === 'lists') updateLists(false).catch((e) => note('mise à jour des listes', e));
});
// Réveil du service worker : l'option du badge est gardée par le
// navigateur, mais `actionCount` (mémoire) doit être relu.
setupBadge();
