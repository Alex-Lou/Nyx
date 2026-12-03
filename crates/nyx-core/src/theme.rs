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

pub const ROOT: &str = "<style id=\"nyx-tokens\">:root{\
--nyx-void:#06060f;--nyx-deep:#0a0a18;--nyx-surface:#0f0f22;--nyx-raised:#141430;\
--nyx-border:#1e1e40;--nyx-star:#c8d6ff;--nyx-moon:#7b8cde;--nyx-nebula:#9d6ef7;\
--nyx-aurora:#4af2c8;--nyx-twilight:#ff7eb3;--nyx-text:#dde4ff;--nyx-dim:#7078a8;\
--nyx-ghost:#3d4466;--nyx-themed:0;--nyx-light:0;--nyx-bg2:#05070b;\
--nyx-art-a:#ff4fa3;--nyx-art-b:#ffd6ea;--nyx-art-mid:#ff93c7;--nyx-art-hi:#ff84bf;\
--nyx-art-shadow:#a8366e;--nyx-art-leaf:#38f2c0;--nyx-art-line:#1e1e40;--nyx-art-glow:#ffe9a8}</style>";

/// Remplace le placeholder `{{TOKENS}}` d'une page interne par la palette.
pub fn render_page(template: &str) -> String {
    template.replace("{{TOKENS}}", ROOT)
}

/// Nombre de couleurs obligatoires d'une [`WuPalette`] (ordre de
/// [`WuPalette::from_argb`]) ; une 14ᵉ, facultative, porte `bg2`.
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
    /// Fin du dégradé du fond (colonne facultative ; `bg` si absente).
    pub bg2: u32,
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
    /// même ordre que `WuLook.COLOR_COLUMNS` côté Android), puis `bg2`
    /// facultatif (14ᵉ valeur ; `bg` sinon). `None` pour toute autre
    /// longueur : une palette incomplète laisse le thème Nyx.
    pub fn from_argb(colors: &[i32], light: bool) -> Option<Self> {
        if colors.len() != WU_COLOR_COUNT && colors.len() != WU_COLOR_COUNT + 1 {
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
            bg2: colors.get(WU_COLOR_COUNT).map_or(c(0), |&v| v as u32),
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

const WHITE: u32 = 0xffff_ffff;
const BLACK: u32 = 0xff00_0000;

/// Luminance relative WCAG 2.x (alpha ignoré).
fn luminance(argb: u32) -> f32 {
    let (_, r, g, b) = channels(argb);
    let lin = |c: u8| {
        let c = f32::from(c) / 255.0;
        if c <= 0.039_28 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
}

/// Rapport de contraste WCAG (1 à 21).
pub fn contrast(a: u32, b: u32) -> f32 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// Contraste minimal d'un dessin sur le fond (WCAG, éléments graphiques).
pub const ART_MIN_CONTRAST: f32 = 3.0;
/// Pas et plafond de la correction de contraste.
const GUARD_STEP: f32 = 0.12;
const GUARD_MAX_STEPS: usize = 24;

/// Assombrit (thème clair) ou éclaircit (thème sombre) `c` par pas jusqu'à
/// un contraste ≥ [`ART_MIN_CONTRAST`] avec `bg` (nombre de pas plafonné).
/// En clair, on assombrit vers `text` quand il est franchement plus foncé
/// que le fond (la teinte du thème reste : sable, pas gris), sinon vers le noir.
fn guard(c: u32, bg: u32, light: bool, text: u32) -> u32 {
    let text = text | 0xff00_0000;
    let target = if !light {
        WHITE
    } else if contrast(text, bg) >= 4.5 && luminance(text) < luminance(bg) {
        text
    } else {
        BLACK
    };
    let mut c = c | 0xff00_0000;
    for _ in 0..GUARD_MAX_STEPS {
        if contrast(c, bg) >= ART_MIN_CONTRAST {
            break;
        }
        c = mix(c, target, GUARD_STEP);
    }
    c
}

/// Vert de base des feuilles et tiges, teinté d'`accent2`.
const LEAF_GREEN: u32 = 0xff3d_be7a;

/// Rôles « dessin » (`docs/wuos-dessins.md`) : couleurs opaques des
/// illustrations animées de la page Nouvel onglet (rose, aurore, tissage).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArtRoles {
    /// Partie principale : début du dégradé (`accent`).
    pub a: u32,
    /// Fin du dégradé (`accent2`).
    pub b: u32,
    /// Mélange 50 % de `a` et `b`.
    pub mid: u32,
    /// Reflets : principale mélangée 30 % vers le blanc.
    pub hi: u32,
    /// Ombres et creux : 35 % vers `bg` (sombre) ou 20 % vers `text` (clair).
    pub shadow: u32,
    /// Feuilles et tiges : vert mélangé 40 % avec `accent2`.
    pub leaf: u32,
    /// Contours fins (`line`).
    pub line: u32,
    /// Lumière chaude (lucioles) : 60 % vers le blanc, ou vers `text` en clair.
    pub glow: u32,
    /// Fin du dégradé du fond.
    pub bg2: u32,
    pub light: bool,
}

impl ArtRoles {
    /// Thème propre de Nyx : exactement les couleurs historiques de la rose
    /// néon (pétale #FF4FA3, cœur #FFD6EA, tige #38F2C0, luciole #FFE9A8),
    /// dérivés calculés comme pour WuOS sur le fond Nyx (#05070b).
    pub fn nyx() -> Self {
        let (a, b, bg) = (0xffff_4fa3, 0xffff_d6ea, 0xff05_070b);
        Self {
            a,
            b,
            mid: mix(a, b, 0.5),
            hi: mix(a, WHITE, 0.3),
            shadow: mix(a, bg, 0.35),
            leaf: 0xff38_f2c0,
            line: 0xff1e_1e40,
            glow: 0xffff_e9a8,
            bg2: bg,
            light: false,
        }
    }

    /// Rôles dérivés d'une palette WuOS, avec garde de contraste sur la
    /// partie principale (`a`, `b`, `mid`), les feuilles et la lumière.
    pub fn from_palette(p: &WuPalette) -> Self {
        let (bg, light) = (p.bg | 0xff00_0000, p.light);
        let guard = |c: u32| guard(c, bg, light, p.text);
        let a = guard(p.accent);
        let b = guard(p.accent2);
        let mid = guard(mix(p.accent, p.accent2, 0.5));
        let shadow = if light { mix(a, p.text, 0.2) } else { mix(a, bg, 0.35) };
        let glow = if light { mix(p.accent, p.text, 0.35) } else { mix(p.accent, WHITE, 0.6) };
        Self {
            a,
            b,
            mid,
            hi: mix(a, WHITE, 0.3),
            shadow,
            leaf: guard(mix(LEAF_GREEN, p.accent2, 0.4)),
            line: p.line | 0xff00_0000,
            glow: guard(glow),
            bg2: p.bg2 | 0xff00_0000,
            light,
        }
    }

    /// Jetons `--nyx-art-*`, `--nyx-bg2`, `--nyx-light` (déclarations
    /// séparées par `;`, sans accolades).
    pub fn css(&self) -> String {
        let mut out = String::with_capacity(256);
        let _ = write!(out, "--nyx-light:{};--nyx-bg2:{}", u8::from(self.light), css_opaque(self.bg2));
        for (name, c) in [
            ("a", self.a),
            ("b", self.b),
            ("mid", self.mid),
            ("hi", self.hi),
            ("shadow", self.shadow),
            ("leaf", self.leaf),
            ("line", self.line),
            ("glow", self.glow),
        ] {
            let _ = write!(out, ";--nyx-art-{name}:{}", css_opaque(c));
        }
        out
    }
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
/// Plus `color-scheme` selon `light`, le fond de page, les rôles dessin
/// ([`ArtRoles`], `--nyx-themed:1`), le voile des bords (`--nyx-vignette`,
/// teinte du fond) et les `@font-face` des polices disponibles (les
/// chiffres seuls pour `font_digits`).
pub fn render_tokens(p: &WuPalette) -> String {
    let scheme = if p.light { "light" } else { "dark" };
    let mut out = String::with_capacity(1536);
    out.push_str("<style id=\"nyx-tokens\">:root{color-scheme:");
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
    let (_, r, g, b) = channels(p.bg);
    let veil = if p.light { 0.35 } else { 0.55 };
    let _ = write!(out, ";--nyx-vignette:rgba({r},{g},{b},{veil});--nyx-themed:1;{}", ArtRoles::from_palette(p).css());
    if p.light {
        out.push_str(&glass_tokens(p));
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

/// ARGB opaque + opacité `alpha` (0..1).
fn with_alpha(argb: u32, alpha: f32) -> u32 {
    let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u32;
    (a << 24) | (argb & 0x00ff_ffff)
}

/// Verre clair des pages internes (champ de recherche, barre des
/// ambiances, raccourcis) : la page Nouvel onglet garde son verre sombre
/// historique (`var(--nyx-glass…, valeur d'origine)`) tant que ces jetons
/// sont absents, c.-à-d. thème Nyx et thèmes WuOS sombres, rendu inchangé.
/// En thème clair : verre `surface` adouci vers `bg`, bords et ombres
/// teintés de `text`, focus `accent`, textes secondaires `text2`.
fn glass_tokens(p: &WuPalette) -> String {
    let base = mix(p.bg, p.surface, 0.5) | 0xff00_0000;
    let (ink, accent, dim) = (p.text | 0xff00_0000, p.accent | 0xff00_0000, p.text2 | 0xff00_0000);
    let tokens = [
        ("glass", with_alpha(base, 0.66)),
        ("glass-bar", with_alpha(base, 0.6)),
        ("glass-edge", with_alpha(ink, 0.14)),
        ("glass-sheen", with_alpha(WHITE, 0.55)),
        ("glass-sheen-hi", with_alpha(WHITE, 0.7)),
        ("glass-shade", with_alpha(ink, 0.12)),
        ("glass-shade-hi", with_alpha(ink, 0.18)),
        ("glass-focus", with_alpha(accent, 0.55)),
        ("glass-ring", with_alpha(accent, 0.2)),
        ("glass-glow", with_alpha(accent, 0.12)),
        ("placeholder", with_alpha(dim, 0.8)),
        ("hint", with_alpha(dim, 0.85)),
        ("kbd-bg", with_alpha(ink, 0.05)),
        ("kbd-edge", with_alpha(ink, 0.18)),
        ("kbd-text", dim),
        ("wordmark-hi", mix(p.text, p.accent2, 0.15) | 0xff00_0000),
    ];
    let mut out = String::with_capacity(512);
    for (name, value) in tokens {
        let _ = write!(out, ";--nyx-{name}:{}", css_color(value));
    }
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
        assert!(WuPalette::from_argb(&[0; 15], true).is_none());
        // Négatif côté JVM (ARGB opaque) → u32 intact.
        let p = WuPalette::from_argb(&[-1; 13], true).unwrap();
        assert_eq!(p.bg, 0xffff_ffff);
        // bg2 facultatif : absent → bg ; présent → 14ᵉ valeur.
        assert_eq!(p.bg2, p.bg);
        let mut cols = [-1; 14];
        cols[13] = 0xff12_3456_u32 as i32;
        assert_eq!(WuPalette::from_argb(&cols, true).unwrap().bg2, 0xff12_3456);
    }

    /// Palette de test : fond, texte, accents, trait ; le reste dérivé.
    fn theme(bg: u32, text: u32, accent: u32, accent2: u32, line: u32, light: bool) -> WuPalette {
        let cols: Vec<i32> = [bg, bg, bg, bg, bg, text, text, text, accent, accent2, bg, 0xffff_0000, line]
            .iter()
            .map(|&c| c as i32)
            .collect();
        WuPalette::from_argb(&cols, light).expect("13 couleurs")
    }

    fn token<'a>(css: &'a str, name: &str) -> &'a str {
        let key = format!("--nyx-{name}:");
        let at = css.find(&key).unwrap_or_else(|| panic!("{name} absent")) + key.len();
        css[at..].split([';', '}']).next().unwrap()
    }

    #[test]
    fn art_default_is_historic_rose() {
        let n = ArtRoles::nyx();
        assert_eq!((n.a, n.b, n.leaf, n.glow), (0xffff_4fa3, 0xffff_d6ea, 0xff38_f2c0, 0xffff_e9a8));
        assert!(!n.light);
        // ROOT porte exactement ces jetons (aucun changement hors WuOS),
        // et `--nyx-themed:0` : l'aurore et le tissage gardent leurs couleurs.
        assert!(ROOT.contains(&n.css()), "{}", n.css());
        assert_eq!(token(ROOT, "art-a"), "#ff4fa3");
        assert_eq!(token(ROOT, "art-b"), "#ffd6ea");
        assert_eq!(token(ROOT, "art-leaf"), "#38f2c0");
        assert_eq!(token(ROOT, "art-glow"), "#ffe9a8");
        assert_eq!(token(ROOT, "themed"), "0");
        assert!(ROOT.starts_with("<style id=\"nyx-tokens\">"));
    }

    #[test]
    fn art_mixes() {
        // Volcan : rôles calculés à la main.
        let p = theme(0xff12_0806, 0xffff_eede, 0xffff_6a1f, 0xffff_c83d, 0xff3a_2018, false);
        let r = ArtRoles::from_palette(&p);
        assert_eq!(r.a, 0xffff_6a1f);
        assert_eq!(r.b, 0xffff_c83d);
        assert_eq!(r.mid, mix(0xffff_6a1f, 0xffff_c83d, 0.5));
        assert_eq!(r.mid, 0xffff_992e);
        // Reflet : 30 % vers le blanc.
        assert_eq!(r.hi, 0xffff_9762);
        // Ombre (sombre) : 35 % vers le fond.
        assert_eq!(r.shadow, mix(0xffff_6a1f, 0xff12_0806, 0.35));
        // Feuille : vert 40 % vers accent2 ; lumière : 60 % vers le blanc.
        assert_eq!(r.leaf, mix(LEAF_GREEN, 0xffff_c83d, 0.4));
        assert_eq!(r.glow, mix(0xffff_6a1f, WHITE, 0.6));
        assert_eq!(r.line, 0xff3a_2018);
        assert_eq!(r.bg2, 0xff12_0806);
        let css = render_tokens(&p);
        assert_eq!(token(&css, "art-a"), "#ff6a1f");
        assert_eq!(token(&css, "art-mid"), "#ff992e");
        assert_eq!(token(&css, "light"), "0");
        assert_eq!(token(&css, "themed"), "1");
        assert_eq!(token(&css, "bg2"), "#120806");
        assert_eq!(token(&css, "vignette"), "rgba(18,8,6,0.55)");
    }

    #[test]
    fn art_shadows_light_vs_dark() {
        let dark = theme(0xff10_1014, 0xffee_eeee, 0xff00_80ff, 0xffff_8000, 0xff33_3333, false);
        let r = ArtRoles::from_palette(&dark);
        assert_eq!(r.shadow, mix(r.a, 0xff10_1014, 0.35));
        assert!(luminance(r.shadow) < luminance(r.a));

        let mut light = theme(0xffff_ffff, 0xff20_1a10, 0xff00_60c0, 0xffc0_4000, 0xffdd_dddd, true);
        light.bg2 = 0xfff0_f0f0;
        let r = ArtRoles::from_palette(&light);
        assert!(r.light);
        assert_eq!(r.shadow, mix(r.a, 0xff20_1a10, 0.2));
        // Lumière : vers le texte (pas vers le blanc, invisible sur fond clair).
        assert!(contrast(r.glow, 0xffff_ffff) >= ART_MIN_CONTRAST);
        assert_eq!(r.bg2, 0xfff0_f0f0);
        assert_eq!(token(&render_tokens(&light), "light"), "1");
    }

    #[test]
    fn art_contrast_guard() {
        // Vanille : sable presque sur le fond → assombri jusqu'à 3:1.
        let vanille = theme(0xfffb_f6ec, 0xff3b_3226, 0xffc9_a66b, 0xffe8_d5b0, 0xffe2_d6c2, true);
        assert!(contrast(0xffc9_a66b, 0xfffb_f6ec) < ART_MIN_CONTRAST);
        let r = ArtRoles::from_palette(&vanille);
        for c in [r.a, r.b, r.mid, r.leaf, r.glow] {
            assert!(contrast(c, 0xfffb_f6ec) >= ART_MIN_CONTRAST, "{c:08x}");
        }
        assert!(luminance(r.a) < luminance(0xffc9_a66b), "assombri");

        // Sombre : accent quasi égal au fond → éclairci.
        let near = theme(0xff10_1010, 0xffee_eeee, 0xff18_1820, 0xff14_1414, 0xff22_2222, false);
        let r = ArtRoles::from_palette(&near);
        for c in [r.a, r.b, r.mid] {
            assert!(contrast(c, 0xff10_1010) >= ART_MIN_CONTRAST, "{c:08x}");
            assert!(luminance(c) > luminance(0xff18_1820));
        }

        // Déjà lisible : intact.
        let ok = theme(0xff05_040b, 0xffee_eeff, 0xff6c_5ce7, 0xffa2_9bfe, 0xff22_2040, false);
        let r = ArtRoles::from_palette(&ok);
        assert_eq!((r.a, r.b), (0xff6c_5ce7, 0xffa2_9bfe));

        // Cas impossible (thème « sombre » sur fond blanc) : borné, sans boucle infinie.
        assert!(contrast(guard(WHITE, WHITE, false, WHITE), WHITE) < ART_MIN_CONTRAST);
        // Clair, texte pâle (contraste insuffisant) : on assombrit vers le noir.
        assert!(contrast(guard(0xffee_eeee, WHITE, true, 0xffdd_dddd), WHITE) >= ART_MIN_CONTRAST);
        assert!((contrast(BLACK, WHITE) - 21.0).abs() < 0.01);
    }

    /// Jetons des thèmes de la vérification visuelle (`docs/img/theme-art/`) :
    /// `cargo test -p nyx-core print_art_tokens -- --ignored --nocapture`.
    #[test]
    #[ignore = "outil : imprime les jetons pour la vérification visuelle"]
    fn print_art_tokens() {
        let themes = [
            ("rose", theme(0xff1a_0b14, 0xffff_e6f1, 0xffff_4fa3, 0xffff_9ecb, 0xff4a_2238, false)),
            ("volcan", theme(0xff12_0806, 0xffff_eede, 0xffff_6a1f, 0xffff_c83d, 0xff3a_2018, false)),
            ("vanille", theme(0xfffb_f6ec, 0xff3b_3226, 0xffc9_a66b, 0xffe8_d5b0, 0xffe2_d6c2, true)),
            ("aurore", theme(0xff06_1118, 0xffe0_fff6, 0xff3d_dbb0, 0xffb7_9cff, 0xff16_3440, false)),
            ("galaxie", theme(0xff05_040b, 0xffee_eeff, 0xff6c_5ce7, 0xffa2_9bfe, 0xff22_2040, false)),
        ];
        println!("TOKENS\tdefault\t{ROOT}");
        for (name, mut p) in themes {
            if name == "aurore" {
                p.bg2 = 0xff0b_2230;
            }
            if name == "vanille" {
                p.bg2 = 0xfff3_e9d6;
            }
            println!("TOKENS\t{name}\t{}", render_tokens(&p));
        }
    }

    #[test]
    fn dark_tokens() {
        let css = render_tokens(&dark());
        assert!(css.starts_with("<style id=\"nyx-tokens\">:root{color-scheme:dark;"));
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
    fn glass_tokens_light_only() {
        // Sombre (et thème Nyx) : aucun jeton de verre → verre sombre d'origine.
        assert!(!render_tokens(&dark()).contains("--nyx-glass"));
        assert!(!ROOT.contains("--nyx-glass"));

        let vanille = theme(0xfffb_f6ec, 0xff3b_3226, 0xffc9_a66b, 0xffe8_d5b0, 0xffe2_d6c2, true);
        let css = render_tokens(&vanille);
        assert_eq!(token(&css, "glass"), "rgba(251,246,236,0.659)");
        assert_eq!(token(&css, "glass-edge"), "rgba(59,50,38,0.141)");
        assert_eq!(token(&css, "glass-focus"), "rgba(201,166,107,0.549)");
        assert_eq!(token(&css, "kbd-text"), "#3b3226");
        for name in ["glass-bar", "glass-sheen", "glass-shade", "glass-ring", "placeholder", "hint", "wordmark-hi"] {
            assert!(!token(&css, name).is_empty(), "{name}");
        }
        assert!(css.ends_with("</style>"));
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
