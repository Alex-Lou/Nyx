//! « Adresses », « Sauvegarde du coffre » et « Envoyer à un appareil » côté
//! Windows — pur, testé sur l'hôte : actions internes `nyx://coffre/…`
//! émises par la page Réglages, rendu des sections HTML, textes des
//! questions affichées sous la barre. Les décisions viennent de
//! `nyx_core::address_autofill`, `vault::backup` et `nyx-sync` ; la partie
//! fenêtre (dialogues, threads) vit dans `app::coffre`.

use nyx_core::url::{form_decode, html_escape};
use vault::Address;

/// Préfixe des actions internes de ce module (après `nyx://`).
pub const PREFIX: &str = "coffre/";

/// Action demandée par la page Réglages (émetteur interne vérifié par
/// `nav::local_decide`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoffreOp {
    /// Ajout (`uuid` vide) ou modification d'une adresse.
    SaveAddress(Box<Address>),
    DeleteAddress(String),
    /// « Proposer d'enregistrer les adresses saisies ».
    OfferSave(bool),
    /// Ouvre la saisie de la phrase de passe d'export (chrome).
    Export { history: bool },
    /// Choisit un fichier puis ouvre la saisie de sa phrase de passe.
    Restore,
}

fn param(query: &str, key: &str) -> String {
    query
        .split('&')
        .find_map(|pair| {
            let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
            (k == key).then(|| form_decode(v))
        })
        .unwrap_or_default()
}

fn valid_uuid(s: &str) -> bool {
    s.len() <= 64 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

impl CoffreOp {
    /// `coffre/<op>` + requête → action. `None` si inconnue ou invalide.
    pub fn parse(path: &str, query: &str) -> Option<Self> {
        let op = path.strip_prefix(PREFIX)?.trim_end_matches('/');
        match op {
            "address/save" => {
                let uuid = param(query, "uuid");
                if !valid_uuid(&uuid) {
                    return None;
                }
                Some(Self::SaveAddress(Box::new(Address {
                    uuid,
                    label: param(query, "label"),
                    name: param(query, "name"),
                    street: param(query, "street"),
                    postal_code: param(query, "postal"),
                    city: param(query, "city"),
                    country: param(query, "country"),
                    phone: param(query, "phone"),
                    email: param(query, "email"),
                    created_at: String::new(),
                })))
            }
            "address/delete" => {
                let uuid = param(query, "uuid");
                (!uuid.is_empty() && valid_uuid(&uuid)).then_some(Self::DeleteAddress(uuid))
            }
            "address/offer" => Some(Self::OfferSave(param(query, "on") == "1")),
            "backup/export" => Some(Self::Export { history: param(query, "history") == "1" }),
            "backup/restore" => Some(Self::Restore),
            _ => None,
        }
    }
}

/// Sous-titre d'une adresse dans la liste.
fn summary(a: &Address) -> String {
    let first = a.street.lines().next().unwrap_or("").trim();
    let place = [a.postal_code.trim(), a.city.trim()].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(" ");
    [first, place.as_str(), a.country.trim()].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(", ")
}

fn title(a: &Address) -> &str {
    [a.label.trim(), a.city.trim(), a.street.lines().next().unwrap_or("").trim()]
        .into_iter()
        .find(|s| !s.is_empty())
        .unwrap_or("Adresse")
}

/// Sections « Adresses » et « Sauvegarde du coffre » de la page Réglages.
/// Les valeurs des adresses sont échappées (`html_escape`) ; les boutons
/// n'émettent que des actions `nyx://coffre/…`, revalidées par Nyx.
pub fn section_html(addresses: &[Address], offer_on: bool) -> String {
    let mut rows = String::new();
    for a in addresses {
        let e = |s: &str| html_escape(s);
        rows.push_str(&format!(
            "<div class=\"row addr\" data-uuid=\"{uuid}\" data-label=\"{label}\" data-name=\"{name}\" \
             data-street=\"{street}\" data-postal=\"{postal}\" data-city=\"{city}\" data-country=\"{country}\" \
             data-phone=\"{phone}\" data-email=\"{email}\">\
             <div class=\"row-text\"><div class=\"row-label\">{title}</div><div class=\"row-desc\">{summary}</div></div>\
             <button type=\"button\" class=\"preset addr-edit\">Modifier</button>\
             <button type=\"button\" class=\"preset\" data-action=\"nyx://coffre/address/delete?uuid={uuid}\">Supprimer</button></div>",
            uuid = e(&a.uuid),
            label = e(&a.label),
            name = e(&a.name),
            street = e(&a.street),
            postal = e(&a.postal_code),
            city = e(&a.city),
            country = e(&a.country),
            phone = e(&a.phone),
            email = e(&a.email),
            title = e(title(a)),
            summary = e(&summary(a)),
        ));
    }
    if addresses.is_empty() {
        rows.push_str(
            "<div class=\"row\"><span class=\"none\">Aucune adresse enregistrée. Ajoutez-en une, ou laissez Nyx \
             proposer d'enregistrer celle que vous saisissez sur un site.</span></div>",
        );
    }
    let checked = if offer_on { " checked" } else { "" };
    format!(
        r#"<section class="section" id="adresses">
        <div class="section-head">Adresses</div>
        <div class="divider"></div>
        <div class="row">
            <div class="row-text"><div class="row-label">Proposer d'enregistrer les adresses saisies</div>
                <div class="row-desc">Après l'envoi d'un formulaire d'adresse, Nyx demande avant d'enregistrer. Le remplissage se fait seulement quand vous choisissez « Remplir ». Jamais en navigation privée.</div></div>
            <label class="toggle"><input type="checkbox" data-toggle="nyx://coffre/address/offer?on="{checked}><span class="slider"></span></label>
        </div>
        {rows}
        <div class="row addr-form" id="addr-form">
            <div class="row-text">
                <input type="hidden" id="addr-uuid">
                <div class="inline"><input type="text" class="field" id="addr-label" maxlength="64" placeholder="Étiquette (Maison, Travail…)">
                    <input type="text" class="field" id="addr-name" maxlength="256" placeholder="Nom complet"></div>
                <div class="inline"><textarea class="field" id="addr-street" rows="2" maxlength="1024" placeholder="Rue (une ligne par ligne d'adresse)"></textarea></div>
                <div class="inline"><input type="text" class="field" id="addr-postal" maxlength="32" placeholder="Code postal">
                    <input type="text" class="field" id="addr-city" maxlength="256" placeholder="Ville">
                    <input type="text" class="field" id="addr-country" maxlength="64" placeholder="Pays"></div>
                <div class="inline"><input type="tel" class="field" id="addr-phone" maxlength="64" placeholder="Téléphone">
                    <input type="email" class="field" id="addr-email" maxlength="256" placeholder="E-mail"></div>
            </div>
            <button type="button" class="preset" id="addr-save">Enregistrer l'adresse</button>
        </div>
    </section>

    <section class="section" id="sauvegarde">
        <div class="section-head">Sauvegarde du coffre</div>
        <div class="divider"></div>
        <div class="row-text"><div class="row-desc">Un seul fichier chiffré (Argon2id + XChaCha20-Poly1305) : mots de passe, favoris, adresses, réglages, et l'historique si vous le cochez. La restauration fusionne : ce qui est plus récent ici est conservé.</div>
            <div class="row-desc warn">Sans la phrase de passe, la sauvegarde est illisible : personne ne peut la récupérer.</div></div>
        <div class="row">
            <div class="row-text"><div class="row-label">Exporter une sauvegarde chiffrée</div>
                <div class="row-desc"><label><input type="checkbox" id="backup-history"> Inclure l'historique</label></div></div>
            <button type="button" class="preset" id="backup-export">Exporter…</button>
        </div>
        <div class="row">
            <div class="row-text"><div class="row-label">Restaurer une sauvegarde</div>
                <div class="row-desc">Fichier .nyxbak, puis sa phrase de passe.</div></div>
            <button type="button" class="preset" data-action="nyx://coffre/backup/restore">Restaurer…</button>
        </div>
    </section>
    <script>
    (function () {{
        'use strict';
        function nyxAction(u) {{
            if (window.chrome && window.chrome.webview) {{
                window.chrome.webview.postMessage(JSON.stringify({{ nyx: 'action', url: u }}));
            }}
        }}
        const F = ['uuid', 'label', 'name', 'street', 'postal', 'city', 'country', 'phone', 'email'];
        const el = (k) => document.getElementById('addr-' + k);
        document.querySelectorAll('.addr-edit').forEach((b) => b.addEventListener('click', () => {{
            const row = b.closest('.addr');
            F.forEach((k) => {{ el(k).value = row.dataset[k] || ''; }});
            el('label').focus();
        }}));
        const save = document.getElementById('addr-save');
        if (save) save.addEventListener('click', () => {{
            const q = new URLSearchParams();
            F.forEach((k) => q.set(k, el(k).value));
            nyxAction('nyx://coffre/address/save?' + q);
        }});
        const exp = document.getElementById('backup-export');
        if (exp) exp.addEventListener('click', () =>
            nyxAction('nyx://coffre/backup/export?history=' + (document.getElementById('backup-history').checked ? '1' : '0')));
    }})();
    </script>"#
    )
}

// ── Questions sous la barre ───────────────────────────────────────────────

/// « Remplir avec : Maison — 12 rue… ? » (une adresse proposée à la fois ;
/// « Autre adresse » passe à la suivante).
pub fn fill_question(label: &str) -> String {
    format!("Remplir avec : {label} ?")
}

/// Envoi d'onglet : un appareil proposé à la fois.
pub fn send_question(title: &str, device: &str) -> String {
    let title: String = title.trim().chars().take(60).collect();
    if title.is_empty() {
        format!("Envoyer cette page à {device} ?")
    } else {
        format!("Envoyer « {title} » à {device} ?")
    }
}

/// « Onglet reçu de <appareil> : <titre> ».
pub fn received_text(from: &str, title: &str, url: &str) -> String {
    let from = if from.trim().is_empty() { "d'un appareil lié".to_string() } else { format!("de {}", from.trim()) };
    let what: String = if title.trim().is_empty() { url } else { title.trim() }.chars().take(80).collect();
    format!("Onglet reçu {from} : {what}")
}

/// Bouton « non » d'une question à choix successifs.
pub fn next_label(has_next: bool, other: &'static str) -> &'static str {
    if has_next {
        other
    } else {
        "Annuler"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actions_analysees() {
        let op = CoffreOp::parse(
            "coffre/address/save",
            "uuid=&label=Maison&name=Alex&street=12+rue%0ABat+B&postal=75011&city=Paris&country=France&phone=06&email=a%40b.c",
        )
        .unwrap();
        let CoffreOp::SaveAddress(a) = op else { panic!() };
        let a = *a;
        assert_eq!((a.label.as_str(), a.street.as_str(), a.email.as_str()), ("Maison", "12 rue\nBat B", "a@b.c"));
        assert!(CoffreOp::parse("coffre/address/save", "uuid=a'%3B").is_none(), "uuid malformé");
        assert_eq!(CoffreOp::parse("coffre/address/delete", "uuid=ab12"), Some(CoffreOp::DeleteAddress("ab12".into())));
        assert_eq!(CoffreOp::parse("coffre/address/delete", "uuid="), None);
        assert_eq!(CoffreOp::parse("coffre/address/offer", "on=0"), Some(CoffreOp::OfferSave(false)));
        assert_eq!(CoffreOp::parse("coffre/address/offer", "on=1"), Some(CoffreOp::OfferSave(true)));
        assert_eq!(CoffreOp::parse("coffre/backup/export", "history=1"), Some(CoffreOp::Export { history: true }));
        assert_eq!(CoffreOp::parse("coffre/backup/export", ""), Some(CoffreOp::Export { history: false }));
        assert_eq!(CoffreOp::parse("coffre/backup/restore", ""), Some(CoffreOp::Restore));
        assert_eq!(CoffreOp::parse("coffre/eval", ""), None);
        assert_eq!(CoffreOp::parse("devices/pair", ""), None);
    }

    #[test]
    fn section_echappee() {
        let a = Address {
            uuid: "u1".into(),
            label: "<script>alert(1)</script>".into(),
            street: "1 \"rue\"".into(),
            city: "Paris".into(),
            ..Address::default()
        };
        let html = section_html(&[a], true);
        assert!(!html.contains("<script>alert"));
        assert!(html.contains("&lt;script&gt;"));
        assert!(html.contains("data-action=\"nyx://coffre/address/delete?uuid=u1\""));
        assert!(html.contains("address/offer?on=\" checked"));
        assert!(html.contains("Sans la phrase de passe, la sauvegarde est illisible"));
        let empty = section_html(&[], false);
        assert!(empty.contains("Aucune adresse enregistrée"));
        assert!(!empty.contains("address/offer?on=\" checked"));
    }

    #[test]
    fn textes() {
        assert_eq!(fill_question("Maison — 12 rue des Lilas"), "Remplir avec : Maison — 12 rue des Lilas ?");
        assert_eq!(send_question("Rust", "Pixel"), "Envoyer « Rust » à Pixel ?");
        assert_eq!(send_question("  ", "Pixel"), "Envoyer cette page à Pixel ?");
        assert_eq!(received_text("Pixel", "Docs", "https://d.rs"), "Onglet reçu de Pixel : Docs");
        assert_eq!(received_text("", "", "https://d.rs"), "Onglet reçu d'un appareil lié : https://d.rs");
        assert_eq!(next_label(true, "Autre appareil"), "Autre appareil");
        assert_eq!(next_label(false, "Autre appareil"), "Annuler");
    }
}
