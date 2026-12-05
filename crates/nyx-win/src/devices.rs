//! « Appareils liés » côté UI — pur, testé sur l'hôte : actions internes
//! `nyx://devices/…` émises par la page Réglages, état affiché (alimenté
//! par les événements de `sync_service`), rendu de la section HTML.

use nyx_core::url::{form_decode, form_encode, html_escape};

use crate::firewall;
use crate::sync_service::{DeviceRow, Event, LastSync};

/// Action demandée par la page Réglages (déjà autorisée par
/// `security::decide` : page émettrice interne).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceOp {
    Pair,
    Sync,
    /// « Autoriser Nyx dans le pare-feu » (invite UAC de Windows).
    Firewall,
    Rename(String),
    /// Ouvre la confirmation (dans le chrome) ; rien n'est retiré ici.
    Revoke(String),
}

fn query_value(url: &str, key: &str) -> Option<String> {
    let query = url.split_once('?')?.1;
    query.split('&').find_map(|pair| {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        (k == key).then(|| form_decode(v))
    })
}

impl DeviceOp {
    /// `nyx://devices/<op>[?…]` → action. `None` si inconnue ou incomplète.
    pub fn parse(policy_url: &str) -> Option<Self> {
        let rest = policy_url.trim().strip_prefix("nyx://devices/")?;
        let op = rest.split(['?', '#']).next().unwrap_or("");
        match op {
            "pair" => Some(Self::Pair),
            "sync" => Some(Self::Sync),
            "firewall" => Some(Self::Firewall),
            "rename" => {
                let name: String = query_value(rest, "name")?.trim().chars().take(64).collect();
                (!name.is_empty()).then_some(Self::Rename(name))
            }
            "revoke" => {
                let id = query_value(rest, "id")?;
                (!id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
                    .then_some(Self::Revoke(id))
            }
            _ => None,
        }
    }
}

/// État affiché dans Réglages.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DevicesUi {
    pub devices: Vec<DeviceRow>,
    pub last: Option<LastSync>,
    pub port: Option<u16>,
    /// Service indisponible (port, coffre) : pourquoi.
    pub error: Option<String>,
    /// Synchronisation manuelle en cours.
    pub syncing: bool,
    /// Réseau actif en profil « Public » (`None` : inconnu).
    pub public_network: Option<bool>,
    /// Dernier appairage expiré sans qu'aucun téléphone n'ait pu se
    /// connecter : pare-feu probable.
    pub nobody_came: bool,
    /// Adresses `ip:port` de ce PC (dernière offre affichée).
    pub addrs: Vec<String>,
}

impl DevicesUi {
    /// Intègre un événement du service. `true` si l'affichage a changé.
    pub fn apply(&mut self, event: &Event) -> bool {
        let before = self.clone();
        match event {
            Event::Listening { port, error } => {
                self.port = *port;
                self.error.clone_from(error);
            }
            Event::Devices(rows) => self.devices.clone_from(rows),
            Event::LastSync(last) => self.last = Some(last.clone()),
            Event::Synced { last, .. } => {
                self.last = Some(last.clone());
                self.syncing = false;
            }
            Event::Failed(msg) => {
                self.error = Some(msg.clone());
                self.port = None;
            }
            Event::Network { public } => self.public_network = *public,
            Event::PairOffer { addrs, .. } => self.addrs.clone_from(addrs),
            Event::PairDone { result, nobody_came } => {
                // Un téléphone est passé : plus de soupçon ; une annulation
                // ne prouve rien.
                if result.is_ok() {
                    self.nobody_came = false;
                } else if *nobody_came {
                    self.nobody_came = true;
                }
            }
            Event::PairVerify { .. } | Event::PairWaiting | Event::Notice(_) => {}
        }
        *self != before
    }

    /// Nom de cet appareil.
    pub fn my_name(&self) -> &str {
        self.devices.iter().find(|d| d.this_device).map_or("", |d| d.name.as_str())
    }

    /// Nom d'un autre appareil actif (confirmation de révocation).
    pub fn active_name(&self, id: &str) -> Option<&str> {
        self.devices.iter().find(|d| d.id == id && !d.this_device && !d.revoked).map(|d| d.name.as_str())
    }
}

fn format_date(ms: u64, fmt: &str) -> String {
    i64::try_from(ms)
        .ok()
        .and_then(chrono::DateTime::from_timestamp_millis)
        .map(|d| d.with_timezone(&chrono::Local).format(fmt).to_string())
        .unwrap_or_default()
}

/// Section « Appareils liés » de la page Réglages. Toute donnée est
/// échappée ; les boutons n'émettent que des actions `nyx://devices/…`.
pub fn section_html(ui: &DevicesUi) -> String {
    let others: String = ui
        .devices
        .iter()
        .filter(|d| !d.this_device && !d.revoked)
        .map(|d| {
            let action = format!("nyx://devices/revoke?id={}", form_encode(&d.id));
            format!(
                "<div class=\"row\"><div class=\"row-text\"><div class=\"row-label\">{}</div>\
                 <div class=\"row-desc\">Ajouté le {}</div></div>\
                 <button type=\"button\" class=\"preset\" data-action=\"{}\">Retirer</button></div>",
                html_escape(&d.name),
                html_escape(&format_date(d.added_at_ms, "%d/%m/%Y")),
                html_escape(&action),
            )
        })
        .collect();
    let others = if others.is_empty() {
        "<div class=\"row\"><span class=\"none\">Aucun appareil lié pour l'instant</span></div>".to_string()
    } else {
        others
    };
    let last = match &ui.last {
        _ if ui.syncing => "Synchronisation en cours…".to_string(),
        Some(l) => format!(
            "Dernière synchronisation : {} — {}",
            format_date(l.at_ms, "%d/%m %H:%M"),
            if l.message.is_empty() { if l.ok { "réussie" } else { "échec" } } else { l.message.as_str() }
        ),
        None => "Jamais synchronisé".to_string(),
    };
    let service = match (&ui.error, ui.port) {
        (Some(e), _) => format!("<div class=\"row-desc warn\">{}</div>", html_escape(e)),
        (None, Some(p)) if !ui.addrs.is_empty() => format!(
            "<div class=\"row-desc\">Service actif sur le réseau local : {} (port TCP {p}).</div>",
            html_escape(&ui.addrs.join(", "))
        ),
        (None, Some(p)) => format!("<div class=\"row-desc\">Service actif sur le port {p} (réseau local).</div>"),
        (None, None) => "<div class=\"row-desc\">Démarrage du service…</div>".to_string(),
    };
    let mut warnings = String::new();
    if ui.public_network == Some(true) {
        warnings.push_str(&format!(
            "<div class=\"row-desc warn\">Le réseau de ce PC est en profil « Public » : Windows y bloque les \
             téléphones. Passez-le en « Privé » : {}</div>",
            html_escape(firewall::PRIVATE_PROFILE_STEPS)
        ));
    }
    if ui.nobody_came {
        warnings.push_str(
            "<div class=\"row-desc warn\">Lors du dernier essai, aucun téléphone n'a pu joindre ce PC : \
             le pare-feu Windows bloque probablement Nyx.</div>",
        );
    }
    let troubleshoot = format!(
        "<div class=\"row\"><div class=\"row-text\"><div class=\"row-label\">Le téléphone ne trouve pas ce PC ?</div>\
         {warnings}<div class=\"row-desc\">Même Wi-Fi des deux côtés (pas de Wi-Fi « invité » qui isole les appareils, pas de VPN), \
         réseau en profil « Privé » : {private}</div>\
         <div class=\"row-desc\">Pare-feu : « Autoriser Nyx dans le pare-feu » ajoute une règle pour Nyx seul, sur les \
         réseaux privés seulement ; Windows demande l'accord d'un administrateur. Sans droits administrateur : {manual}</div>\
         </div>\
         <button type=\"button\" class=\"preset\" data-action=\"nyx://devices/firewall\">Autoriser Nyx dans le pare-feu</button></div>",
        private = html_escape(firewall::PRIVATE_PROFILE_STEPS),
        manual = html_escape(firewall::MANUAL_STEPS),
    );
    format!(
        "<section class=\"section\" id=\"devices\">\
         <div class=\"section-head\">Appareils liés</div><div class=\"divider\"></div>\
         <div class=\"stack\"><div class=\"row-text\"><div class=\"row-label\">Nom de cet appareil</div>\
         <div class=\"row-desc\">Affiché sur vos autres appareils lors des prochains appairages.</div></div>\
         <div class=\"inline\"><input type=\"text\" id=\"devname\" class=\"field\" maxlength=\"64\" value=\"{name}\">\
         <button type=\"button\" class=\"preset\" id=\"devname-save\">Renommer</button></div></div>\
         {others}\
         <div class=\"row\"><div class=\"row-text\"><div class=\"row-label\">{last}</div>{service}\
         <div class=\"row-desc\">Au premier usage, Windows demande d'autoriser Nyx : choisissez « Autoriser » \
         sur les réseaux privés (jamais publics). Mots de passe, favoris, historique et réglages sont chiffrés \
         de bout en bout, sans compte ni serveur.</div></div></div>\
         <div class=\"row\"><button type=\"button\" class=\"preset\" data-action=\"nyx://devices/pair\">Ajouter un téléphone</button>\
         <button type=\"button\" class=\"preset\" data-action=\"nyx://devices/sync\">Synchroniser maintenant</button></div>\
         {troubleshoot}\
         </section>",
        name = html_escape(ui.my_name()),
        last = html_escape(&last),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, name: &str, me: bool, revoked: bool) -> DeviceRow {
        DeviceRow { id: id.into(), name: name.into(), added_at_ms: 1_700_000_000_000, revoked, this_device: me }
    }

    #[test]
    fn parse_actions() {
        assert_eq!(DeviceOp::parse("nyx://devices/pair"), Some(DeviceOp::Pair));
        assert_eq!(DeviceOp::parse("nyx://devices/sync?t=1"), Some(DeviceOp::Sync));
        assert_eq!(
            DeviceOp::parse("nyx://devices/rename?name=PC+du+salon%20%C3%A9"),
            Some(DeviceOp::Rename("PC du salon é".into()))
        );
        assert_eq!(DeviceOp::parse("nyx://devices/rename?name=++"), None);
        assert_eq!(DeviceOp::parse("nyx://devices/rename"), None);
        let long = format!("nyx://devices/rename?name={}", "a".repeat(200));
        assert_eq!(DeviceOp::parse(&long), Some(DeviceOp::Rename("a".repeat(64))));
        assert_eq!(DeviceOp::parse("nyx://devices/revoke?id=0123abcd"), Some(DeviceOp::Revoke("0123abcd".into())));
        assert_eq!(DeviceOp::parse("nyx://devices/revoke?id=a%22b"), None);
        assert_eq!(DeviceOp::parse("nyx://devices/revoke?id="), None);
        assert_eq!(DeviceOp::parse("nyx://devices/firewall"), Some(DeviceOp::Firewall));
        assert_eq!(DeviceOp::parse("nyx://devices/wipe"), None);
        assert_eq!(DeviceOp::parse("nyx://settings"), None);
    }

    #[test]
    fn etat_suivi_par_evenements() {
        let mut ui = DevicesUi::default();
        assert!(ui.apply(&Event::Listening { port: Some(47420), error: None }));
        assert!(!ui.apply(&Event::Listening { port: Some(47420), error: None }));
        assert!(ui.apply(&Event::Devices(vec![row("me", "PC", true, false), row("p", "Pixel", false, false)])));
        assert_eq!(ui.my_name(), "PC");
        assert_eq!(ui.active_name("p"), Some("Pixel"));
        assert_eq!(ui.active_name("me"), None, "jamais soi-même");
        ui.syncing = true;
        let last = LastSync { at_ms: 1, ok: true, message: "ok".into() };
        assert!(ui.apply(&Event::Synced { last: last.clone(), changed: false }));
        assert!(!ui.syncing);
        assert_eq!(ui.last, Some(last));
        assert!(!ui.apply(&Event::Notice("x".into())));
        assert!(ui.apply(&Event::Failed("Coffre inaccessible".into())));
        assert_eq!(ui.port, None);

        // Dépannage : profil réseau, adresses, appairage sans visiteur.
        assert!(ui.apply(&Event::Network { public: Some(true) }));
        let offer = Event::PairOffer {
            offer: "nyxpair:v1:x".into(),
            qr_svg: String::new(),
            code: "123456".into(),
            addrs: vec!["192.168.1.20:47420".into()],
            expires_at_ms: 1,
        };
        assert!(ui.apply(&offer));
        assert_eq!(ui.addrs, vec!["192.168.1.20:47420".to_string()]);
        assert!(ui.apply(&Event::PairDone { result: Err("x".into()), nobody_came: true }));
        assert!(ui.nobody_came);
        assert!(!ui.apply(&Event::PairDone { result: Err("Appairage annulé".into()), nobody_came: false }));
        assert!(ui.nobody_came, "une annulation ne prouve rien");
        assert!(ui.apply(&Event::PairDone { result: Ok("Pixel".into()), nobody_came: false }));
        assert!(!ui.nobody_came);
        assert!(!ui.apply(&Event::PairVerify { code: "1".into(), device: "P".into() }));
        assert!(!ui.apply(&Event::PairWaiting));
    }

    #[test]
    fn section_depannage_pare_feu() {
        let mut ui = DevicesUi { port: Some(47420), ..DevicesUi::default() };
        let html = section_html(&ui);
        assert!(html.contains("data-action=\"nyx://devices/firewall\""));
        assert!(html.contains("Autoriser Nyx dans le pare-feu"));
        assert!(html.contains("Type de profil réseau") && html.contains("administrateur"));
        assert!(!html.contains("profil « Public » : Windows"), "pas d'alerte sans raison");
        ui.public_network = Some(true);
        ui.nobody_came = true;
        ui.addrs = vec!["192.168.1.20:47420".into()];
        let html = section_html(&ui);
        assert!(html.contains("profil « Public » : Windows"));
        assert!(html.contains("aucun téléphone n'a pu joindre ce PC"));
        assert!(html.contains("192.168.1.20:47420 (port TCP 47420)"));
        // Écoute impossible : dit pourquoi.
        let err = section_html(&DevicesUi { error: Some("aucun port libre".into()), ..DevicesUi::default() });
        assert!(err.contains("row-desc warn\">aucun port libre"));
    }

    #[test]
    fn section_echappee_et_complete() {
        let ui = DevicesUi {
            devices: vec![
                row("me", "PC <b>", true, false),
                row("p1", "Tél \"x\"", false, false),
                row("old", "Volé", false, true),
            ],
            port: Some(47421),
            ..DevicesUi::default()
        };
        let html = section_html(&ui);
        assert!(html.contains("value=\"PC &lt;b&gt;\""));
        assert!(html.contains("Tél &quot;x&quot;") || html.contains("Tél &#34;x&#34;"), "{html}");
        assert!(!html.contains("Volé"), "révoqués masqués");
        assert!(html.contains("data-action=\"nyx://devices/revoke?id=p1\""));
        assert!(html.contains("data-action=\"nyx://devices/pair\"") && html.contains("nyx://devices/sync"));
        assert!(html.contains("port 47421") && html.contains("Jamais synchronisé"));
        assert!(html.contains("réseaux privés"));
        let empty = section_html(&DevicesUi { error: Some("<x>".into()), ..DevicesUi::default() });
        assert!(empty.contains("Aucun appareil lié") && empty.contains("&lt;x&gt;"));
    }
}
