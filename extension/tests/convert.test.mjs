// Tests unitaires du convertisseur (listes Adblock / uBO → DNR) et des
// aides communes. Node seul : `node --test extension/tests/`.
import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';

const require = createRequire(import.meta.url);
const A = require('../src/shared/abp.js');
const C = require('../src/shared/common.js');
const HERE = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(HERE, '../..');

const REDIRECTS = { 'noop.js': '/redirects/noop.js', noopjs: '/redirects/noop.js', 'googletagservices_gpt.js': '/redirects/googletagservices_gpt.js' };
const conv = (line, ctx) => A.toDnr(A.parseNetwork(line), Object.assign({ redirects: REDIRECTS }, ctx));

test('||domaine^ → fusion en requestDomains', () => {
  const r = conv('||ads.example.com^');
  assert.equal(r.merge, 'ads.example.com');
  assert.deepEqual(r.rule.action, { type: 'block' });
  assert.equal(r.rule.priority, A.P.BLOCK);
  assert.equal(r.rule.condition.urlFilter, undefined);
  const out = A.convertNetwork(['||a.example^', '||b.example^', '||sub.a.example^', '||c.example^$third-party']
    .map((line) => ({ f: A.parseNetwork(line), line, list: 'l', category: 'ads' })), {});
  const merged = out.rules.find((r) => r.kind === 'domain' && !r.rule.condition.domainType);
  assert.deepEqual(merged.rule.condition.requestDomains, ['a.example', 'b.example'], 'sous-domaine redondant retiré');
  const third = out.rules.find((r) => r.rule.condition.domainType === 'thirdParty');
  assert.deepEqual(third.rule.condition.requestDomains, ['c.example']);
});

test('ancres, joker, séparateur, casse', () => {
  assert.equal(conv('|https://x.example/ad^').rule.condition.urlFilter, '|https://x.example/ad^');
  assert.equal(conv('/Banner/*.GIF|').rule.condition.urlFilter, '/banner/*.gif|');
  const mc = conv('/Banner/*$match-case');
  assert.equal(mc.rule.condition.urlFilter, '/Banner/*');
  assert.equal(mc.rule.condition.isUrlFilterCaseSensitive, true);
  assert.equal(conv('||x.example/path^').rule.condition.urlFilter, '||x.example/path^');
  assert.ok(conv('ab').skip, 'motif trop court');
  assert.ok(conv('/a|b|*;x;').skip, 'barre au milieu');
});

test('$third-party, $domain=, $to=, $denyallow, $method', () => {
  const r = conv('/pub/*$third-party,domain=a.example|~b.a.example');
  assert.equal(r.rule.condition.domainType, 'thirdParty');
  assert.deepEqual(r.rule.condition.initiatorDomains, ['a.example']);
  assert.deepEqual(r.rule.condition.excludedInitiatorDomains, ['b.a.example']);
  assert.equal(conv('/x/*$1p').rule.condition.domainType, 'firstParty');
  assert.equal(conv('/x/*$~third-party').rule.condition.domainType, 'firstParty');
  const to = conv('*$script,to=cdn.example|~ok.cdn.example,domain=site.example');
  assert.deepEqual(to.rule.condition.requestDomains, ['cdn.example']);
  assert.deepEqual(to.rule.condition.excludedRequestDomains, ['ok.cdn.example']);
  const da = conv('*$script,3p,denyallow=cdn.example,domain=site.example');
  assert.deepEqual(da.rule.condition.excludedRequestDomains, ['cdn.example']);
  const m = conv('/api/x$method=post|~get,domain=s.example');
  assert.deepEqual(m.rule.condition.requestMethods, ['post']);
  assert.deepEqual(m.rule.condition.excludedRequestMethods, ['get']);
  // Entités : google.* développé, jamais un joker de domaine.
  const e = conv('/ad.js$domain=google.*');
  assert.ok(e.rule.condition.initiatorDomains.includes('google.fr') && e.rule.condition.initiatorDomains.includes('google.co.uk'));
  assert.ok(conv('/ad.js$domain=/re/').skip);
});

test('types de ressource, négations, document jamais bloqué', () => {
  assert.deepEqual(conv('/ad/*$script,image,xhr,subdocument,css').rule.condition.resourceTypes, ['script', 'image', 'xmlhttprequest', 'sub_frame', 'stylesheet']);
  const neg = conv('/ad/*$~image,~script');
  assert.deepEqual(neg.rule.condition.excludedResourceTypes.sort(), ['image', 'main_frame', 'script']);
  assert.equal(conv('/ad/*$ping,beacon,websocket,font,media,object,other').rule.condition.resourceTypes.length, 6);
  // Une page demandée n'est jamais bloquée par les listes publicitaires.
  const doc = conv('||trap.example^$document');
  assert.deepEqual(doc.popup, ['trap.example']);
  assert.equal(doc.rule, undefined);
  const all = conv('||all.example^$all');
  assert.ok(!all.rule.condition.resourceTypes.includes('main_frame'));
  assert.deepEqual(all.popup, ['all.example']);
  assert.deepEqual(conv('||pop.example^$popup').popup, ['pop.example']);
  assert.ok(conv('/pop/*$popup').skip);
});

test('exceptions @@, $important, $document (allowAllRequests)', () => {
  const a = conv('@@||cdn.example/ads.js$script');
  assert.equal(a.rule.action.type, 'allow');
  assert.equal(a.rule.priority, A.P.ALLOW);
  const imp = conv('||tracker.example^$important');
  assert.equal(imp.rule.priority, A.P.IMPORTANT);
  assert.ok(A.P.IMPORTANT > A.P.ALLOW && A.P.ALLOW > A.P.BLOCK);
  const d = conv('@@||site.example^$document');
  assert.equal(d.rule.action.type, 'allowAllRequests');
  assert.deepEqual(d.rule.condition.resourceTypes, ['main_frame', 'sub_frame']);
  assert.equal(d.merge, 'site.example');
  const dd = conv('@@$document,domain=site.example');
  assert.ok(dd.skip || dd.rule.condition.requestDomains);
  const gh = conv('@@||site.example^$generichide');
  assert.deepEqual(gh.cosmeticException, { what: 'generichide', hosts: ['site.example'] });
  assert.equal(conv('@@||site.example^$elemhide').cosmeticException.what, 'elemhide');
});

test('redirections neutres, removeparam, options écartées', () => {
  const r = conv('||ads.example/gpt.js$script,redirect=googletagservices_gpt.js');
  assert.deepEqual(r.rule.action, { type: 'redirect', redirect: { extensionPath: '/redirects/googletagservices_gpt.js' } });
  assert.equal(r.rule.priority, A.P.REDIRECT);
  const u = conv('||ads.example/x.js$script,redirect=inconnu.js');
  assert.equal(u.rule.action.type, 'block', 'ressource inconnue → blocage');
  const rp = conv('$removeparam=fbclid');
  assert.deepEqual(rp.rule.action.redirect.transform, { queryTransform: { removeParams: ['fbclid'] } });
  assert.equal(rp.rule.condition.urlFilter, 'fbclid=');
  assert.ok(conv('$removeparam=/^utm_/').skip);
  for (const l of ['||x.example^$csp=script-src none', '||x.example^$redirect-rule=noop.js', '||x.example^$replace=/a/b/', '||x.example^$header=via', '||x.example^$frobnicate']) {
    assert.ok(conv(l).skip, l);
  }
  assert.ok(conv('*').skip, 'règle sans motif');
  assert.ok(conv('$third-party').skip, 'trop large');
});

test('expressions régulières : RE2 seulement', () => {
  const ok = conv('/^https?:\\/\\/[a-z]+\\.example\\/ad[0-9]+\\.js/$script');
  assert.equal(ok.rule.condition.regexFilter, '^https?:\\/\\/[a-z]+\\.example\\/ad[0-9]+\\.js');
  assert.ok(conv('/(?!good)bad/').skip, 'anticipation');
  assert.ok(conv('/(a)\\1/').skip, 'rétro-référence');
  assert.equal(A.parseNetwork('/ads\\$/$popup').popup, true, '$ final dans la regex');
});

test('$badfilter annule une règle', () => {
  const list = '||a.example^$third-party\n||a.example^$third-party,badfilter\n||b.example^\n';
  const p = A.parseList(list, {});
  const out = A.convertNetwork(p.network.map((n) => ({ f: n.f, line: n.line, list: 'l', category: 'ads' })), { badfilters: p.badfilters });
  assert.equal(out.skipped.length, 1);
  assert.equal(out.skipped[0].reason, 'annulée par $badfilter');
});

test('!#if de uBlock Origin', () => {
  const text = 'a\n!#if env_firefox\nff\n!#else\nnotff\n!#endif\n!#if env_mv3 && !cap_html_filtering\nmv3\n!#endif\nz';
  assert.deepEqual(A.preprocess(text, ['env_chromium', 'env_mv3']), ['a', 'notff', 'mv3', 'z']);
  assert.deepEqual(A.preprocess(text, ['env_firefox', 'env_mv3']), ['a', 'ff', 'mv3', 'z']);
  assert.deepEqual(A.preprocess('!#endif\n!#if x\nq', []), []);
});

test('cosmétique : générique indexé, complexe, par site, exceptions', () => {
  const p = A.parseList([
    '##.ad-slot', '###top-ad > div', '##div[data-ad]', 'site.example##.promo', 'a.example,~b.a.example##.x',
    'site.example#@#.ad-slot', '#@#.general', '~skip.example##.y', 'google.*##.g-ad',
    'site.example##.sponsor:has-text(Sponsorisé)', 'site.example##.z:upward(2)', 'site.example##.w:style(opacity: 0 !important)',
    'site.example##.v:remove()', 'site.example##.k {top: 0 !important}', 'site.example##a:has(span:has-text(Ad))',
    'site.example##+js(set, canRunAds, true)', 'site.example#@#+js(aopr, x)', '##+js(nowoif)',
    'site.example##^script:has-text(ad)', 'site.example#%#window.x=1', 'site.example##.bad{', 'site.example##.q:style(background: url(x))',
  ].join('\n'), { knownScriptlet: (n) => ['set', 'aopr', 'nowoif'].includes(n) });
  const c = p.cosmetic;
  assert.deepEqual(c.g.c['ad-slot'], ['.ad-slot']);
  assert.deepEqual(c.g.i['top-ad'], ['#top-ad > div']);
  assert.deepEqual(c.g.x, ['div[data-ad]']);
  assert.deepEqual(c.s['site.example'], ['.promo']);
  assert.deepEqual(c.s['a.example'], ['.x']);
  assert.deepEqual(c.e['b.a.example'], ['.x']);
  assert.deepEqual(c.e['site.example'].includes('.ad-slot'), true);
  assert.deepEqual(c.ge, ['.general']);
  assert.deepEqual(c.g.c.y, ['.y']);
  assert.deepEqual(c.e['skip.example'], ['.y']);
  // Côté page, l'entité reste compacte ; hostChain() la retrouve pour tout pays.
  assert.ok(c.s['google.*'] && !c.s['google.fr'], 'entité gardée compacte');
  assert.ok(A.hostChain('www.google.fr').includes('google.*'), 'hostChain : forme entité');
  assert.ok(A.hostChain('news.google.co.uk').includes('google.*'), 'hostChain : entité, pays en deux parties');
  const proc = c.p['site.example'].map((j) => JSON.parse(j));
  const ht = proc.find((x) => x.raw === '.sponsor:has-text(Sponsorisé)');
  assert.deepEqual(ht.selector, [{ type: 'css-selector', arg: '.sponsor' }, { type: 'has-text', arg: 'Sponsorisé' }]);
  assert.deepEqual(proc.find((x) => x.raw === '.z:upward(2)').selector[1], { type: 'upward', arg: '2' });
  assert.deepEqual(proc.find((x) => x.raw.startsWith('.w')), { raw: '.w:style(opacity: 0 !important)', css: '.w', style: 'opacity: 0 !important' });
  assert.deepEqual(proc.find((x) => x.raw === '.v:remove()').action, { type: 'remove', arg: '' });
  assert.deepEqual(proc.find((x) => x.raw.startsWith('.k')), { raw: '.k {top: 0 !important}', css: '.k', style: 'top: 0 !important' });
  assert.equal(proc.find((x) => x.raw.startsWith('a:has')).selector[1].type, 'has');
  assert.deepEqual(c.js['site.example'], [['set', 'canRunAds', 'true']]);
  assert.deepEqual(c.jx['site.example'], ['aopr']);
  const reasons = p.skipped.map((s) => s.reason);
  assert.ok(reasons.includes('scriptlet générique (jamais partout)'));
  assert.ok(reasons.includes('filtrage HTML (indisponible en MV3)'));
  assert.ok(reasons.includes('script AdGuard (jamais de code des listes)'));
  assert.ok(reasons.some((r) => /mal formé|accolade/.test(r)));
  assert.ok(reasons.includes(':style() dangereux') || reasons.includes('style dangereux'));
});

test('scriptlets : arguments, virgules échappées, guillemets', () => {
  assert.deepEqual(A.parseScriptlet('+js(set, a.b, true)'), { name: 'set', args: ['a.b', 'true'] });
  assert.deepEqual(A.parseScriptlet("+js(rmnt, script, '/a,b/')"), { name: 'rmnt', args: ['script', '/a,b/'] });
  assert.deepEqual(A.parseScriptlet('+js(aeld, click, a\\,b)'), { name: 'aeld', args: ['click', 'a,b'] });
  assert.deepEqual(A.parseScriptlet('+js(nowoif.js)'), { name: 'nowoif', args: [] });
});

test('budget : utilité, dédoublonnage, regex à part', () => {
  const items = [
    { rule: { priority: 1, action: { type: 'block' }, condition: { urlFilter: '/x/', initiatorDomains: ['s.example'] } }, kind: 'pattern', line: 'site' },
    { rule: { priority: 1, action: { type: 'block' }, condition: { urlFilter: '/g/' } }, kind: 'pattern', line: 'gen' },
    { rule: { priority: 1, action: { type: 'block' }, condition: { urlFilter: '/g/' } }, kind: 'pattern', line: 'gen-dup' },
    { rule: { priority: 1, action: { type: 'block' }, condition: { regexFilter: 'a+' } }, kind: 'regex', line: 're1' },
    { rule: { priority: 1, action: { type: 'block' }, condition: { regexFilter: 'b+' } }, kind: 'regex', line: 're2' },
    { rule: { priority: 1, action: { type: 'block' }, condition: { requestDomains: ['d.example'] } }, kind: 'domain', lines: ['||d.example^'] },
  ];
  const p = A.packRuleset(items, 3, 1, 1);
  assert.equal(p.rules.length, 3);
  assert.deepEqual(p.rules.map((r) => r.id), [1, 2, 3]);
  assert.deepEqual(p.rules[0].condition.requestDomains, ['d.example'], 'domaines d\'abord');
  assert.equal(p.rules[1].condition.urlFilter, '/g/');
  assert.ok(p.dropped.some((d) => d.reason.startsWith('budget de règles')));
  const wide = A.packRuleset(items, 10, 1, 1);
  assert.equal(wide.rules.length, 4, 'doublon écarté');
  assert.equal(wide.regex, 1);
  assert.ok(wide.dropped.some((d) => d.reason.startsWith('budget d\'expressions')));
});

test('règles perso : priorités, erreurs, cosmétique', () => {
  const r = A.parseUserRules('! commentaire\n||perso.example^\n@@||ami.example^\nsite.example##.bandeau\n||x.example^$frob\n||page.example^$document\n', { redirects: REDIRECTS });
  assert.equal(r.rules.length, 2);
  assert.equal(r.rules[0].rule.priority, A.P.USER_BLOCK);
  assert.deepEqual(r.rules[0].rule.condition.requestDomains, ['perso.example']);
  assert.equal(r.rules[1].rule.priority, A.P.USER_ALLOW);
  assert.ok(A.P.PAUSE > A.P.USER_ALLOW && A.P.USER_ALLOW > A.P.USER_BLOCK && A.P.USER_BLOCK > A.P.IMPORTANT);
  assert.deepEqual(r.cosmetic.s['site.example'], ['.bandeau']);
  assert.deepEqual(r.errors.map((e) => e.n), [5, 6]);
});

test('réglages : nettoyage, import / export, domaines', () => {
  assert.equal(C.normalizeDomain('https://www.Exemple.fr/page?x'), 'exemple.fr');
  assert.equal(C.normalizeDomain('pas un domaine'), '');
  assert.equal(C.siteOf('www.recettes.fr'), 'recettes.fr');
  assert.ok(C.isPaused('a.b.exemple.fr', ['exemple.fr']) && !C.isPaused('exemple.fr.evil', ['exemple.fr']));
  const s = C.sanitizeSettings({ rulesets: { ads: false, bogus: true }, paused: ['WWW.A.fr', 'a.fr', 'x'], popups: 'oui', custom: 42 });
  assert.equal(s.rulesets.ads, false);
  assert.equal(s.rulesets.trackers, true);
  assert.equal(s.rulesets.bogus, undefined);
  assert.deepEqual(s.paused, ['a.fr']);
  assert.equal(s.popups, true);
  assert.equal(s.custom, '');
  const back = C.parseImport(C.exportSettings(s, '1.0.0'));
  assert.deepEqual(back, s);
  assert.throws(() => C.parseImport('{"settings":{}}'));
  assert.throws(() => C.parseImport('pas du json'));
});

test('construction réelle : listes du dépôt, limites de Chrome, rapport', () => {
  const dist = path.join(ROOT, 'extension/dist');
  const report = path.join(dist, 'report/chromium.json');
  if (!fs.existsSync(report)) return test.skip?.('construire d\'abord : node extension/build.mjs');
  const r = JSON.parse(fs.readFileSync(report, 'utf8'));
  const total = r.rulesets.reduce((n, x) => n + x.rules, 0);
  assert.ok(total > 5000 && total <= 30000, 'règles statiques : ' + total);
  assert.ok(r.rulesets.reduce((n, x) => n + x.regex, 0) <= 1000);
  for (const id of ['base', 'ads', 'trackers', 'annoyances', 'cookies', 'nyx']) assert.ok(r.rulesets.some((x) => x.id === id), id);
  const ads = JSON.parse(fs.readFileSync(path.join(dist, 'chromium/rules/ads.json'), 'utf8'));
  const ids = new Set(ads.map((x) => x.id));
  assert.equal(ids.size, ads.length, 'ids uniques');
  assert.ok(ads.some((x) => (x.condition.requestDomains || []).includes('adnxs.com')), 'EasyList : ||adnxs.com^');
  const nyx = JSON.parse(fs.readFileSync(path.join(dist, 'chromium/rules/nyx.json'), 'utf8'));
  assert.ok(nyx.some((x) => x.action.type === 'redirect' && x.action.redirect.transform));
  const m = JSON.parse(fs.readFileSync(path.join(dist, 'chromium/manifest.json'), 'utf8'));
  assert.equal(m.manifest_version, 3);
  assert.equal(m.version, fs.readFileSync(path.join(ROOT, 'VERSION'), 'utf8').trim().replace(/^v/, ''));
  const ff = JSON.parse(fs.readFileSync(path.join(dist, 'firefox/manifest.json'), 'utf8'));
  assert.deepEqual(ff.background, { scripts: ['background.js'] });
  assert.ok(ff.browser_specific_settings.gecko.id);
});
