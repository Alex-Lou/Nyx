// Sources réutilisées depuis le moteur de Nyx (lecture seule, à la
// construction) : règles maison NYX_RULES, ressources de substitution
// `$redirect=` et scriptlets. Une seule source de vérité : le dépôt Nyx.
import fs from 'node:fs';
import path from 'node:path';

/** Corps d'une chaîne Rust `"…"` (continuations `\` + saut de ligne). */
export function unescapeRust(s) {
  return s
    .replace(/\\\r?\n\s*/g, '')
    .replace(/\\(["'\\nrt0])/g, (_, c) => ({ n: '\n', r: '\r', t: '\t', 0: '\0' }[c] ?? c));
}

/** `pub const NYX_RULES: &str = "…";` de crates/nyx-core/src/adfilter.rs. */
export function nyxRules(rustFile) {
  const src = fs.readFileSync(rustFile, 'utf8');
  const m = /pub const NYX_RULES: &str = "((?:[^"\\]|\\[\s\S])*)";/.exec(src);
  if (!m) throw new Error('NYX_RULES introuvable dans ' + rustFile);
  return unescapeRust(m[1]);
}

/**
 * Ressources `$redirect=` de crates/nyx-core/src/adfilter/resources.rs.
 * → { files: { nom: Buffer }, aliases: { nom|alias: '/redirects/nom' } }
 */
export function redirectResources(rustFile) {
  const dir = path.dirname(rustFile);
  const src = fs.readFileSync(rustFile, 'utf8');
  const consts = {};
  for (const m of src.matchAll(/const ([A-Z0-9_]+): &str = "((?:[^"\\]|\\[\s\S])*)";/g)) consts[m[1]] = Buffer.from(unescapeRust(m[2]));
  for (const m of src.matchAll(/const ([A-Z0-9_]+): &str = r#"([\s\S]*?)"#;/g)) consts[m[1]] = Buffer.from(m[2]);
  for (const m of src.matchAll(/const ([A-Z0-9_]+): &str = include_str!\("([^"]+)"\);/g)) consts[m[1]] = fs.readFileSync(path.join(dir, m[2]));
  for (const m of src.matchAll(/const ([A-Z0-9_]+): &\[u8\] = &\[([^\]]*)\];/g)) {
    consts[m[1]] = Buffer.from(m[2].split(',').map((x) => x.trim()).filter(Boolean).map((x) => parseInt(x, 16)));
  }
  const files = {};
  const aliases = {};
  const re = /r\("([^"]+)",\s*&\[([^\]]*)\],\s*"([^"]+)",\s*(b"((?:[^"\\]|\\.)*)"|([A-Z0-9_]+)(?:\.as_bytes\(\))?|include_bytes!\("([^"]+)"\))\)/g;
  for (const m of src.matchAll(re)) {
    const [, name, al] = m;
    let data;
    if (m[5] !== undefined) data = Buffer.from(unescapeRust(m[5]));
    else if (m[6]) data = consts[m[6]];
    else data = fs.readFileSync(path.join(dir, m[7]));
    if (!data) throw new Error('ressource sans contenu : ' + name);
    files[name] = data;
    const target = '/redirects/' + name;
    aliases[name] = target;
    for (const a of al.split(',').map((x) => x.trim().replace(/^"|"$/g, '')).filter(Boolean)) aliases[a] = target;
  }
  if (Object.keys(files).length < 20) throw new Error('ressources de substitution incomplètes (' + Object.keys(files).length + ')');
  return { files, aliases };
}

/**
 * Bibliothèque de scriptlets de Nyx (crates/nyx-core/src/adfilter/scriptlets.js).
 * → { code, names: Map(nom|alias → nom canonique), fns: Map(canonique → fonction JS) }
 */
export function scriptletLibrary(jsFile) {
  const src = fs.readFileSync(jsFile, 'utf8');
  const blocks = src.split('\n/// ');
  blocks.shift();
  const names = new Map();
  const fns = new Map();
  for (const b of blocks) {
    const nl = b.indexOf('\n');
    const head = b.slice(0, nl).trim().split(/\s+/);
    const body = b.slice(nl + 1);
    const fm = /function\s+([A-Za-z_$][\w$]*)\s*\(/.exec(body);
    if (!fm) continue;
    const canonical = head[0].replace(/\.js$/, '');
    if (canonical.endsWith('.fn')) continue;
    fns.set(canonical, fm[1]);
    names.set(canonical, canonical);
    for (const w of head.slice(1)) if (!w.startsWith('deps=')) names.set(w.replace(/\.js$/, ''), canonical);
  }
  // Le code : toutes les déclarations (aucune n'a d'effet à elle seule).
  const code = src.replace(/^\/\/.*$/gm, '').trim();
  return { code, names, fns };
}
