//! Actions des Paramètres propres au contenu (`nyx://confort/…`) — pur,
//! testé sur l'hôte. Émetteur interne de confiance seulement (revalidé par
//! `nav::local_decide`), comme les autres actions des Paramètres.

use nyx_core::home_shortcuts::Mode;

/// Préfixe des actions.
pub const PREFIX: &str = "confort/";

/// Action demandée par la page des Paramètres.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfortOp {
    /// Raccourcis de l'accueil : mode d'affichage.
    ShortcutsMode(Mode),
    /// Sites assombris : oublier toutes les exceptions.
    ForgetDarkSites,
}

impl ConfortOp {
    /// `path` sans `/` final (`confort/raccourcis`), `query` sans `?`.
    pub fn parse(path: &str, query: &str) -> Option<Self> {
        match path.strip_prefix(PREFIX)? {
            "raccourcis" => crate::nav::query_param(query, "mode").and_then(Mode::parse).map(Self::ShortcutsMode),
            "assombrir/oublier" => Some(Self::ForgetDarkSites),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_known_actions_only() {
        assert_eq!(ConfortOp::parse("confort/raccourcis", "mode=focus"), Some(ConfortOp::ShortcutsMode(Mode::Focus)));
        assert_eq!(ConfortOp::parse("confort/assombrir/oublier", ""), Some(ConfortOp::ForgetDarkSites));
        for (p, q) in [("confort/raccourcis", ""), ("confort/raccourcis", "mode=x"), ("confort/autre", ""), ("raccourcis", "mode=off")] {
            assert_eq!(ConfortOp::parse(p, q), None, "{p}?{q}");
        }
    }
}
