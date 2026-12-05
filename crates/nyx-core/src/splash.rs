//! Animation d'ouverture (« splash ») : choix, durées, fichiers.
//!
//! Trois scènes 3D (`assets/splash/splash.js`, WebGL) : Éclipse,
//! Constellation (par défaut) et Marée, ou aucune. Le choix est une
//! préférence LOCALE de l'appareil (lue avant l'ouverture du coffre) :
//! fichier `splash.txt` sous Windows, préférences partagées sous Android.
//!
//! Durées : 1,8 s d'animation puis 0,3 s de fondu, jamais plus ; plus tôt
//! si le premier onglet est prêt avant.

/// Animation choisie.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Choice {
    Eclipse,
    #[default]
    Constellation,
    Maree,
    /// Démarrage instantané.
    Aucune,
}

impl Choice {
    /// Tous les choix, dans l'ordre du sélecteur.
    pub const ALL: [Choice; 4] = [Choice::Eclipse, Choice::Constellation, Choice::Maree, Choice::Aucune];

    /// Identifiant stable (fichier, préférence, `?v=` de la page).
    pub fn id(self) -> &'static str {
        match self {
            Self::Eclipse => "eclipse",
            Self::Constellation => "constellation",
            Self::Maree => "maree",
            Self::Aucune => "aucune",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Eclipse => "Éclipse",
            Self::Constellation => "Constellation",
            Self::Maree => "Marée",
            Self::Aucune => "Aucune",
        }
    }

    /// Phrase du sélecteur.
    pub fn desc(self) -> &'static str {
        match self {
            Self::Eclipse => "Une lune dans l'ombre, sculptée par la lumière.",
            Self::Constellation => "Des milliers d'étoiles se posent sur le logo.",
            Self::Maree => "Des rubans d'aurore, la lune se lève.",
            Self::Aucune => "Démarrage instantané.",
        }
    }

    /// Choix lu (fichier, préférence) ; inconnu ou vide → `None`.
    pub fn parse(s: &str) -> Option<Self> {
        let s = s.trim();
        Self::ALL.into_iter().find(|c| c.id().eq_ignore_ascii_case(s))
    }

    /// Choix lu, ou le défaut (Constellation).
    pub fn parse_or_default(s: &str) -> Self {
        Self::parse(s).unwrap_or_default()
    }

    /// Une scène à jouer ?
    pub fn plays(self) -> bool {
        self != Self::Aucune
    }
}

/// Animation, en millisecondes.
pub const DURATION_MS: u64 = 1800;
/// Fondu de sortie.
pub const FADE_MS: u64 = 300;
/// Au-delà, la coquille retire le splash quoi qu'il arrive (marge pour un
/// script qui ne répondrait pas).
pub const HARD_LIMIT_MS: u64 = DURATION_MS + FADE_MS + 400;

// Jamais plus de 2,1 s à l'écran ; la limite dure reste sous 2,6 s.
const _: () = assert!(DURATION_MS + FADE_MS == 2100 && HARD_LIMIT_MS > DURATION_MS + FADE_MS && HARD_LIMIT_MS <= 2600);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_constellation() {
        assert_eq!(Choice::default(), Choice::Constellation);
        assert_eq!(Choice::parse_or_default(""), Choice::Constellation);
        assert_eq!(Choice::parse_or_default("n'importe quoi"), Choice::Constellation);
    }

    #[test]
    fn ids_round_trip() {
        for c in Choice::ALL {
            assert_eq!(Choice::parse(c.id()), Some(c));
            assert_eq!(Choice::parse(&format!(" {}\n", c.id().to_uppercase())), Some(c));
            assert!(!c.label().is_empty() && !c.desc().is_empty());
        }
        assert!(!Choice::Aucune.plays() && Choice::Maree.plays());
        assert_eq!(Choice::Maree.label(), "Marée");
    }

    /// Mêmes identifiants dans le script, le sélecteur Android et les
    /// préférences Kotlin.
    #[test]
    fn shells_know_every_choice() {
        let js = include_str!("../../../assets/splash/splash.js");
        let kotlin = include_str!("../../../android/app/src/main/java/io/nyx/browser/SplashPrefs.kt");
        for c in Choice::ALL {
            assert!(kotlin.contains(&format!("\"{}\"", c.id())), "Kotlin : {}", c.id());
            if c.plays() {
                assert!(js.contains(&format!("{}:", c.id())), "splash.js : {}", c.id());
            }
        }
        assert!(js.contains(&format!("DURATION = {}", DURATION_MS)), "durée du script");
        assert!(js.contains(&format!("FADE = {}", FADE_MS)), "fondu du script");
    }
}
