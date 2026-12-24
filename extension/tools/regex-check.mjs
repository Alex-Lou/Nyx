// Vérification des expressions régulières par le vrai moteur de Chrome.
//
// Chrome refuse de charger TOUTE l'extension si une seule règle statique
// porte une expression que RE2 n'accepte pas (syntaxe, ou mémoire : la
// limite est basse, `[a-z]{100,}` suffit à la dépasser). On demande donc
// à Chromium (Playwright) `declarativeNetRequest.isRegexSupported` pour
// chacune, depuis une extension jetable. Sans navigateur disponible : repli
// prudent qui écarte toute répétition comptée longue (`{n}` ≥ 8), avec un
// avertissement ; `--regex-check` rend la vérification obligatoire (CI).
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { createRequire } from 'node:module';

function loadPlaywright() {
  const require = createRequire(import.meta.url);
  try { return require('playwright'); } catch (e) { return null; }
}

// Repli sans navigateur : refuse ce qui ressemble aux cas connus.
export function heuristicProblem(re) {
  const rx = /\{(\d+)(?:,(\d*))?\}/g;
  let m;
  while ((m = rx.exec(re))) {
    const hi = m[2] === undefined ? +m[1] : m[2] === '' ? +m[1] : +m[2];
    if (Math.max(+m[1], hi) >= 8) return 'répétition longue (non vérifiée)';
  }
  return '';
}

export async function checkRegexes(seen, { require: mustCheck = false, log = () => {} } = {}) {
  const out = new Map();
  if (!seen.size) return out;
  const pw = loadPlaywright();
  if (!pw) {
    if (mustCheck) throw new Error('--regex-check : Playwright introuvable (NODE_PATH ?)');
    for (const re of seen.keys()) { const p = heuristicProblem(re); if (p) out.set(re, p); }
    log('Avertissement : pas de Chromium pour vérifier les expressions régulières, repli prudent.');
    return out;
  }
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'nyxguard-rx-'));
  fs.writeFileSync(path.join(dir, 'manifest.json'), JSON.stringify({
    manifest_version: 3, name: 'rx', version: '1', permissions: ['declarativeNetRequest'], background: { service_worker: 'sw.js' },
  }));
  fs.writeFileSync(path.join(dir, 'sw.js'), '');
  const ctx = await pw.chromium.launchPersistentContext('', {
    channel: 'chromium', headless: true, args: [`--disable-extensions-except=${dir}`, `--load-extension=${dir}`],
  });
  try {
    let [sw] = ctx.serviceWorkers();
    if (!sw) sw = await ctx.waitForEvent('serviceworker', { timeout: 30000 });
    const list = Array.from(seen, ([regex, cs]) => [regex, cs]);
    const bad = await sw.evaluate(async (list) => {
      const r = [];
      for (const [regex, isCaseSensitive] of list) {
        const v = await chrome.declarativeNetRequest.isRegexSupported({ regex, isCaseSensitive });
        if (!v.isSupported) r.push([regex, v.reason || 'refusée']);
      }
      return r;
    }, list);
    for (const [re, why] of bad) out.set(re, why === 'memoryLimitExceeded' ? 'mémoire RE2 dépassée' : why === 'syntaxError' ? 'syntaxe RE2' : why);
  } finally {
    await ctx.close();
    fs.rmSync(dir, { recursive: true, force: true });
  }
  return out;
}
