# Mode lecture, sites en sombre et raccourcis de l'accueil (Android, Windows)

## Mode lecture

Menu ⋮ → **Mode lecture**, sur les pages http(s) seulement.

1. **Extraction, dans la page** — `ReaderMode.kt` exécute
   `assets/reader/Readability.js` + `assets/reader/extract.js` par
   `evaluateJavascript`, enveloppés dans une fonction anonyme (aucune
   globale ajoutée à la page). Readability travaille sur une copie du
   document : la page n'est jamais modifiée. Rien n'est téléchargé : les
   scripts viennent de l'APK.
2. **Nettoyage, en Rust** — le JSON renvoyé (titre, auteur, site, langue,
   HTML) n'est pas fiable. `NyxReader.prepare` (`nyx-ffi/reader_api.rs`,
   qui délègue à `nyx_core::reader_prepare`, partagé avec Windows) le
   passe à `nyx_core::reader::sanitize`, qui reconstruit l'article à
   partir d'une liste blanche stricte : balises de texte, listes, tableaux,
   figures, liens, images ; aucun script, gestionnaire `on*`, `style`,
   cadre, formulaire, média ni SVG ; liens `http(s)` / `mailto`, images
   `https` ou `data:image/` matriciel ; `javascript:` & co retirés même
   masqués par des entités. Hors du thread UI.
3. **Affichage** — `ReaderActivity.kt` : une WebView légère, JavaScript
   coupé, document chargé par `loadDataWithBaseURL` (origine opaque) avec la
   CSP `default-src 'none'; img-src https: data:; style-src 'unsafe-inline'`
   et `referrer no-referrer`. Les images passent encore par le bloqueur
   NyxGuard. Onglet privé : la WebView de lecture vit dans le profil privé.
   Couleurs de la palette Nyx (ou WuOS quand Nyx la suit), taille du texte
   A− / A+ et police avec / sans empattements retenues. Toucher un lien
   l'ouvre dans l'onglet d'origine ; Retour revient à la page.

Pas d'article trouvé (page trop courte, liste, application web…) : toast
« Pas d'article à mettre en lecture sur cette page ».

### Readability.js (tiers)

`assets/reader/Readability.js` est la bibliothèque **Readability** de
Mozilla, version **0.6.0** (paquet npm `@mozilla/readability`), copiée sans
modification avec son en-tête de licence :

- licence : Apache License 2.0 (texte : `assets/reader/LICENSE-Readability.md`) ;
- source : <https://github.com/mozilla/readability> ;
- SHA-256 du fichier : `34dcab3d0832d0019f02990eed6b6124e029e8c32b9f0c6f2550544ff8dff174`.

Mise à jour : remplacer le fichier par celui d'une version publiée, mettre
à jour la version et l'empreinte ci-dessus. `extract.js` n'utilise que
`new Readability(doc, options).parse()`.

## Sites en sombre

Réglages → Apparence → **Assombrir les sites sans thème sombre** (coupé par
défaut). `SiteDarkening.kt` pilote
`WebSettingsCompat.setAlgorithmicDarkeningAllowed` (fonction
`ALGORITHMIC_DARKENING` d'androidx.webkit, effective avec targetSdk ≥ 33
quand le thème de l'appli est sombre) : seulement quand la palette Nyx est
sombre, jamais sur un site exclu. Les pages qui ont leur propre thème sombre
ne sont pas retouchées.

- Exception par site : menu ⋮ → **Ne pas assombrir ce site** (hôte sans
  `www.`, 500 sites au plus, préférences locales jamais synchronisées).
  Onglet privé : l'exception ne vaut que pour cet onglet, en mémoire.
- Appliqué aux onglets ouverts sans rechargement (réglage, exception,
  palette changée), puis à chaque navigation.
- WebView sans `ALGORITHMIC_DARKENING` : interrupteur grisé et expliqué.

## Windows (nyx-win)

### Mode lecture

Menu ⋮ → **Mode lecture**, ou **F9**, sur les pages http(s) seulement.

1. **Extraction** — mêmes fichiers qu'Android (`assets/reader/`), même
   enveloppe anonyme (`reader::SCRIPT`), exécutés par `ExecuteScript`.
2. **Nettoyage** — `nyx_core::reader_prepare` (partagé avec Android), sur
   un fil de travail.
3. **Affichage** — page interne `https://nyx.localhost/lecture?a=<jeton>`
   chargée dans l'onglet : Précédent revient à la page, un lien de
   l'article s'ouvre dans l'onglet. Jeton aléatoire de 128 bits (une page
   web ne peut pas deviner l'adresse d'un article d'un autre onglet), huit
   articles gardés en mémoire, jamais écrits. CSP
   `default-src 'none'; img-src https: data:; style-src 'unsafe-inline';
   base-uri 'none'; form-action 'none'; frame-ancestors 'none'` : **aucun
   script**. A− / A+ (7 tailles) et police avec / sans empattements en CSS
   pur (cases radio cachées) — conséquence : le choix n'est pas retenu
   d'une lecture à l'autre. Palette Nyx (jetons `--nyx-*`).
4. **Frontière de confiance** — la page de lecture est servie par le
   protocole `nyx` mais montre le texte et les liens d'un site :
   `nav::is_trusted` la traite comme une page web. Un lien d'article vers
   `https://nyx.localhost/history/clear` (ou toute autre action interne)
   est refusé.

### Sites en sombre

Paramètres → Apparence → **Assombrir les sites sans thème sombre** (réglage
`dark_websites`, coupé par défaut ; la palette de Nyx est toujours sombre
sous Windows). Exception par site : menu ⋮ → **Ne pas assombrir ce site**
(hôte sans `www.`, 500 au plus, clé `local.dark_skip` du coffre : chiffrée,
jamais synchronisée ; navigation privée : en mémoire seulement).

WebView2 n'a pas d'assombrissement algorithmique. Deux étages :

1. le profil WebView2 préfère le sombre (`PreferredColorScheme`, posé par
   wry avec le thème sombre) : les sites qui ont un thème sombre
   l'affichent d'eux-mêmes ;
2. sinon, `crates/nyx-win/src/darken.js` en début de document (cadre
   principal) pose une feuille construite (`adoptedStyleSheets`, donc hors
   CSP de la page) : `html{filter:invert(.9) hue-rotate(180deg)}`, images,
   vidéos, canvas, cadres et objets ré-inversés, fond blanc explicite de
   spécificité nulle pour la toile. Au `DOMContentLoaded` puis au `load`,
   la feuille est retirée si la page déclare un `color-scheme` sombre, ou
   si son fond (ou, fond transparent, son texte) calculé est sombre.

Limites :

- une page sombre sans déclaration peut apparaître claire un instant,
  jusqu'au premier contrôle ;
- images de fond posées par feuille de style (hors attribut `style`),
  dégradés, emoji et SVG en ligne restent inversés ; les médias
  ré-inversés sont un peu adoucis (inversion à 90 %) ;
- le contenu des cadres (iframes) est affiché tel quel, clair ;
- les couleurs obtenues ne sont pas celles d'un vrai thème sombre ;
- un site qui pose lui-même un `filter` sur `html` est perturbé : utiliser
  l'exception ;
- premier chargement d'un onglet : le script peut arriver après le début
  du document ; il est alors appliqué à la fin du chargement.

### Raccourcis de l'accueil

Même réglage du coffre qu'Android (`home_shortcuts`, modèle partagé
`nyx_core::home_shortcuts`) : la liste se synchronise entre le PC et le
téléphone. Bande discrète + panneau (défaut), panneau seulement, ou
masqués : Paramètres → Raccourcis de l'accueil (clé `local.` : propre au
PC). Menu ⋮ → **Ajouter à l'accueil** ; sur la page Nouvel onglet, clic
droit (ou appui long) sur un raccourci : Renommer / Déplacer / Retirer ;
« + Ajouter » : adresse et nom.

La page ne reçoit que la liste (nom, adresse, couleur, icône `data:`), le
mode et deux ou trois sites récents (aucun en navigation privée) ; ses
messages `{nyx:"home",…}` ne sont acceptés que si WebView2 les attribue à
la page Nouvel onglet affichée par l'onglet. Icônes : favicon déjà chargée
par WebView2 pour la page d'un raccourci (`GetFavicon`), réduite à 48 px,
12 Ko au plus, gardée dans le coffre sous `local.home_shortcut_icons`
(jamais synchronisée, jamais téléchargée chez un tiers).
