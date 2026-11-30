//! Applis web (PWA), outils de lecture de page et « Version ordinateur »
//! côté Android : helpers **purs** (testés sur l'hôte), exportés par
//! `jni_exports::webapp` sous `io.nyx.browser.NyxCore`.
//!
//! • applis : `nyx_core::webapp` (manifeste, portée, icône) → JSON plat
//!   pour Kotlin, couleurs CSS converties en ARGB opaque ;
//! • icônes : type réel vérifié par `nyx_core::magic_bytes` (PNG, JPEG,
//!   GIF, WebP seulement — jamais SVG/HTML), taille plafonnée ;
//! • User-Agent ordinateur dérivé de l'UA mobile de la WebView ;
//! • coloration du code source : spans `[début, fin, type]` en unités
//!   UTF-16 (indices directs d'une `String` Kotlin).

use nyx_core::magic_bytes::{self, Detected};
use nyx_core::webapp::{self, WebApp};
use serde_json::json;

/// Taille maximale d'une icône téléchargée (octets).
pub const MAX_ICON_BYTES: usize = 1024 * 1024;
/// Côté visé pour l'icône de raccourci (px) : la plus petite ≥ 192.
pub const ICON_TARGET_PX: u32 = 192;
/// Nombre maximal de spans de coloration (au-delà : texte brut).
pub const MAX_SPANS: usize = 150_000;

/// Types de span de [`highlight_html`].
pub const SPAN_TAG: i32 = 0;
pub const SPAN_ATTR: i32 = 1;
pub const SPAN_VALUE: i32 = 2;
pub const SPAN_COMMENT: i32 = 3;

/// UA de repli si la WebView n'en fournit pas.
const DESKTOP_FALLBACK: &str =
    "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0.0.0 Safari/537.36";

/// Hôte des pages internes Android (`WebViewAssetLoader`, Nouvel onglet).
const APP_ASSETS_HOST: &str = "appassets.androidplatform.net";

/// Installable : règle de `nyx_core::webapp`, jamais une page interne.
pub fn can_install(page_url: &str) -> bool {
    webapp::can_install(page_url)
        && ::url::Url::parse(page_url).is_ok_and(|u| u.host_str() != Some(APP_ASSETS_HOST))
}

/// Appli depuis le manifeste ; manifeste absent/invalide → la page seule.
/// `page_icon` (lien `<link rel=icon>`) sert si le manifeste n'a pas
/// d'icône. `""` si la page n'est pas installable.
pub fn from_manifest_json(manifest: &str, manifest_url: &str, page_url: &str, title: &str, page_icon: &str) -> String {
    if !can_install(page_url) {
        return String::new();
    }
    let app = if manifest.trim().is_empty() {
        None
    } else {
        webapp::from_manifest(manifest, manifest_url, page_url, title)
    };
    match app {
        Some(a) => to_json(&a, page_icon),
        None => from_page_json(page_url, title, page_icon),
    }
}

/// Appli sans manifeste : la page, son titre, son icône éventuelle.
pub fn from_page_json(page_url: &str, title: &str, page_icon: &str) -> String {
    if !can_install(page_url) {
        return String::new();
    }
    let icon = Some(page_icon.trim()).filter(|s| !s.is_empty());
    webapp::from_page(page_url, title, icon).map(|a| to_json(&a, "")).unwrap_or_default()
}

fn to_json(app: &WebApp, page_icon: &str) -> String {
    if !can_install(&app.start_url) {
        return String::new();
    }
    let icon = app.best_icon(ICON_TARGET_PX).map(|i| i.src.clone()).or_else(|| {
        // Icône de la page en secours, mêmes règles (http(s), URL absolue).
        webapp::from_page(&app.start_url, "", Some(page_icon).filter(|s| !s.trim().is_empty()))
            .and_then(|p| p.icons.into_iter().next())
            .map(|i| i.src)
    });
    let origin = ::url::Url::parse(&app.start_url)
        .map(|u| u.origin().ascii_serialization())
        .unwrap_or_default();
    json!({
        "id": app.id,
        "name": app.name,
        "short_name": app.short_name,
        "start_url": app.start_url,
        "scope": app.scope,
        "origin": origin,
        "display": app.display,
        "theme_color": app.theme_color.as_deref().and_then(css_color_argb),
        "background_color": app.background_color.as_deref().and_then(css_color_argb),
        "icon": icon,
    })
    .to_string()
}

/// L'URL reste-t-elle dans la portée `scope` (même origine, préfixe de chemin) ?
pub fn in_scope(scope: &str, url: &str) -> bool {
    let app = WebApp {
        id: String::new(),
        name: String::new(),
        short_name: String::new(),
        start_url: scope.to_string(),
        scope: scope.to_string(),
        display: String::new(),
        theme_color: None,
        background_color: None,
        icons: Vec::new(),
    };
    app.in_scope(url)
}

/// Type d'image d'une icône téléchargée, d'après ses octets : `png`,
/// `jpeg`, `gif`, `webp` ; `""` si vide, trop grosse ou autre chose
/// (SVG, HTML d'erreur, exécutable…).
pub fn icon_kind(bytes: &[u8]) -> &'static str {
    if bytes.is_empty() || bytes.len() > MAX_ICON_BYTES {
        return "";
    }
    match magic_bytes::sniff(bytes) {
        Detected::Png => "png",
        Detected::Jpeg => "jpeg",
        Detected::Gif => "gif",
        Detected::Webp => "webp",
        _ => "",
    }
}

/// UA « ordinateur » : `(Linux; Android …; modèle)` → `(X11; Linux x86_64)`,
/// sans le jeton `Mobile` (ni `; wv`, ni `Version/x`).
pub fn desktop_user_agent(mobile: &str) -> String {
    let ua = mobile.replace("; wv", "");
    let ua = match ua.find("(Linux; Android") {
        Some(start) => match ua[start..].find(')') {
            Some(len) => format!("{}(X11; Linux x86_64){}", &ua[..start], &ua[start + len + 1..]),
            None => return DESKTOP_FALLBACK.to_string(),
        },
        None if ua.contains("(X11; Linux x86_64)") => ua,
        None => return DESKTOP_FALLBACK.to_string(),
    };
    ua.split(' ')
        .filter(|t| !t.is_empty() && *t != "Mobile" && !t.starts_with("Version/"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Couleur CSS du manifeste → ARGB opaque (entier signé, `Int` Kotlin).
/// `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`, `rgb()`/`rgba()`, quelques noms.
/// L'alpha est ignoré (barre et tâche exigent une couleur opaque).
pub fn css_color_argb(css: &str) -> Option<i32> {
    let s = css.trim().to_ascii_lowercase();
    let rgb: (u8, u8, u8) = if let Some(hex) = s.strip_prefix('#') {
        if !hex.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let d = |i: usize, n: usize| u8::from_str_radix(&hex[i..i + n], 16).ok();
        match hex.len() {
            3 | 4 => (d(0, 1)? * 17, d(1, 1)? * 17, d(2, 1)? * 17),
            6 | 8 => (d(0, 2)?, d(2, 2)?, d(4, 2)?),
            _ => return None,
        }
    } else if let Some(body) = s.strip_prefix("rgba(").or_else(|| s.strip_prefix("rgb(")) {
        let parts: Vec<&str> = body.strip_suffix(')')?.split([',', ' ', '/']).filter(|p| !p.is_empty()).collect();
        if parts.len() < 3 {
            return None;
        }
        let c = |p: &str| -> Option<u8> {
            if let Some(pct) = p.strip_suffix('%') {
                let v: f32 = pct.parse().ok()?;
                Some((v.clamp(0.0, 100.0) * 2.55).round() as u8)
            } else {
                let v: f32 = p.parse().ok()?;
                Some(v.clamp(0.0, 255.0).round() as u8)
            }
        };
        (c(parts[0])?, c(parts[1])?, c(parts[2])?)
    } else {
        match s.as_str() {
            "black" => (0, 0, 0),
            "white" => (255, 255, 255),
            "red" => (255, 0, 0),
            "green" => (0, 128, 0),
            "blue" => (0, 0, 255),
            "gray" | "grey" => (128, 128, 128),
            "navy" => (0, 0, 128),
            "purple" => (128, 0, 128),
            "teal" => (0, 128, 128),
            "orange" => (255, 165, 0),
            _ => return None,
        }
    };
    let argb = 0xFF00_0000u32 | (u32::from(rgb.0) << 16) | (u32::from(rgb.1) << 8) | u32::from(rgb.2);
    Some(argb as i32)
}

/// Coloration HTML minimale : balises, attributs, valeurs, commentaires.
/// Renvoie `[début, fin, type, …]` triés, disjoints, en unités UTF-16.
/// Contenu de `<script>`, `<style>`, `<textarea>`, `<title>` laissé brut.
pub fn highlight_html(src: &str) -> Vec<i32> {
    let u: Vec<u16> = src.encode_utf16().collect();
    let n = u.len();
    let mut out: Vec<i32> = Vec::new();
    let push =|out: &mut Vec<i32>, a: usize, b: usize, k: i32| {
        if b > a && out.len() < MAX_SPANS * 3 {
            out.extend_from_slice(&[a as i32, b as i32, k]);
        }
    };
    let at = |i: usize| -> u16 { if i < n { u[i] } else { 0 } };
    let is = |c: u16, ch: char| c == ch as u16;
    let ws = |c: u16| matches!(c, 0x20 | 0x09 | 0x0A | 0x0C | 0x0D);
    let alpha = |c: u16| (c as u8 as u16 == c) && (c as u8).is_ascii_alphabetic();
    let name_ch = |c: u16| (c as u8 as u16 == c) && ((c as u8).is_ascii_alphanumeric() || matches!(c as u8, b'-' | b':' | b'_'));
    let find = |from: usize, pat: &[u16]| -> Option<usize> {
        if pat.is_empty() || from >= n {
            return None;
        }
        (from..=n.saturating_sub(pat.len())).find(|&i| u[i..i + pat.len()] == *pat)
    };
    let find_ci = |from: usize, pat: &[u16]| -> Option<usize> {
        let lower = |c: u16| if (b'A' as u16..=b'Z' as u16).contains(&c) { c + 32 } else { c };
        if from >= n || pat.len() > n {
            return None;
        }
        (from..=n - pat.len()).find(|&i| u[i..i + pat.len()].iter().zip(pat).all(|(a, b)| lower(*a) == *b))
    };
    let comment_end: Vec<u16> = "-->".encode_utf16().collect();

    let mut i = 0;
    while i < n {
        if out.len() >= MAX_SPANS * 3 {
            break;
        }
        if !is(u[i], '<') {
            i += 1;
            continue;
        }
        let next = at(i + 1);
        if is(next, '!') && is(at(i + 2), '-') && is(at(i + 3), '-') {
            let end = find(i + 4, &comment_end).map_or(n, |e| e + 3);
            push(&mut out, i, end, SPAN_COMMENT);
            i = end;
            continue;
        }
        if is(next, '!') || is(next, '?') {
            let end = (i + 2..n).find(|&k| is(u[k], '>')).map_or(n, |e| e + 1);
            push(&mut out, i, end, SPAN_COMMENT);
            i = end;
            continue;
        }
        let closing = is(next, '/');
        let mut j = i + 1 + usize::from(closing);
        if !alpha(at(j)) {
            i += 1;
            continue;
        }
        let name_start = j;
        while j < n && name_ch(u[j]) {
            j += 1;
        }
        let name: String = String::from_utf16_lossy(&u[name_start..j]).to_ascii_lowercase();
        push(&mut out, i, j, SPAN_TAG);
        // Attributs jusqu'au `>`.
        loop {
            while j < n && (ws(u[j]) || is(u[j], '/')) {
                j += 1;
            }
            if j >= n {
                break;
            }
            if is(u[j], '>') {
                push(&mut out, j, j + 1, SPAN_TAG);
                j += 1;
                break;
            }
            if is(u[j], '<') {
                break; // balise mal fermée : on repart de là
            }
            let a = j;
            while j < n && !ws(u[j]) && !is(u[j], '=') && !is(u[j], '>') && !is(u[j], '/') && !is(u[j], '<') {
                j += 1;
            }
            if j == a {
                j += 1; // `=` orphelin
                continue;
            }
            push(&mut out, a, j, SPAN_ATTR);
            let mut k = j;
            while k < n && ws(u[k]) {
                k += 1;
            }
            if k < n && is(u[k], '=') {
                k += 1;
                while k < n && ws(u[k]) {
                    k += 1;
                }
                if k < n && (is(u[k], '"') || is(u[k], '\'')) {
                    let q = u[k];
                    let end = (k + 1..n).find(|&m| u[m] == q).map_or(n, |e| e + 1);
                    push(&mut out, k, end, SPAN_VALUE);
                    k = end;
                } else {
                    let v = k;
                    while k < n && !ws(u[k]) && !is(u[k], '>') {
                        k += 1;
                    }
                    push(&mut out, v, k, SPAN_VALUE);
                }
                j = k;
            }
        }
        i = j;
        if !closing && matches!(name.as_str(), "script" | "style" | "textarea" | "title") {
            let close: Vec<u16> = format!("</{name}").encode_utf16().collect();
            i = find_ci(i, &close).unwrap_or(n);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    const PAGE: &str = "https://app.example.com/todo/index.html";
    const MAN: &str = "https://app.example.com/todo/manifest.json";

    fn parse(s: &str) -> Value {
        serde_json::from_str(s).expect("JSON")
    }

    #[test]
    fn manifest_to_json() {
        let m = r##"{"name":"Mes tâches","short_name":"Tâches","start_url":"./","theme_color":"#0b0e18",
            "background_color":"white","icons":[{"src":"i/192.png","sizes":"192x192","type":"image/png"},
            {"src":"i/512.png","sizes":"512x512","type":"image/png"}]}"##;
        let v = parse(&from_manifest_json(m, MAN, PAGE, "T", ""));
        assert_eq!(v["name"], "Mes tâches");
        assert_eq!(v["short_name"], "Tâches");
        assert_eq!(v["start_url"], "https://app.example.com/todo/");
        assert_eq!(v["scope"], "https://app.example.com/todo/");
        assert_eq!(v["origin"], "https://app.example.com");
        assert_eq!(v["icon"], "https://app.example.com/todo/i/192.png");
        assert_eq!(v["theme_color"].as_i64(), Some(i64::from(0xFF0B_0E18u32 as i32)));
        assert_eq!(v["background_color"].as_i64(), Some(-1));
        assert_eq!(v["id"].as_str().map(str::len), Some(16));
    }

    #[test]
    fn manifest_fallbacks() {
        // Manifeste vide ou invalide → la page ; icône de la page en secours.
        let v = parse(&from_manifest_json("", "", PAGE, "Ma page", "/fav.png"));
        assert_eq!(v["name"], "Ma page");
        assert_eq!(v["icon"], "https://app.example.com/fav.png");
        let v = parse(&from_manifest_json("{oups", MAN, PAGE, "Ma page", ""));
        assert_eq!(v["start_url"], PAGE);
        assert!(v["icon"].is_null());
        assert!(v["theme_color"].is_null());
        // Manifeste sans icône : icône de la page.
        let v = parse(&from_manifest_json(r#"{"name":"X"}"#, MAN, PAGE, "", "https://cdn.example.net/a.png"));
        assert_eq!(v["icon"], "https://cdn.example.net/a.png");
        // Pas d'icône `javascript:` venue de la page.
        let v = parse(&from_page_json(PAGE, "", "javascript:alert(1)"));
        assert!(v["icon"].is_null());
    }

    #[test]
    fn not_installable() {
        assert_eq!(from_manifest_json("{}", "http://example.com/m.json", "http://example.com/", "", ""), "");
        assert_eq!(from_page_json("nyx://newtab", "", ""), "");
        assert_eq!(from_page_json("https://appassets.androidplatform.net/newtab.html", "", ""), "");
        assert!(!can_install("https://APPASSETS.androidplatform.net/"));
        assert!(can_install("http://192.168.1.10/"));
        assert!(!can_install("file:///sdcard/x.html"));
    }

    #[test]
    fn scope() {
        assert!(in_scope("https://a.example/app/", "https://a.example/app/x?y"));
        assert!(!in_scope("https://a.example/app/", "https://a.example/other"));
        assert!(!in_scope("https://a.example/app/", "https://evil.example/app/"));
        assert!(!in_scope("https://a.example/app/", "http://a.example/app/"));
        assert!(!in_scope("pas une url", "https://a.example/"));
    }

    #[test]
    fn icon_magic_bytes() {
        let png = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0];
        assert_eq!(icon_kind(&png), "png");
        assert_eq!(icon_kind(&[0xFF, 0xD8, 0xFF, 0xE0, 0, 0]), "jpeg");
        assert_eq!(icon_kind(b"GIF89a......"), "gif");
        assert_eq!(icon_kind(b"RIFF\0\0\0\0WEBPVP8 "), "webp");
        assert_eq!(icon_kind(b"<svg xmlns='http://www.w3.org/2000/svg'></svg>"), "");
        assert_eq!(icon_kind(b"<!DOCTYPE html><html>404</html>"), "");
        assert_eq!(icon_kind(b"MZ\x90\0"), "");
        assert_eq!(icon_kind(&[]), "");
        let mut big = png.to_vec();
        big.resize(MAX_ICON_BYTES + 1, 0);
        assert_eq!(icon_kind(&big), "");
    }

    #[test]
    fn desktop_ua() {
        let m = "Mozilla/5.0 (Linux; Android 14; Pixel 7 Build/UQ1A; wv) AppleWebKit/537.36 (KHTML, like Gecko) \
                 Version/4.0 Chrome/130.0.6723.58 Mobile Safari/537.36";
        assert_eq!(
            desktop_user_agent(m),
            "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0.6723.58 Safari/537.36"
        );
        // Idempotent ; repli si l'UA est inattendu.
        let d = desktop_user_agent(m);
        assert_eq!(desktop_user_agent(&d), d);
        assert_eq!(desktop_user_agent(""), DESKTOP_FALLBACK);
        assert_eq!(desktop_user_agent("Mozilla/5.0 (Linux; Android 14"), DESKTOP_FALLBACK);
        assert!(!desktop_user_agent(m).contains("Mobile"));
        assert!(!desktop_user_agent(m).contains("Android"));
    }

    #[test]
    fn colors() {
        assert_eq!(css_color_argb("#fff"), Some(-1));
        assert_eq!(css_color_argb("#000000"), Some(0xFF00_0000u32 as i32));
        assert_eq!(css_color_argb("#11223380"), Some(0xFF11_2233u32 as i32));
        assert_eq!(css_color_argb("rgb(1, 2, 3)"), Some(0xFF01_0203u32 as i32));
        assert_eq!(css_color_argb("rgba(255,0,0,0.5)"), Some(0xFFFF_0000u32 as i32));
        assert_eq!(css_color_argb("rgb(100% 0% 0%)"), Some(0xFFFF_0000u32 as i32));
        assert_eq!(css_color_argb(" Navy "), Some(0xFF00_0080u32 as i32));
        assert_eq!(css_color_argb("#ggg"), None);
        assert_eq!(css_color_argb("#12345"), None);
        assert_eq!(css_color_argb("hsl(0, 0%, 0%)"), None);
        assert_eq!(css_color_argb("rgb(1,2)"), None);
        assert_eq!(css_color_argb("#é"), None);
    }

    fn spans(src: &str) -> Vec<(String, i32)> {
        let u: Vec<u16> = src.encode_utf16().collect();
        highlight_html(src)
            .chunks(3)
            .map(|c| (String::from_utf16_lossy(&u[c[0] as usize..c[1] as usize]), c[2]))
            .collect()
    }

    #[test]
    fn highlight_basic() {
        let s = spans(r#"<!DOCTYPE html><a href="/x" data-x=1 hidden>é</a><!-- c --><br/>"#);
        assert_eq!(
            s,
            vec![
                ("<!DOCTYPE html>".into(), SPAN_COMMENT),
                ("<a".into(), SPAN_TAG),
                ("href".into(), SPAN_ATTR),
                ("\"/x\"".into(), SPAN_VALUE),
                ("data-x".into(), SPAN_ATTR),
                ("1".into(), SPAN_VALUE),
                ("hidden".into(), SPAN_ATTR),
                (">".into(), SPAN_TAG),
                ("</a".into(), SPAN_TAG),
                (">".into(), SPAN_TAG),
                ("<!-- c -->".into(), SPAN_COMMENT),
                ("<br".into(), SPAN_TAG),
                (">".into(), SPAN_TAG),
            ]
        );
    }

    #[test]
    fn highlight_offsets_are_utf16_and_raw_text_skipped() {
        // « 😀 » = 2 unités UTF-16 : l'offset de <b> doit en tenir compte.
        let src = "😀<b>";
        assert_eq!(highlight_html(src)[0], 2);
        let s = spans("<script>if (a<b) x='<i>'</script><STYLE>p<q{}</style><p>");
        let tags: Vec<&str> = s.iter().map(|(t, _)| t.as_str()).collect();
        assert_eq!(tags, vec!["<script", ">", "</script", ">", "<STYLE", ">", "</style", ">", "<p", ">"]);
    }

    #[test]
    fn highlight_never_panics_on_garbage() {
        for src in ["<", "<a", "<a b=", "<a b='", "<!--", "<!", "< a>", "a<1", "<a =x>", "<a b=\"c", "</", "<script>"] {
            let v = highlight_html(src);
            let n = src.encode_utf16().count() as i32;
            assert_eq!(v.len() % 3, 0);
            for c in v.chunks(3) {
                assert!(c[0] < c[1] && c[1] <= n, "{src:?} → {c:?}");
            }
            // Disjoints et triés.
            for w in v.chunks(3).collect::<Vec<_>>().windows(2) {
                assert!(w[0][1] <= w[1][0], "{src:?}");
            }
        }
        let big = "<a b=c>".repeat(MAX_SPANS);
        assert_eq!(highlight_html(&big).len(), MAX_SPANS * 3);
    }
}
