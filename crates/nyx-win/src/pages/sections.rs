//! Briques de la page des Paramètres en catégories : cadre d'une
//! catégorie (accordéon), ancres de recherche (`data-s`, identifiants de
//! `nyx_core::reglages`), lignes du formulaire des réglages, sélecteur de
//! l'animation d'ouverture, téléchargements, À propos.
//!
//! Tout texte variable est échappé ; les boutons n'émettent que des
//! actions internes (`data-action`), revalidées par Nyx.

use std::sync::LazyLock;

use base64::Engine as _;
use nyx_core::newtab_assets::SPLASH_THUMBS;
use nyx_core::reglages;
use nyx_core::splash::Choice;
use nyx_core::url::html_escape;

/// Catégorie repliable : en-tête (icône, titre, résumé), puis le contenu.
/// `open` : ouverte au chargement (mise à jour disponible) ; sinon la page
/// rouvre la dernière catégorie ouverte (mémoire locale).
pub fn category(id: &str, summary: &str, open: bool, body: &str) -> String {
    let Some(cat) = reglages::category(id) else { return String::new() };
    let (class, expanded) = if open { (" open", "true") } else { ("", "false") };
    format!(
        "<section class=\"cat{class}\" id=\"cat-{id}\" data-cat=\"{id}\">\
         <h2 class=\"cat-h\"><button type=\"button\" class=\"cat-head\" id=\"cat-{id}-head\" aria-expanded=\"{expanded}\" \
         aria-controls=\"cat-{id}-body\">\
         <span class=\"cat-icon\" aria-hidden=\"true\"><svg viewBox=\"0 0 24 24\"><path d=\"{icon}\"/></svg></span>\
         <span class=\"cat-text\"><span class=\"cat-title\">{title}</span><span class=\"cat-sum\">{summary}</span></span>\
         <span class=\"cat-chev\" aria-hidden=\"true\"></span></button></h2>\
         <div class=\"cat-body\" id=\"cat-{id}-body\" role=\"region\" aria-labelledby=\"cat-{id}-head\">\
         <div class=\"cat-inner\">{body}</div></div></section>",
        icon = cat.icon,
        title = html_escape(cat.title),
        summary = html_escape(summary),
    )
}

/// Bloc relié aux réglages `ids` (séparés par des espaces) : la recherche
/// l'ouvre, le met en évidence et y fait défiler la page.
pub fn anchor(ids: &str, html: &str) -> String {
    format!("<div class=\"anchor\" data-s=\"{ids}\">{html}</div>")
}

fn chk(on: bool) -> &'static str {
    if on {
        " checked"
    } else {
        ""
    }
}

/// Interrupteur du formulaire des réglages (`form="f"` : le formulaire est
/// vide, ses champs sont répartis dans les catégories).
fn form_toggle(name: &str, on: bool) -> String {
    format!(
        "<label class=\"toggle\"><input type=\"checkbox\" form=\"f\" name=\"{name}\" value=\"true\"{}>\
         <span class=\"slider\"></span></label>",
        chk(on)
    )
}

fn row(ids: &str, label: &str, desc: &str, control: &str) -> String {
    anchor(
        ids,
        &format!(
            "<div class=\"row\"><div class=\"row-text\"><div class=\"row-label\">{label}</div>\
             <div class=\"row-desc\">{desc}</div></div>{control}</div>"
        ),
    )
}

// ── Navigation ──────────────────────────────────────────────────────────

/// Moteur de recherche (`engine` : `ddg`, `brave`, `ecosia`).
pub fn engine_row(engine: &str) -> String {
    let chip = |id: &str, label: &str| {
        format!(
            "<label><input type=\"radio\" form=\"f\" name=\"engine\" value=\"{id}\"{}><span class=\"chip\">{label}</span></label>",
            chk(engine == id)
        )
    };
    row(
        "navigation.moteur",
        "Moteur par défaut",
        "Utilisé depuis la barre d'adresse. Aucun Google.",
        &format!("<div class=\"chips\">{}{}{}</div>", chip("ddg", "DuckDuckGo"), chip("brave", "Brave"), chip("ecosia", "Ecosia")),
    )
}

/// Page d'accueil (valeur déjà lue des réglages, échappée ici).
pub fn home_row(home: &str) -> String {
    anchor(
        "navigation.accueil",
        &format!(
            "<div class=\"stack\"><div class=\"row-text\"><div class=\"row-label\">Page d'accueil</div>\
             <div class=\"row-desc\">Chargée par le bouton Accueil et au démarrage.</div></div>\
             <input type=\"text\" form=\"f\" name=\"home\" id=\"home\" class=\"field\" placeholder=\"https://…  ou  nyx://newtab\" value=\"{}\"></div>",
            html_escape(home)
        ),
    )
}

// ── Confidentialité ─────────────────────────────────────────────────────

pub fn adblock_row(on: bool) -> String {
    row(
        "confidentialite.nyxguard",
        "NyxGuard",
        "Bloque pubs, traqueurs, popups et sites dangereux. Niveau, listes et sites autorisés : juste dessous.",
        &form_toggle("adblock", on),
    )
}

pub fn third_party_row(on: bool) -> String {
    row(
        "confidentialite.tiers",
        "Bloquer les connexions tierces",
        "Se connecter avec Google / Meta / Apple et leurs SDK.",
        &form_toggle("blockauth", on),
    )
}

pub fn private_row(on: bool) -> String {
    row(
        "confidentialite.prive",
        "Navigation privée",
        "Aucun historique enregistré, aucun pré-remplissage automatique.",
        &form_toggle("private", on),
    )
}

// ── Coffre ──────────────────────────────────────────────────────────────

/// « Proposer d'enregistrer » : case précédée de sa valeur « false »
/// (case décochée = champ absent du formulaire).
pub fn save_passwords_row(on: bool) -> String {
    row(
        "coffre.capture",
        "Proposer d'enregistrer les mots de passe",
        "Après une connexion, Nyx demande s'il doit enregistrer ou mettre à jour l'identifiant.",
        &format!("<input type=\"hidden\" form=\"f\" name=\"savepw\" value=\"false\">{}", form_toggle("savepw", on)),
    )
}

/// « Mots de passe enregistrés » : nombre d'identifiants, page dédiée.
pub fn passwords_row(count: usize) -> String {
    let desc = match count {
        0 => "Aucun pour l'instant. Nyx les remplit tout seul sur les sites ; jamais affichés ici.".to_owned(),
        1 => "1 identifiant. Nyx le remplit tout seul sur le site ; jamais affiché ici.".to_owned(),
        n => format!("{n} identifiants. Nyx les remplit tout seul sur les sites ; jamais affichés ici."),
    };
    row(
        "coffre.liste",
        "Mots de passe enregistrés",
        &desc,
        "<button type=\"button\" class=\"preset\" data-action=\"nyx://reglages/motsdepasse\">Voir la liste</button>",
    )
}

// ── Téléchargements, À propos ───────────────────────────────────────────

pub fn downloads_body() -> String {
    row(
        "telechargements.liste",
        "Fichiers téléchargés",
        "Liste et dossier des téléchargements de Nyx. Programmes et scripts sont signalés avant d'être \
         enregistrés ; un fichier déguisé (double extension, faux type) est bloqué.",
        "<button type=\"button\" class=\"preset\" data-action=\"nyx://reglages/telechargements\">Ouvrir</button>",
    )
}

/// À propos : version et devise (`version` : « v0.15.4 »).
pub fn about_body(version: &str) -> String {
    row(
        "apropos.version",
        &format!("Nyx {}", html_escape(version)),
        "Une lumière plus douce. Navigateur privé : aucun compte, aucun pistage, coffre chiffré sur vos appareils.",
        "",
    )
}

// ── Apparence : animation d'ouverture ───────────────────────────────────

/// Vignettes en `data:` (la CSP des pages internes n'admet que ces images).
static THUMBS: LazyLock<Vec<(&'static str, String)>> = LazyLock::new(|| {
    SPLASH_THUMBS
        .iter()
        .map(|(id, jpg)| (*id, format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(jpg))))
        .collect()
});

/// Sélecteur : trois vignettes et « Aucune » ; un toucher ouvre l'aperçu
/// en direct (script `splash.js` recopié en ligne), « Valider » émet
/// `nyx://reglages/splash?v=…`, « Annuler » garde le choix actuel.
pub fn splash_picker(current: Choice) -> String {
    let tiles: String = Choice::ALL
        .iter()
        .map(|c| {
            let on = *c == current;
            let visual = match THUMBS.iter().find(|(id, _)| *id == c.id()) {
                Some((_, src)) => format!("<img alt=\"\" src=\"{src}\">"),
                None => "<span class=\"sp-none\" aria-hidden=\"true\">⏵</span>".to_owned(),
            };
            format!(
                "<button type=\"button\" class=\"sp-tile{}\" role=\"radio\" aria-checked=\"{on}\" data-splash=\"{id}\" \
                 data-label=\"{label}\" data-desc=\"{desc}\">{visual}<span class=\"sp-name\">{label}</span></button>",
                if on { " on" } else { "" },
                id = c.id(),
                label = html_escape(c.label()),
                desc = html_escape(c.desc()),
            )
        })
        .collect();
    anchor(
        "apparence.splash",
        &format!(
            "<div class=\"stack\"><div class=\"row-text\"><div class=\"row-label\">Animation d'ouverture</div>\
             <div class=\"row-desc\">Au lancement de Nyx : 1,8 s au plus, plus courte si la page est prête avant. \
             Touchez une vignette pour la voir.</div></div>\
             <div class=\"sp-grid\" role=\"radiogroup\" aria-label=\"Animation d'ouverture\">{tiles}</div>\
             <div class=\"sp-preview\" id=\"sp-preview\" hidden>\
             <div class=\"sp-frame\" id=\"sp-frame\" title=\"Toucher pour rejouer\"></div>\
             <div class=\"sp-side\"><div class=\"row-label\" id=\"sp-title\"></div><div class=\"row-desc\" id=\"sp-desc\"></div>\
             <div class=\"profiles\"><button type=\"button\" class=\"preset\" id=\"sp-cancel\">Annuler</button>\
             <button type=\"button\" class=\"preset accent\" id=\"sp-ok\">Valider</button></div></div></div></div>"
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn category_frame() {
        let html = category("confidentialite", "NyxGuard : Standard · 1\u{202f}234 bloquées", false, "<p>x</p>");
        assert!(html.starts_with("<section class=\"cat\" id=\"cat-confidentialite\" data-cat=\"confidentialite\">"));
        assert!(html.contains("aria-expanded=\"false\"") && html.contains("aria-controls=\"cat-confidentialite-body\""));
        assert!(html.contains("<span class=\"cat-title\">Confidentialité et sécurité</span>"));
        assert!(html.contains("NyxGuard : Standard · 1\u{202f}234 bloquées") && html.contains("<p>x</p>"));
        assert!(html.contains("<path d=\"M12 3l7 3v5"));
        let open = category("maj", "<b>", true, "");
        assert!(open.contains("class=\"cat open\"") && open.contains("aria-expanded=\"true\"") && open.contains("&lt;b&gt;"));
        assert_eq!(category("inconnue", "", false, ""), "");
    }

    #[test]
    fn form_rows_belong_to_the_hidden_form() {
        for html in [engine_row("brave"), home_row("x"), adblock_row(true), third_party_row(false), private_row(false), save_passwords_row(true)] {
            assert!(html.contains("form=\"f\""), "{html}");
        }
        assert!(engine_row("brave").contains("value=\"brave\" checked"));
        assert!(home_row("https://a/?\"><script>").contains("value=\"https://a/?&quot;&gt;&lt;script&gt;\""));
        assert!(save_passwords_row(false).contains("name=\"savepw\" value=\"false\"><label"));
    }

    #[test]
    fn picker_marks_current_choice() {
        let html = splash_picker(Choice::Maree);
        assert_eq!(html.matches("class=\"sp-tile").count(), 4);
        assert!(html.contains("class=\"sp-tile on\" role=\"radio\" aria-checked=\"true\" data-splash=\"maree\""));
        assert_eq!(html.matches("src=\"data:image/jpeg;base64,").count(), 3);
        assert!(html.contains("data-splash=\"aucune\"") && html.contains("id=\"sp-ok\"") && html.contains("id=\"sp-cancel\""));
        assert!(html.contains("data-s=\"apparence.splash\""));
    }

    #[test]
    fn passwords_and_misc_rows() {
        assert!(passwords_row(0).contains("Aucun pour l'instant"));
        assert!(passwords_row(42).contains("42 identifiants") && passwords_row(1).contains("1 identifiant."));
        assert!(downloads_body().contains("nyx://reglages/telechargements"));
        assert!(about_body("<v>").contains("Nyx &lt;v&gt;"));
    }
}
