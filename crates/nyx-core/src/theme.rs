//! Palette Nyx canonique pour les pages web internes — **source unique**,
//! injectée dans chaque page via le placeholder `{{TOKENS}}`.
//!
//! C'est le miroir web des `@define-color` de `assets/theme.css` : les deux
//! moteurs CSS (GTK vs WebKit) ne peuvent pas partager un fichier, mais les
//! valeurs vivent ici en un seul endroit côté web. Les pages référencent
//! `var(--nyx-*)` ; leurs réglages bespoke (alphas, nuances locales) restent
//! locaux et assumés. Partagé par le desktop et Android (`nyx-ffi`).
//!
//! « Suivre WuOS » (contrat v1, `docs/wuos-contrat.md`) : [`WuPalette`] +
//! [`render_tokens`] produisent le même bloc `<style>` à partir de la
//! palette du lanceur WuOS (couleurs ARGB), pour que le desktop puisse
//! réutiliser la correspondance telle quelle.

use std::fmt::Write as _;

pub const ROOT: &str = "<style>:root{\
--nyx-void:#06060f;--nyx-deep:#0a0a18;--nyx-surface:#0f0f22;--nyx-raised:#141430;\
--nyx-border:#1e1e40;--nyx-star:#c8d6ff;--nyx-moon:#7b8cde;--nyx-nebula:#9d6ef7;\
--nyx-aurora:#4af2c8;--nyx-twilight:#ff7eb3;--nyx-text:#dde4ff;--nyx-dim:#7078a8;\
--nyx-ghost:#3d4466}</style>";

/// Remplace le placeholder `{{TOKENS}}` d'une page interne par la palette.
pub fn render_page(template: &str) -> String {
    template.replace("{{TOKENS}}", ROOT)
}

/// Nombre de couleurs d'une [`WuPalette`] (ordre de [`WuPalette::from_argb`]).
pub const WU_COLOR_COUNT: usize = 13;

/// Palette WuOS (contrat v1) : couleurs ARGB, comme la ligne du provider
/// `content://app.wuos.look/look`, plus les URL des polices (facultatives)
/// telles que la page doit les charger.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WuPalette {
    pub bg: u32,
    pub elev1: u32,
    pub elev2: u32,
    pub elev3: u32,
    pub surface: u32,
    pub text: u32,
    pub text2: u32,
    pub muted: u32,
    pub accent: u32,
    pub accent2: u32,
    pub on_accent: u32,
    pub danger: u32,
    pub line: u32,
    /// `light = 1` dans le contrat.
    pub light: bool,
    /// Police du texte (URL même origine, ex. `/wuos/font-text`).
    pub font_text: Option<String>,
    /// Police des chiffres (appliquée aux seuls chiffres 0-9).
    pub font_digits: Option<String>,
}

impl WuPalette {
    /// Couleurs dans l'ordre fixe : bg, elev1, elev2, elev3, surface, text,
    /// text2, muted, accent, accent2, onAccent, danger, line (13 valeurs,
    /// même ordre que `WuLook.COLOR_COLUMNS` côté Android). `None` sinon :
    /// une palette incomplète laisse le thème Nyx.
    pub fn from_argb(colors: &[i32], light: bool) -> Option<Self> {
        if colors.len() != WU_COLOR_COUNT {
            return None;
        }
        let c = |i: usize| colors[i] as u32;
        Some(Self {
            bg: c(0),
            elev1: c(1),
            elev2: c(2),
            elev3: c(3),
            surface: c(4),
            text: c(5),
            text2: c(6),
            muted: c(7),
            accent: c(8),
            accent2: c(9),
            on_accent: c(10),
            danger: c(11),
            line: c(12),
            light,
            font_text: None,
            font_digits: None,
        })
    }

    /// Ajoute les polices ; une URL douteuse est ignorée (police système).
    pub fn with_fonts(mut self, text: &str, digits: &str) -> Self {
        self.font_text = safe_font_url(text);
        self.font_digits = safe_font_url(digits);
        self
    }
}

/// URL de police injectable telle quelle dans `url('…')` : chemin absolu
/// même origine, caractères sûrs uniquement (aucune échappatoire CSS).
fn safe_font_url(url: &str) -> Option<String> {
    let ok = url.starts_with('/')
        && !url.starts_with("//")
        && url.len() <= 128
        && url.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.'));
    ok.then(|| url.to_string())
}

fn channels(argb: u32) -> (u8, u8, u8, u8) {
    ((argb >> 24) as u8, (argb >> 16) as u8, (argb >> 8) as u8, argb as u8)
}

/// ARGB → CSS : `#rrggbb` si opaque, sinon `rgba(r,g,b,a)`.
pub fn css_color(argb: u32) -> String {
    let (a, r, g, b) = channels(argb);
    if a == 0xff {
        format!("#{r:02x}{g:02x}{b:02x}")
    } else {
        let alpha = (f32::from(a) / 255.0 * 1000.0).round() / 1000.0;
        format!("rgba({r},{g},{b},{alpha})")
    }
}

/// ARGB → `#rrggbb` en ignorant l'alpha : pour les jetons que le JS des
/// pages relit en hexadécimal (fond et accents des animations).
fn css_opaque(argb: u32) -> String {
    css_color(argb | 0xff00_0000)
}

/// Mélange RVB de `a` vers `b` (`t` ∈ [0, 1]), résultat opaque.
fn mix(a: u32, b: u32, t: f32) -> u32 {
    let (_, ar, ag, ab) = channels(a);
    let (_, br, bg, bb) = channels(b);
    let m = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u32;
    0xff00_0000 | (m(ar, br) << 16) | (m(ag, bg) << 8) | m(ab, bb)
}

/// Bloc `<style>` des jetons `--nyx-*` dérivés de la palette WuOS
/// (remplace [`ROOT`]) :
///
/// | jeton | WuOS |
/// |---|---|
/// | `--nyx-void`, `--nyx-bg` | `bg` |
/// | `--nyx-deep` | `elev1` |
/// | `--nyx-surface` | `surface` |
/// | `--nyx-raised` | `elev2` |
/// | `--nyx-border` | `line` |
/// | `--nyx-text` / `--nyx-dim` / `--nyx-ghost` | `text` / `text2` / `muted` |
/// | `--nyx-aurora` / `--nyx-nebula` | `accent` / `accent2` |
/// | `--nyx-star` | `text` teinté de 25 % d'`accent` |
/// | `--nyx-moon` | mi-chemin `text2` ↔ `accent2` |
/// | `--nyx-twilight` | mi-chemin `accent2` ↔ `danger` |
/// | `--nyx-on-accent`, `--nyx-danger` | `onAccent`, `danger` |
///
/// Plus `color-scheme` selon `light`, le fond de page, et les `@font-face`
/// des polices disponibles (les chiffres seuls pour `font_digits`).
pub fn render_tokens(p: &WuPalette) -> String {
    let scheme = if p.light { "light" } else { "dark" };
    let mut out = String::with_capacity(1024);
    out.push_str("<style>:root{color-scheme:");
    out.push_str(scheme);
    let tokens = [
        ("void", css_opaque(p.bg)),
        ("bg", css_opaque(p.bg)),
        ("deep", css_color(p.elev1)),
        ("surface", css_color(p.surface)),
        ("raised", css_color(p.elev2)),
        ("border", css_color(p.line)),
        ("star", css_opaque(mix(p.text, p.accent, 0.25))),
        ("moon", css_opaque(mix(p.text2, p.accent2, 0.5))),
        ("nebula", css_opaque(p.accent2)),
        ("aurora", css_opaque(p.accent)),
        ("twilight", css_opaque(mix(p.accent2, p.danger, 0.5))),
        ("text", css_color(p.text)),
        ("dim", css_color(p.text2)),
        ("ghost", css_color(p.muted)),
        ("on-accent", css_color(p.on_accent)),
        ("danger", css_color(p.danger)),
    ];
    for (name, value) in tokens {
        let _ = write!(out, ";--nyx-{name}:{value}");
    }
    // `:root body` l'emporte sur le `body {…}` des pages (spécificité).
    out.push_str("}:root,:root body{background:var(--nyx-bg)}");
    if let Some(url) = &p.font_text {
        let _ = write!(out, "@font-face{{font-family:'WuText';src:url('{url}')}}");
    }
    if let Some(url) = &p.font_digits {
        // Déclarée après : prioritaire sur les chiffres seulement.
        let _ = write!(
            out,
            "@font-face{{font-family:'WuText';src:url('{url}');unicode-range:U+0030-0039}}"
        );
    }
    if p.font_text.is_some() || p.font_digits.is_some() {
        out.push_str(":root body{font-family:'WuText',system-ui,sans-serif}");
    }
    out.push_str("</style>");
    out
}

/// [`render_page`] avec la palette WuOS quand elle est fournie.
pub fn render_page_with(template: &str, palette: Option<&WuPalette>) -> String {
    match palette {
        Some(p) => template.replace("{{TOKENS}}", &render_tokens(p)),
        None => render_page(template),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn substitutes_tokens() {
        let out = super::render_page("<head>{{TOKENS}}</head>");
        assert!(out.contains("--nyx-aurora:#4af2c8"));
        assert!(!out.contains("{{TOKENS}}"));
    }

    fn dark() -> WuPalette {
        let colors: Vec<i32> = [
            0xff10_1014u32, // bg
            0xff1a_1a20,    // elev1
            0xff22_2228,    // elev2
            0xff2a_2a30,    // elev3
            0xff18_181c,    // surface
            0xffee_eeee,    // text
            0xffaa_aaaa,    // text2
            0xff66_6666,    // muted
            0xff00_80ff,    // accent
            0xffff_8000,    // accent2
            0xff00_0000,    // onAccent
            0xffff_0000,    // danger
            0x80ff_ffff,    // line (translucide)
        ]
        .iter()
        .map(|&c| c as i32)
        .collect();
        WuPalette::from_argb(&colors, false).expect("13 couleurs")
    }

    #[test]
    fn argb_to_css() {
        assert_eq!(css_color(0xff4a_f2c8), "#4af2c8");
        assert_eq!(css_color(0x0000_0000), "rgba(0,0,0,0)");
        assert_eq!(css_color(0x80ff_ffff), "rgba(255,255,255,0.502)");
        assert_eq!(css_opaque(0x1200_80ff), "#0080ff");
        assert_eq!(mix(0xff00_0000, 0xffff_ffff, 0.5), 0xff80_8080);
    }

    #[test]
    fn palette_needs_every_color() {
        assert!(WuPalette::from_argb(&[0; 12], true).is_none());
        assert!(WuPalette::from_argb(&[0; 14], true).is_none());
        // Négatif côté JVM (ARGB opaque) → u32 intact.
        let p = WuPalette::from_argb(&[-1; 13], true).unwrap();
        assert_eq!(p.bg, 0xffff_ffff);
    }

    #[test]
    fn dark_tokens() {
        let css = render_tokens(&dark());
        assert!(css.starts_with("<style>:root{color-scheme:dark;"));
        assert!(css.contains("--nyx-bg:#101014"));
        assert!(css.contains("--nyx-void:#101014"));
        assert!(css.contains("--nyx-deep:#1a1a20"));
        assert!(css.contains("--nyx-surface:#18181c"));
        assert!(css.contains("--nyx-raised:#222228"));
        assert!(css.contains("--nyx-border:rgba(255,255,255,0.502)"));
        assert!(css.contains("--nyx-text:#eeeeee"));
        assert!(css.contains("--nyx-dim:#aaaaaa"));
        assert!(css.contains("--nyx-ghost:#666666"));
        assert!(css.contains("--nyx-aurora:#0080ff"));
        assert!(css.contains("--nyx-nebula:#ff8000"));
        assert!(css.contains("--nyx-danger:#ff0000"));
        assert!(css.contains("--nyx-on-accent:#000000"));
        // Jetons dérivés : opaques, en hexadécimal (relus par le JS).
        for name in ["star", "moon", "twilight"] {
            let at = css.find(&format!("--nyx-{name}:#")).expect(name);
            assert_eq!(css[at..].split([';', '}']).next().unwrap().len(), "--nyx-:#rrggbb".len() + name.len());
        }
        assert!(css.ends_with("</style>"));
    }

    #[test]
    fn light_tokens() {
        let mut p = dark();
        p.light = true;
        p.bg = 0xffff_ffff;
        let css = render_tokens(&p);
        assert!(css.contains("color-scheme:light"));
        assert!(css.contains("--nyx-bg:#ffffff"));
    }

    #[test]
    fn fonts_only_when_available() {
        let css = render_tokens(&dark());
        assert!(!css.contains("@font-face"));
        assert!(!css.contains("WuText"));

        let css = render_tokens(&dark().with_fonts("/wuos/font-text", ""));
        assert!(css.contains("@font-face{font-family:'WuText';src:url('/wuos/font-text')}"));
        assert!(!css.contains("unicode-range"));
        assert!(css.contains("font-family:'WuText',system-ui"));

        let css = render_tokens(&dark().with_fonts("", "/wuos/font-digits"));
        assert!(css.contains("src:url('/wuos/font-digits');unicode-range:U+0030-0039"));
        assert!(!css.contains("font-text"));
    }

    #[test]
    fn rejects_unsafe_font_urls() {
        for bad in [
            "",
            "https://evil.example/f.ttf",
            "//evil.example/f",
            "/a');}body{x:url('",
            "/a b",
            "/wuos/font\"",
        ] {
            assert_eq!(safe_font_url(bad), None, "{bad}");
        }
        assert_eq!(safe_font_url("/wuos/font-text").as_deref(), Some("/wuos/font-text"));
    }

    #[test]
    fn page_with_palette() {
        let page = render_page_with("<head>{{TOKENS}}</head>", Some(&dark()));
        assert!(page.contains("--nyx-aurora:#0080ff"));
        assert!(!page.contains("{{TOKENS}}"));
        assert_eq!(render_page_with("{{TOKENS}}", None), ROOT);
    }
}
