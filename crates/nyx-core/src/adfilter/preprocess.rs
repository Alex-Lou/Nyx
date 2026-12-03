//! Pré-traitement des listes avant `adblock` (qui ne connaît ni les
//! directives `!#if` de uBlock Origin, ni l'option `$popup`).
//!
//! • [`preprocess`] évalue `!#if … / !#else / !#endif` pour l'environnement
//!   de Nyx (Chromium mobile, sans filtrage HTML) : sans cela, les blocs
//!   « Firefox seulement » ou « filtrage HTML » seraient chargés tels quels
//!   et casseraient des sites.
//! • [`split_popup`] sépare les règles `$popup` / `$popunder` : `adblock`
//!   rejette l'option (règle ignorée entière). On les réécrit en `$document`
//!   dans un moteur dédié, interrogé seulement pour les nouvelles fenêtres.

/// Jetons d'environnement vrais pour Nyx (Android WebView / WebView2, tous
/// deux Chromium). Tout jeton inconnu vaut faux.
const ENV_TRUE: &[&str] = &["env_chromium", "env_mobile", "ext_ublock", "cap_user_stylesheet"];

/// Évalue une condition `!#if` : `a`, `!a`, `a && b`, `a || !b`
/// (`&&` prioritaire sur `||`, comme uBO ; pas de parenthèses).
fn eval_condition(expr: &str, mobile: bool) -> bool {
    expr.split("||").any(|conj| {
        conj.split("&&").all(|atom| {
            let atom = atom.trim();
            let (neg, name) = match atom.strip_prefix('!') {
                Some(rest) => (true, rest.trim()),
                None => (false, atom),
            };
            let truth = match name {
                "env_mobile" => mobile,
                n => ENV_TRUE.contains(&n),
            };
            truth != neg
        })
    })
}

/// Retire les blocs `!#if` non applicables (imbrication gérée). Les lignes
/// `!#include` restantes sont de simples commentaires pour `adblock` : les
/// inclusions sont résolues au téléchargement (côté app).
pub fn preprocess(text: &str, mobile: bool) -> String {
    if !text.contains("!#if") {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    // Pile de (bloc actif ?, parent actif ?).
    let mut stack: Vec<(bool, bool)> = Vec::new();
    let active = |stack: &[(bool, bool)]| stack.last().is_none_or(|(a, _)| *a);
    for line in text.lines() {
        let t = line.trim_start();
        if let Some(expr) = t.strip_prefix("!#if ") {
            let parent = active(&stack);
            stack.push((parent && eval_condition(expr, mobile), parent));
            continue;
        }
        if t.starts_with("!#else") {
            if let Some((a, parent)) = stack.last_mut() {
                *a = *parent && !*a;
            }
            continue;
        }
        if t.starts_with("!#endif") {
            stack.pop();
            continue;
        }
        if active(&stack) {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

/// Options de type de requête (y compris négations) : une règle `$popup`
/// qui en porte aussi s'applique en plus aux sous-ressources.
const TYPE_OPTIONS: &[&str] = &[
    "script", "image", "stylesheet", "css", "object", "object-subrequest", "xmlhttprequest", "xhr",
    "subdocument", "frame", "ping", "beacon", "websocket", "font", "media", "other", "document",
    "doc", "all",
];

fn is_type_option(opt: &str) -> bool {
    TYPE_OPTIONS.contains(&opt.trim_start_matches('~'))
}

/// Position du `$` des options d'une règle réseau (`None` = sans option).
/// Une regex `/…/` peut contenir des `$` : on cherche après sa fin.
fn options_start(rule: &str) -> Option<usize> {
    let body = rule.strip_prefix("@@").unwrap_or(rule);
    let offset = rule.len() - body.len();
    let search_from = body.strip_prefix('/').and_then(|re| re.rfind('/')).map_or(0, |i| i + 2);
    body[search_from..].rfind('$').map(|i| offset + search_from + i)
}

fn is_cosmetic(rule: &str) -> bool {
    ["##", "#@#", "#?#", "#$#", "#%#", "#@?#", "#@$#"].iter().any(|m| rule.contains(m))
}

/// Sépare `text` en (règles pour le moteur principal, règles « popup »
/// réécrites en `$document`). Les règles sans `$popup` vont telles quelles
/// au moteur principal ; `$all` vaut aussi pour les popups.
pub fn split_popup(text: &str) -> (String, String) {
    let mut main = String::with_capacity(text.len());
    let mut popup = String::new();
    for line in text.lines() {
        let rule = line.trim();
        let start = if rule.is_empty() || rule.starts_with('!') || rule.starts_with('[') || is_cosmetic(rule) {
            None
        } else {
            options_start(rule)
        };
        let Some(dollar) = start else {
            main.push_str(line);
            main.push('\n');
            continue;
        };
        let (pattern, opts) = (&rule[..dollar], &rule[dollar + 1..]);
        let opts: Vec<&str> = opts.split(',').map(str::trim).filter(|o| !o.is_empty()).collect();
        let is_popup = |o: &&str| matches!(*o, "popup" | "popunder");
        let has_popup = opts.iter().any(is_popup);
        // `$all` et `$document` explicites valent aussi pour les popups (et
        // servent aux navigations décidées par un geste de l'utilisateur).
        let has_all = opts.iter().any(|o| matches!(*o, "all" | "document" | "doc"));
        if !has_popup {
            main.push_str(line);
            main.push('\n');
            if has_all {
                push_popup_rule(&mut popup, pattern, &opts);
            }
            continue;
        }
        let rest: Vec<&str> = opts.iter().copied().filter(|o| !is_popup(o)).collect();
        if rest.iter().any(|o| is_type_option(o) && !o.starts_with('~')) {
            main.push_str(pattern);
            main.push('$');
            main.push_str(&rest.join(","));
            main.push('\n');
        }
        push_popup_rule(&mut popup, pattern, &rest);
    }
    (main, popup)
}

fn push_popup_rule(out: &mut String, pattern: &str, opts: &[&str]) {
    let mut kept: Vec<&str> = opts.iter().copied().filter(|o| !is_type_option(o)).collect();
    kept.push("document");
    out.push_str(pattern);
    out.push('$');
    out.push_str(&kept.join(","));
    out.push('\n');
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conditions() {
        assert!(eval_condition("env_chromium", true));
        assert!(!eval_condition("env_firefox", true));
        assert!(eval_condition("!env_firefox", true));
        assert!(eval_condition("env_firefox || env_mobile", true));
        assert!(!eval_condition("env_firefox || env_mobile", false));
        assert!(!eval_condition("env_chromium && cap_html_filtering", true));
        assert!(!eval_condition("false", true));
        assert!(!eval_condition("ext_ubol", true));
    }

    #[test]
    fn if_blocks() {
        let text = "a\n!#if env_firefox\nff\n!#if env_mobile\nffm\n!#endif\n!#else\nnotff\n!#endif\n!#if !cap_html_filtering\nnohtml\n!#endif\nz\n";
        assert_eq!(preprocess(text, true), "a\nnotff\nnohtml\nz\n");
        // `!#endif` orphelin : ignoré, pas de panique.
        assert_eq!(preprocess("!#endif\n!#if x\n", true), "");
    }

    #[test]
    fn popup_split() {
        let (main, popup) = split_popup(
            "||pop.example^$popup\n||both.example^$script,popup,third-party\n@@||ok.example^$popup\n||plain.example^\n||everything.example^$all\nsite.com##.ad\n/ads\\$/$popup\n||doc.example^$doc,important\n",
        );
        assert_eq!(main, "||both.example^$script,third-party\n||plain.example^\n||everything.example^$all\nsite.com##.ad\n||doc.example^$doc,important\n");
        assert_eq!(
            popup,
            "||pop.example^$document\n||both.example^$third-party,document\n@@||ok.example^$document\n||everything.example^$document\n/ads\\$/$document\n||doc.example^$important,document\n"
        );
    }
}
