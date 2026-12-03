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
