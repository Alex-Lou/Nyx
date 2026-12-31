#!/usr/bin/env node
// NyxGuard (extension) — construction, sans dépendance : Node 20+.
//
//   node extension/build.mjs                 # Chromium + Firefox, listes du dépôt
//   node extension/build.mjs --fetch         # télécharge d'abord les listes officielles (CI)
//   node extension/build.mjs --lists=DIR     # listes déjà téléchargées (<id>.txt)
//   node extension/build.mjs --target=chromium --extra=fichier.txt:nyx --out=DIR
//
// Produit extension/dist/{chromium,firefox}/ (dossiers chargeables),
// extension/dist/nyxguard-{chromium,firefox}.zip et un rapport de
// conversion dans extension/dist/report/ (règles gardées, écartées, et
// pourquoi). Les listes sont analysées ICI : l'extension ne reçoit que des
// règles DNR et des données (sélecteurs), jamais de code venu d'une liste.
import fs from 'node:fs';
import path from 'node:path';
import zlib from 'node:zlib';
import { createRequire } from 'node:module';
import { execFile } from 'node:child_process';
import { promisify } from 'node:util';
import { fileURLToPath } from 'node:url';
import { makeZip } from './tools/zip.mjs';
import { iconFiles } from './tools/icons.mjs';
import { nyxRules, redirectResources, scriptletLibrary } from './tools/sources.mjs';
import { checkRegexes } from './tools/regex-check.mjs';

const require = createRequire(import.meta.url);
const abp = require('./src/shared/abp.js');
const EXT = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(EXT, '..');
const MAX_LIST_BYTES = 6 * 1024 * 1024;   // mêmes bornes que Nyx (filter_lists.rs)
const MAX_TOTAL_BYTES = 12 * 1024 * 1024;
const MAX_INCLUDES = 24;

// ── Arguments ─────────────────────────────────────────────────────────────
const args = { target: 'all', lists: path.join(EXT, '.lists'), out: path.join(EXT, 'dist'), fetch: false, extra: [], zip: true, quiet: false };
for (const a of process.argv.slice(2)) {
  const [k, v] = a.replace(/^--/, '').split(/=(.*)/s);
  if (k === 'target') args.target = v;
  else if (k === 'lists') args.lists = path.resolve(v);
  else if (k === 'out') args.out = path.resolve(v);
  else if (k === 'fetch') args.fetch = true;
  else if (k === 'extra') args.extra.push(v);
  else if (k === 'no-zip') args.zip = false;
  else if (k === 'quiet') args.quiet = true;
  else if (k === 'regex-check') args.regexCheck = true;
  else { console.error('Option inconnue : ' + a); process.exit(2); }
}
const execFileP = promisify(execFile);
const log = (...m) => { if (!args.quiet) console.log(...m); };
const REGEX = { seen: new Map(), refused: new Map() };

const config = JSON.parse(fs.readFileSync(path.join(EXT, 'lists.json'), 'utf8'));
const VERSION = fs.readFileSync(path.join(ROOT, 'VERSION'), 'utf8').trim().replace(/^v/, '');
if (!/^\d+\.\d+\.\d+$/.test(VERSION)) throw new Error('VERSION invalide : ' + VERSION);

// ── Téléchargement des listes officielles (CI) ────────────────────────────
// Mêmes règles que Nyx : HTTPS seulement, 6 Mio par fichier, 12 Mio avec
// les `!#include` (même dossier, 24 au plus), page d'erreur HTML refusée.
function looksLikeList(text) {
  const head = text.trimStart().slice(0, 512).toLowerCase();
  return head.length > 0 && !head.startsWith('<!doctype') && !head.startsWith('<html');
}
// Téléchargement par curl : le fetch intégré de Node (undici) plante parfois
// tout le processus sur une assertion interne en fin de transfert TLS, sans
// qu'on puisse l'intercepter. curl : HTTPS seul, taille bornée, 3 essais.
async function fetchText(url) {
  if (!url.startsWith('https://')) throw new Error('HTTPS seulement');
  const { stdout } = await execFileP('curl', [
    '--silent', '--show-error', '--fail', '--location', '--proto', '=https', '--proto-redir', '=https',
    '--max-time', '60', '--retry', '2', '--retry-delay', '2', '--max-filesize', String(MAX_LIST_BYTES), url,
  ], { encoding: 'buffer', maxBuffer: MAX_LIST_BYTES + 1024 }).catch((e) => { throw new Error((e.stderr && String(e.stderr).trim()) || e.message); });
  if (stdout.length > MAX_LIST_BYTES) throw new Error('liste trop grande');
  return stdout.toString('utf8');
}
async function downloadList(def) {
  let last = 'aucun miroir';
  for (const url of def.urls || []) {
    try {
      const text = await fetchText(url);
      if (!looksLikeList(text)) { last = 'contenu inattendu'; continue; }
      if (!text.includes('!#include ')) return text;
      const base = url.slice(0, url.lastIndexOf('/') + 1);
      let out = '', n = 0;
      for (const line of text.split(/\r?\n/)) {
        const m = /^!#include ([A-Za-z0-9][A-Za-z0-9._-]*)$/.exec(line.trim());
        if (m) {
          if (n++ < MAX_INCLUDES && out.length < MAX_TOTAL_BYTES) {
            try { const sub = await fetchText(base + m[1]); if (looksLikeList(sub)) out += sub + '\n'; } catch (e) { /* inclusion manquante : ignorée */ }
          }
          continue;
        }
        out += line + '\n';
      }
      if (out.length > MAX_TOTAL_BYTES) throw new Error('liste trop grande');
      return out;
    } catch (e) { last = String(e.message || e); }
  }
  throw new Error(last);
}

// ── Lecture des listes ────────────────────────────────────────────────────
function readMaybeGz(file) {
  const buf = fs.readFileSync(file);
  return (file.endsWith('.gz') ? zlib.gunzipSync(buf) : buf).toString('utf8');
}

function headerInfo(text) {
  const head = text.slice(0, 4000);
  const pick = (re) => { const m = re.exec(head); return m ? m[1].trim() : ''; };
  return {
    title: pick(/^! Title:\s*(.+)$/m),
    modified: pick(/^! Last modified:\s*(.+)$/m) || pick(/^! Updated:\s*(.+)$/m) || pick(/^! TimeUpdated:\s*(.+)$/m),
    version: pick(/^! Version:\s*(.+)$/m),
  };
}

async function loadLists() {
  const out = [];
  if (args.fetch) fs.mkdirSync(args.lists, { recursive: true });
  for (const def of config.lists) {
    let text = null, origin = '';
    const cached = path.join(args.lists, def.id + '.txt');
    if (def.urls && args.fetch) {
      try {
        text = await downloadList(def);
        fs.writeFileSync(cached, text);
        origin = 'téléchargée (source officielle)';
      } catch (e) { log(`  ! ${def.id} : téléchargement impossible (${e.message})`); }
    }
    if (text === null && def.urls && fs.existsSync(cached)) { text = fs.readFileSync(cached, 'utf8'); origin = 'téléchargée (' + path.relative(ROOT, cached) + ')'; }
    if (text === null && def.file) {
      text = readMaybeGz(path.join(ROOT, def.file));
      origin = 'figée dans le dépôt (' + def.file + ')';
    }
    if (def.rust) {
      text = nyxRules(path.join(ROOT, def.rust)) + '\n' + (text || '');
      origin = 'règles maison (' + def.rust + (def.file ? ' + ' + def.file : '') + ')';
    }
    out.push({ def, text, origin });
  }
  for (const spec of args.extra) {
    const [file, category = 'nyx'] = spec.split(/:(?=[a-z]+$)/);
    const id = 'extra-' + path.basename(file).replace(/\W+/g, '-');
    out.push({ def: { id, title: path.basename(file), category, license: 'test' }, text: fs.readFileSync(path.resolve(file), 'utf8'), origin: 'ajoutée (--extra)' });
  }
  return out;
}

// Découpe une liste en morceaux par catégorie (sections `! *** … ***`).
function chunks(def, text) {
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

// ── Construction d'une cible ──────────────────────────────────────────────
const ENV = {
  chromium: ['env_chromium', 'env_mv3', 'ext_ublock', 'cap_user_stylesheet'],
  firefox: ['env_firefox', 'env_mv3', 'ext_ublock', 'cap_user_stylesheet'],
};

function convert(target, lists, redirects, library) {
  const env = ENV[target];
  const knownScriptlet = (n) => library.names.has(n);
  const ctx = { redirects: redirects.aliases, badfilters: new Set(), regex: REGEX };
  const parsed = [];
  for (const { def, text } of lists) {
    if (text === null) continue;
    for (const ch of chunks(def, text)) {
      const p = abp.parseList(ch.text, { env, knownScriptlet });
      p.badfilters.forEach((b) => ctx.badfilters.add(b));
      parsed.push({ def, category: ch.category, p });
    }
  }
  const entries = [];
  const skipped = [];
  for (const { def, category, p } of parsed) {
    for (const n of p.network) entries.push({ f: n.f, line: n.line, list: def.id, category });
    for (const s of p.skipped) skipped.push({ line: s.line, list: def.id, reason: s.reason });
  }
  const conv = abp.convertNetwork(entries, ctx);
  skipped.push(...conv.skipped);

  // Jeux de règles : exceptions → base (toujours actif), le reste par
  // catégorie.
  const byRuleset = new Map(config.rulesets.map((r) => [r.id, []]));
  for (const r of conv.rules) {
    const rs = r.kind === 'allow' ? 'base' : r.category;
    byRuleset.get(rs).push(r);
  }
  // Budgets : 30 000 règles statiques garanties par Chrome pour l'ensemble
  // des jeux actifs, 1 000 expressions régulières. Chaque jeu a sa part ;
  // ce qu'un jeu n'utilise pas revient aux jeux qui débordent, au prorata
  // de leur dépassement.
  const share = (key, total) => {
    const demand = config.rulesets.map((rs) => byRuleset.get(rs.id).filter((r) => key === 'regex' ? r.kind === 'regex' : true).length);
    const base = config.rulesets.map((rs) => rs[key === 'regex' ? 'regex' : 'budget']);
    const given = demand.map((d, i) => Math.min(d, base[i]));
    let left = total - given.reduce((a, b) => a + b, 0);
    const excess = demand.map((d, i) => Math.max(0, d - given[i]));
    const sumEx = excess.reduce((a, b) => a + b, 0);
    if (sumEx && left > 0) {
      const extra = excess.map((e) => Math.floor((e / sumEx) * left));
      return given.map((g, i) => g + Math.min(excess[i], extra[i]));
    }
    return given.map((g, i) => Math.max(g, Math.min(base[i], demand[i])));
  };
  const budgets = share('rules', 30000);
  const regexBudgets = share('regex', 1000);
  const rulesets = [];
  for (const [i, rs] of config.rulesets.entries()) {
    const packed = abp.packRuleset(byRuleset.get(rs.id), budgets[i], regexBudgets[i], 1);
    for (const d of packed.dropped) skipped.push(d);
    const domains = packed.rules.reduce((n, r) => n + (r.condition.requestDomains ? r.condition.requestDomains.length : 0), 0);
    rulesets.push({ id: rs.id, rules: packed.rules, regex: packed.regex, domains, dropped: packed.dropped.length, candidates: byRuleset.get(rs.id).length, budget: budgets[i], def: rs });
  }

  // Cosmétique par (liste, catégorie) ; scriptlets réunis par catégorie.
  const cosmetic = [];
  const scriptlets = new Map(); // catégorie → { js:{}, jx:{} }
  const allExc = {};
  for (const { def, category, p } of parsed) {
    const c = p.cosmetic;
    for (const e of conv.cosmeticExceptions.filter((x) => x.list === def.id)) {
      const k = { elemhide: 'eh', generichide: 'gh', specifichide: 'sh' }[e.what];
      c[k].push(...e.hosts);
    }
    const canon = (n) => library.names.get(n) || n;
    if (!scriptlets.has(category)) scriptlets.set(category, { js: {}, jx: {} });
    const sl = scriptlets.get(category);
    for (const [h, calls] of Object.entries(c.js)) for (const call of calls) (sl.js[h] || (sl.js[h] = [])).push([canon(call[0])].concat(call.slice(1)));
    for (const [h, names] of Object.entries(c.jx)) for (const n of names) (allExc[h] || (allExc[h] = [])).push(n ? canon(n) : '');
    c.js = {}; c.jx = {};
    abp.dedupeCosmetic(c);
    const size = Object.keys(c.s).length + Object.keys(c.g.c).length + Object.keys(c.g.i).length + c.g.x.length + Object.keys(c.p).length + Object.keys(c.e).length + c.ge.length + c.gh.length + c.eh.length;
    if (!size) continue;
    cosmetic.push({ list: def.id, category, file: `rules/cosmetic/${def.id}.${category}.json`, data: c });
  }
  for (const h in allExc) allExc[h] = Array.from(new Set(allExc[h]));

  // Clés des filtres (mise à jour des listes) : empreinte de chaque ligne,
  // et pour les règles non fusionnées, le jeu et l'id DNR à désactiver si
  // la ligne disparaît de la liste officielle.
  const keys = new Map();
  for (const { def } of parsed) if (!keys.has(def.id)) keys.set(def.id, { all: new Set(), map: {} });
  for (const e of entries) keys.get(e.list).all.add(abp.hash(e.line));
  for (const rs of rulesets) {
    for (const r of byRuleset.get(rs.id)) {
      if (r.id && r.line && !r.dupOf && keys.has(r.list)) keys.get(r.list).map[abp.hash(r.line)] = [rs.id, r.id];
    }
  }
  return { rulesets, cosmetic, scriptlets, allExc, popups: Array.from(conv.popups).sort(), skipped, keys, parsed };
}

function scriptletBundle(category, data, exceptions, library) {
  const js = {};
  let calls = 0;
  for (const [h, list] of Object.entries(data.js)) {
    const seen = new Set();
    js[h] = list.filter((c) => { const k = JSON.stringify(c); if (seen.has(k) || !library.fns.has(c[0])) return false; seen.add(k); return true; });
    calls += js[h].length;
    if (!js[h].length) delete js[h];
  }
  const fnMap = '{' + Array.from(library.fns, ([n, f]) => JSON.stringify(n) + ':' + f).join(',') + '}';
  const code = `/* NyxGuard — scriptlets « ${category} », générés à la construction depuis les listes
 * (arguments = données) et la bibliothèque de Nyx (crates/nyx-core/src/adfilter/scriptlets.js).
 * Monde de la page, début du document, seulement sur les sites qui en ont. */
(function () {
  'use strict';
  var H = location.hostname;
  if (!H) return;
  var M = ${JSON.stringify(js)};
  var X = ${JSON.stringify(exceptions)};
  var todo = [], off = Object.create(null);
  // Hôte et ses suffixes, puis ses formes « entité » (site.* = tout pays).
  var keys = [], h, i, j;
  for (h = H.toLowerCase(); h;) { keys.push(h); j = h.indexOf('.'); if (j < 0) break; h = h.slice(j + 1); }
  for (i = keys.length - 2; i >= 0; i--) for (j = keys[i].indexOf('.'); j > 0; j = keys[i].indexOf('.', j + 1)) keys.push(keys[i].slice(0, j) + '.*');
  for (var q = 0; q < keys.length; q++) {
    var x = X[keys[q]], m = M[keys[q]];
    if (x) for (i = 0; i < x.length; i++) off[x[i]] = 1;
    if (m) for (i = 0; i < m.length; i++) todo.push(m[i]);
  }
  if (off[''] || !todo.length) return;
${library.code}
  var F = ${fnMap};
  var done = Object.create(null);
  for (var k = 0; k < todo.length; k++) {
    var c = todo[k], key = JSON.stringify(c);
    if (off[c[0]] || done[key] || !F[c[0]]) continue;
    done[key] = 1;
    try { F[c[0]].apply(null, c.slice(1)); } catch (e) { }
  }
})();
`;
  return { code, hosts: Object.keys(js).sort(), calls };
}

function manifest(target, rulesets) {
  const m = {
    manifest_version: 3,
    name: '__MSG_extName__',
    short_name: 'NyxGuard',
    version: VERSION,
    description: '__MSG_extDescription__',
    default_locale: 'fr',
    icons: { 16: 'icons/nyxguard-16.png', 32: 'icons/nyxguard-32.png', 48: 'icons/nyxguard-48.png', 128: 'icons/nyxguard-128.png' },
    action: {
      default_popup: 'popup/popup.html',
      default_title: '__MSG_extName__',
      default_icon: { 16: 'icons/nyxguard-16.png', 32: 'icons/nyxguard-32.png', 48: 'icons/nyxguard-48.png' },
    },
    options_ui: { page: 'options/options.html', open_in_tab: true },
    permissions: ['declarativeNetRequest', 'declarativeNetRequestFeedback', 'scripting', 'storage', 'alarms'],
    host_permissions: ['<all_urls>'],
    declarative_net_request: {
      rule_resources: rulesets.map((r) => ({ id: r.id, enabled: r.def.default !== false, path: `rules/${r.id}.json` })),
    },
    web_accessible_resources: [{ resources: ['redirects/*'], matches: ['<all_urls>'] }],
    content_security_policy: { extension_pages: "script-src 'self'; object-src 'none'; base-uri 'none'" },
  };
  if (target === 'chromium') {
    m.minimum_chrome_version = '111';
    m.background = { service_worker: 'background.js' };
  } else {
    m.background = { scripts: ['background.js'] };
    m.browser_specific_settings = {
      gecko: {
        id: 'nyxguard@nyx',
        // 140 (ESR) : première version qui connaît data_collection_permissions,
        // exigé par addons.mozilla.org ; DNR, world MAIN et storage.session y sont.
        strict_min_version: '140.0',
        data_collection_permissions: { required: ['none'] },
      },
      gecko_android: { strict_min_version: '142.0' },
    };
  }
  return m;
}

function walk(dir, base = dir) {
  const out = [];
  for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
    const p = path.join(dir, e.name);
    if (e.isDirectory()) out.push(...walk(p, base));
    else out.push(path.relative(base, p).split(path.sep).join('/'));
  }
  return out;
}

function buildTarget(target, lists, redirects, library) {
  const t0 = Date.now();
  const res = convert(target, lists, redirects, library);
  const files = new Map(); // chemin → Buffer|string
  const put = (p, d) => files.set(p, typeof d === 'string' || Buffer.isBuffer(d) ? d : JSON.stringify(d));

  // Code de l'extension.
  const src = path.join(EXT, 'src');
  const shared = ['shared/abp.js', 'shared/common.js'].map((f) => fs.readFileSync(path.join(src, f), 'utf8'));
  put('background.js', '// NyxGuard — généré par build.mjs (abp.js + common.js + background.js).\n' + shared.join('\n') + '\n' + fs.readFileSync(path.join(src, 'background.js'), 'utf8'));
  for (const f of walk(src)) {
    if (f === 'background.js' || f === 'shared/abp.js') continue;
    put(f, fs.readFileSync(path.join(src, f)));
  }
  for (const f of walk(path.join(EXT, '_locales'))) put('_locales/' + f, fs.readFileSync(path.join(EXT, '_locales', f)));
  for (const [p, d] of Object.entries(ICONS)) put(p, d);
  for (const [n, d] of Object.entries(redirects.files)) put('redirects/' + n, d);

  // Règles.
  for (const rs of res.rulesets) put(`rules/${rs.id}.json`, JSON.stringify(rs.rules));
  for (const c of res.cosmetic) put(c.file, JSON.stringify(c.data));
  const slHosts = {};
  const slStats = {};
  for (const [cat, data] of res.scriptlets) {
    const b = scriptletBundle(cat, data, res.allExc, library);
    if (!b.hosts.length) continue;
    put(`content/scriptlets-${cat}.js`, b.code);
    slHosts[cat] = b.hosts;
    slStats[cat] = { hosts: b.hosts.length, calls: b.calls };
  }
  put('rules/scriptlets.json', slHosts);
  put('rules/popups.json', res.popups);
  put('rules/redirects.json', redirects.aliases);
  for (const [id, k] of res.keys) put(`rules/keys/${id}.json`, { all: Array.from(k.all).join(','), map: k.map });

  const listsMeta = lists.map(({ def, text, origin }) => {
    const h = text ? headerInfo(text) : {};
    return {
      id: def.id, title: def.title, category: def.category, license: def.license, urls: def.urls || [],
      sections: def.sections || null, present: text !== null, origin: text !== null ? origin : 'absente (hors ligne)',
      modified: h.modified || '', version: h.version || '', lines: text ? text.split('\n').length : 0,
    };
  });
  const meta = {
    version: VERSION, target, built: new Date().toISOString(),
    lists: listsMeta,
    rulesets: res.rulesets.map((r) => ({ id: r.id, rules: r.rules.length, regex: r.regex, domains: r.domains, dropped: r.dropped, candidates: r.candidates, budget: r.budget, always: !!r.def.always, default: r.def.default !== false })),
    cosmetic: res.cosmetic.map((c) => ({ list: c.list, category: c.category, file: c.file })),
    scriptlets: slStats,
    popups: res.popups.length,
  };
  put('rules/meta.json', meta);
  put('manifest.json', JSON.stringify(manifest(target, res.rulesets), null, 2));

  // Écriture du dossier et du zip.
  const dir = path.join(args.out, target);
  fs.rmSync(dir, { recursive: true, force: true });
  for (const [p, d] of files) {
    const fp = path.join(dir, p);
    fs.mkdirSync(path.dirname(fp), { recursive: true });
    fs.writeFileSync(fp, d);
  }
  if (args.zip) {
    const zip = makeZip(Array.from(files, ([name, data]) => ({ name, data: Buffer.isBuffer(data) ? data : Buffer.from(data) })));
    fs.writeFileSync(path.join(args.out, `nyxguard-${target}.zip`), zip);
  }

  // Rapport.
  const rep = path.join(args.out, 'report');
  fs.mkdirSync(rep, { recursive: true });
  const reasons = {};
  for (const s of res.skipped) {
    const k = s.reason;
    reasons[k] = (reasons[k] || 0) + 1;
  }
  const report = {
    target, version: VERSION, built: meta.built, rulesets: meta.rulesets, lists: listsMeta,
    cosmetic: res.cosmetic.map((c) => ({
      list: c.list, category: c.category,
      specificHosts: Object.keys(c.data.s).length, genericIndexed: Object.keys(c.data.g.c).length + Object.keys(c.data.g.i).length,
      genericComplex: c.data.g.x.length, proceduralHosts: Object.keys(c.data.p).length,
    })),
    scriptlets: slStats, popups: res.popups.length,
    skipped: { total: res.skipped.length, byReason: Object.fromEntries(Object.entries(reasons).sort((a, b) => b[1] - a[1])) },
  };
  fs.writeFileSync(path.join(rep, `${target}.json`), JSON.stringify(report, null, 2));
  fs.writeFileSync(path.join(rep, `${target}-ecartees.tsv`),
    'raison\tliste\tligne\n' + res.skipped.map((s) => `${s.reason}\t${s.list || ''}\t${String(s.line || '').replace(/\s+/g, ' ').slice(0, 300)}`).join('\n') + '\n');

  const total = res.rulesets.reduce((n, r) => n + r.rules.length, 0);
  const regex = res.rulesets.reduce((n, r) => n + r.regex, 0);
  log(`\n${target} — ${total} règles statiques (${regex} regex), ${files.size} fichiers, ${Date.now() - t0} ms`);
  for (const r of meta.rulesets) log(`  ${r.id.padEnd(11)} ${String(r.rules).padStart(6)} règles  ${String(r.regex).padStart(4)} regex  ${String(r.domains).padStart(6)} domaines  ${r.dropped ? r.dropped + ' hors budget' : ''}`);
  log(`  écartées : ${res.skipped.length} (détail : ${path.relative(ROOT, path.join(rep, target + '-ecartees.tsv'))})`);
  if (total > 30000) throw new Error('plus de 30 000 règles statiques : au-delà du minimum garanti par Chrome');
  if (regex > 1000) throw new Error('plus de 1000 expressions régulières');
  return report;
}

// ── Principal ────────────────────────────────────────────────────────────
const lists = await loadLists();
log('NyxGuard ' + VERSION + ' — listes :');
for (const l of lists) log(`  ${l.def.id.padEnd(24)} ${l.text === null ? 'absente (hors ligne) — la CI la télécharge' : l.origin}`);
const ICONS = iconFiles();
const redirects = redirectResources(path.join(ROOT, 'crates/nyx-core/src/adfilter/resources.rs'));
const library = scriptletLibrary(path.join(ROOT, 'crates/nyx-core/src/adfilter/scriptlets.js'));
fs.mkdirSync(args.out, { recursive: true });
const targets = args.target === 'all' ? ['chromium', 'firefox'] : [args.target];
for (const t of targets) if (!ENV[t]) throw new Error('cible inconnue : ' + t);
// Expressions régulières : un premier passage les recense, Chromium dit
// lesquelles il accepte, puis la vraie construction écarte les autres.
for (const t of targets) convert(t, lists, redirects, library);
const verdict = await checkRegexes(REGEX.seen, { require: args.regexCheck, log });
for (const [re, why] of verdict) REGEX.refused.set(re, why);
if (verdict.size) log(`Expressions régulières refusées par le navigateur : ${verdict.size} sur ${REGEX.seen.size}`);
for (const t of targets) buildTarget(t, lists, redirects, library);
if (args.zip) log('\nArchives : ' + targets.map((t) => path.relative(ROOT, path.join(args.out, `nyxguard-${t}.zip`))).join(', '));
