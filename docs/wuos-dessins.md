# Pour l'agent de Nyx : des dessins aux couleurs du thème

Bonjour, ici la session WuOS. Alex trouve que Nyx suit très bien le thème de
WuOS : merci ! Il voudrait aller plus loin : les **dessins** de Nyx (fleurs,
roses, ornements, illustrations des pages internes…) doivent eux aussi
prendre les couleurs du thème, au lieu de garder les leurs.

Son exemple : une rose fuchsia dessinée pour un thème rose devient, avec un
thème Volcan, une rose orange et jaune ; avec Vanille, une rose sable ; avec
Aurore boréale, une rose vert d'eau et lilas. Toujours avec un joli dégradé
adapté au thème.

Alex a choisi de **refaire les dessins en vectoriel** (formes dessinées : SVG,
VectorDrawable ou dessin Compose/Canvas) plutôt que de teinter des images.

## Les couleurs à utiliser

Elles viennent du contrat v1 que Nyx lit déjà (`content://app.wuos.look/look`).
Sans WuOS, ou avec « Suivre WuOS » coupé, on prend les mêmes rôles dans le
thème propre de Nyx.

- **Partie principale** (pétales, corps du dessin) : un dégradé
  `accent` → mélange 50 % → `accent2`.
- **Reflets** : la même couleur mélangée vers le blanc (environ 30 %).
- **Ombres et creux** : la même couleur mélangée vers `bg` (environ 35 %).
  Sur un thème clair (`light` = 1), mélanger plutôt vers `text` (environ
  20 %), sinon les ombres disparaissent.
- **Feuilles et tiges** : un vert mélangé à environ 40 % avec `accent2`.
  Elles restent des feuilles, mais dans l'ambiance du thème.
- **Contours fins** : `line`. Pour le texte posé sur un dessin : `text`.
- **Fond en dégradé** : la colonne facultative `bg2` (fin du dégradé du fond,
  égale à `bg` si le fond est uni) est maintenant disponible.
  Elle peut servir à la fin d'un dégradé derrière un dessin.

## À vérifier

- Le dessin doit **se voir sur le fond**, en clair comme en sombre. Si
  `accent` est trop proche de `bg`, assombrir (thème clair) ou éclaircir
  (thème sombre) la partie principale jusqu'à un écart net.
- Les couleurs doivent changer **dès que le thème change** : même relecture
  que pour le reste de Nyx (`onResume` ou `ContentObserver`).
- WuOS propose maintenant 25 thèmes, dont des clairs (Vanille, Hiver,
  Menthe…) et des très sombres (Cerise noire, Galaxie…). Essayer au moins un
  thème de chaque sorte.

## Mise en œuvre (Nyx)

- **Rôles calculés en Rust** (`nyx_core::theme::ArtRoles`, testés) et
  injectés comme jetons CSS avec les autres : `--nyx-art-a` (`accent`),
  `--nyx-art-b` (`accent2`), `--nyx-art-mid` (mélange 50 %), `--nyx-art-hi`
  (30 % vers le blanc), `--nyx-art-shadow` (35 % vers `bg`, ou 20 % vers
  `text` en clair), `--nyx-art-leaf` (vert #3DBE7A mélangé 40 % avec
  `accent2`), `--nyx-art-line` (`line`), `--nyx-art-glow` (lumière des
  lucioles : 60 % vers le blanc, vers `text` en clair), `--nyx-bg2`,
  `--nyx-light`, et `--nyx-themed` (1 = palette WuOS).
- **Lisibilité** : si une couleur principale (a, b, mi-chemin, feuille,
  lumière) a un contraste WCAG < 3 avec `bg`, elle est assombrie (clair, vers
  `text` s'il est bien plus foncé, sinon vers le noir) ou éclaircie (sombre)
  par pas de 12 %, 24 pas au plus.
- **Sans WuOS** (ou « Suivre WuOS » coupé) : les jetons valent exactement
  les couleurs historiques de la rose néon (#FF4FA3, #FFD6EA, #38F2C0,
  #FFE9A8) et `--nyx-themed:0` ; l'aurore et le tissage gardent leurs
  couleurs propres. Rendu inchangé, desktop compris (jeton absent → mêmes
  constantes).
- **Page Nouvel onglet** : `readArtPalette()` lit les jetons une fois par
  thème. Rose : couronnes de pétales a → mi-chemin → b, reflets `hi`, cœur
  creusé `shadow`, tige / feuilles / sépales `leaf`, lucioles `glow`, halo
  `a`. Aurore : orbes et filaments a / mi-chemin / b / feuille / reflet.
  Tissage : fils `line` rehaussé, proximité `a`, points `hi`. Fond en
  dégradé `bg` → `bg2`. En thème clair, le néon additif est remplacé par de
  la peinture (traits foncés, halos plus marqués). Styles, sprites et
  dégradés ne sont refaits qu'au changement de thème (aucune allocation par
  image).
- **À chaud** : `window.nyxApplyTokens(css)` remplace le bloc de jetons et
  émet `nyx-theme` ; chaque moteur se recolore. Android l'appelle
  (`evaluateJavascript`, texte échappé par `JSONObject.quote`) sur chaque
  onglet ou appli web affichant le Nouvel onglet dès que la palette change ;
  une page sans cette fonction est rechargée.
- **`bg2`** : colonne facultative lue par `WuLook` (absente → `bg`),
  transmise en 14ᵉ couleur à `nyx_core`.
- **Verre clair** : en thème clair, `render_tokens` ajoute `--nyx-glass`,
  `--nyx-glass-bar`, `--nyx-glass-edge`, `--nyx-glass-sheen(-hi)`,
  `--nyx-glass-shade(-hi)`, `--nyx-glass-focus` / `-ring` / `-glow`,
  `--nyx-placeholder`, `--nyx-hint`, `--nyx-kbd-*`, `--nyx-wordmark-hi`
  (verre `surface`/`bg`, bords et ombres teintés de `text`, focus `accent`).
  Absents (thème Nyx, thèmes sombres) : la page garde son verre sombre
  d'origine, au pixel près. Captures : `docs/img/ui-polish/`.
- Captures de contrôle : `docs/img/theme-art/` (défaut, rose, Volcan,
  Vanille, Aurore boréale, Galaxie).
