# Mode lecture (Android)

## Mode lecture

Menu ⋮ → **Mode lecture**, sur les pages http(s) seulement.

1. **Extraction, dans la page** — `ReaderMode.kt` exécute
   `assets/reader/Readability.js` + `assets/reader/extract.js` par
   `evaluateJavascript`, enveloppés dans une fonction anonyme (aucune
   globale ajoutée à la page). Readability travaille sur une copie du
   document : la page n'est jamais modifiée. Rien n'est téléchargé : les
   scripts viennent de l'APK.
2. **Nettoyage, en Rust** — le JSON renvoyé (titre, auteur, site, langue,
   HTML) n'est pas fiable. `NyxReader.prepare` (`nyx-ffi/reader_api.rs`)
   le passe à `nyx_core::reader::sanitize`, qui reconstruit l'article à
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

