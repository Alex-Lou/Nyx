# Fonds animés de la page Nouvel onglet

La page `assets/newtab.html` propose quatorze « ambiances » : les cinq
historiques (Nébuleuse, Aurore, Ciel, Tissage, Rose), le Tourbillon (2D) et
huit scènes 3D WebGL (Flux, Sphère, Tesseract, Géode, Topographie, Méduses,
Système solaire, Récif lumineux). On les choisit avec la bulle de verre en bas de la page.

![Thèmes 3D, téléphone, palette Nyx](img/themes-3d/solaire-nyx.jpg)

## Architecture

La page ne contient que le HTML, le CSS et les jetons `{{TOKENS}}`. Le code
vit dans `assets/newtab/`, en scripts classiques chargés en `defer` dans cet
ordre (pas de modules ES : la page GTK est en `file://`) :

| fichier | rôle |
|---|---|
| `core.js` | registre des thèmes, cycle de vie, contexte WebGL unique, palette lue dans les jetons, gouverneur, pointeur, persistance, `nyxApplyTokens` |
| `gl-util.js` | kit GL : programmes (emplacements d'uniformes et d'attributs en cache), tampons, maillages, tracé ; suivi et libération de tout ce qui est créé ; matrices ; GLSL commun |
| `stage3d.js` | moteur commun des scènes 3D : décor (dégradé, halo, horizon, étoiles), boucle, caméra orbitale, paliers |
| `theme-fluid.js` | Nébuleuse et Ciel (fluide WebGL d'origine, inchangé) |
| `theme-aurora.js`, `theme-loom.js`, `theme-rose.js` | moteurs Canvas-2D d'origine, déplacés tels quels |
| `theme-vortex.js` | Tourbillon (Canvas-2D, tableaux typés, sprites) |
| `theme-flux.js` … `theme-recif.js` | une scène 3D par fichier |
| `picker.js` | bulle + panneau de choix |
| `shortcuts.js` | raccourcis (Android : données par le pont `nyxhome`, bande discrète + panneau sous la recherche) ; sans pont, rien ne s'affiche |

Les coquilles servent ces fichiers par **liste blanche exacte**
(`nyx_core::newtab_assets`, testée) : Windows les sert sous
`https://nyx.localhost/newtab/<nom>.js`, Android (`NewTabPage.kt`, même
liste, vérifiée par un test Rust) sous `https://appassets.androidplatform.net/newtab/<nom>.js`,
GTK les recopie en ligne dans la page (`inline_scripts`). Tout autre chemin
répond 404 ; aucun chemin n'est construit à partir de la requête. La CSP de la
page autorise `script-src 'self' 'unsafe-inline'`.

### Cycle de vie

Un seul thème actif. `NyxNT.use(id)` **arrête** l'ancien (`engine.stop()`)
avant de démarrer le suivant : boucle coupée, écouteurs retirés, programmes,
tampons, textures et FBO supprimés, tableaux typés abandonnés, surface du
canvas 2D rendue (`width = height = 0`). Le canvas WebGL `#fx` porte l'unique
contexte, partagé par le fluide et les scènes 3D ; perte et restauration du
contexte sont gérées par `core.js` (arrêt puis redémarrage du thème actif).
Onglet caché : aucune image planifiée. Mouvement réduit : une image fixe,
redessinée seulement au doigt, au redimensionnement ou au changement de palette.

Le choix validé est enregistré dans `localStorage` (`nyx.theme`, accès
protégé par `try/catch`) et restauré au chargement ; Méduses par défaut (repli Nébuleuse si WebGL est indisponible).

### Couleurs

Toutes les couleurs viennent des jetons (`--nyx-art-*`, `--nyx-bg`,
`--nyx-bg2`, `--nyx-text`, `--nyx-light` ; voir `wuos-dessins.md`).
`NyxNT.pal` = `readArtPalette()` + `spark` (reflet vif : quasi blanc en
sombre, encre foncée en clair). L'évènement `nyx-theme` (palette WuOS changée
à chaud) recalcule la palette une fois et prévient le thème actif et les
vignettes ; rien n'est recalculé par image. En thème clair, les particules
passent en mélange normal ; Méduses, Système solaire et Récif gardent leur lueur
avec des cœurs plus grands et plus foncés (`uInk`).

## Récif lumineux (`theme-recif.js`)

Un banc de poissons bioluminescents en particules et deux raies manta en
filaments, vues de dessous, dans la neige marine.

- **Banc** : 64 poissons (48 sur téléphone), comportement calculé en JS
  (séparation, alignement, cohésion, but errant, tourbillon périodique) ;
  chaque poisson = 252 particules (coque en méridiens, photophores, caudale
  fourchue, dorsale, anale, pectorales, sillage, yeux), queue en onde
  retardée, corps courbé et gîte dans les virages. Uniformes par lots de 16
  poissons (position + taille, cap + phase de nage, éclat + courbure +
  teinte + vitesse : 48 `vec4`). Maillage rangé « rang d'abord » : le
  préfixe tracé par le gouverneur garde chaque poisson entier, en moins dense.
- **Toucher** : à l'appui, onde de lumière et dispersion ; tant que le doigt
  reste posé, le banc tourne en anneau autour de lui ; il se reforme au
  relâcher.
- **Recherche** (`.search input[name="q"]`, écouteurs posés au démarrage
  du thème et retirés à l'arrêt) : au focus (geste de l'utilisateur ; un
  autofocus de la page est ignoré jusqu'au premier toucher ou à la
  première lettre), le banc remonte et tourne lentement en carrousel
  incliné autour de la barre, le halo du fond glisse vers elle ; chaque
  lettre lance de la barre une impulsion lumineuse (4 au plus à la fois),
  les poissons qu'atteint le front s'illuminent, frémissent et se
  tournent un instant vers elle ; à l'envoi (`submit`), les particules sont
  aspirées en spirale par la barre (0,95 s), un éclair, puis le banc
  renaît de la barre (1,7 s) — aussi au retour par « Précédent »
  (`pageshow` depuis le cache). La recherche n'est jamais retenue ni
  retardée.
- **Budget** : ≈ 23 000 particules sur ordinateur (16 128 poissons, 4 436
  raies, 2 400 neige), ≈ 18 000 sur téléphone (12 096 + 4 436 + 1 500),
  Méduses ≈ 23 700.

Banc d'essai : `tests/newtab/recif.mjs` (tous les thèmes démarrent sans
erreur, puis Récif : toucher, focus, frappe, envoi, palettes WuOS sombre et
claire à chaud, arrêt sans fuite, mouvement réduit).

## Ajouter un thème

1. Créer `assets/newtab/theme-<nom>.js` :
   - scène 3D : `NyxNT.scene3d({ id, name, hint, seed, thumb, create(S) })`,
     où `create` renvoie `{ bg, build(), update(hold), draw(), drag?, tap?, enter?, leave? }`
     et crée tout via `S.K` (programmes, tampons) — jamais `gl.create*` directement ;
   - autre moteur : `NyxNT.register({ id, name, canvas, engine: { start, stop, kick }, hint, thumb })`,
     `stop()` devant tout rendre (cf. `theme-vortex.js`).
2. `thumb(g, 96, pal)` : petit croquis Canvas-2D (dessiné une fois par palette).
3. Ajouter le nom à `SCRIPTS` (`crates/nyx-core/src/newtab_assets.rs`), à
   `NEWTAB_SCRIPTS` (`NewTabPage.kt`) et la balise `<script defer>` dans
   `newtab.html` ; les tests vérifient que les trois listes et le dossier
   concordent. Ajouter l'id à `ORDER` (`core.js`) pour sa place dans le panneau.
4. Si le thème a besoin d'un nouveau canvas, l'ajouter dans la page et à
   `FX_CANVASES` (`core.js`).

## Règles de performance

- Aucune allocation par image : tableaux typés et matrices réutilisés,
  chaînes de couleur et sprites pré-calculés au changement de palette.
- Le mouvement est dans les shaders ; le JS ne pousse que quelques uniformes.
- Calculs lourds par sommet, pas par pixel (ex. hauteurs de la Topographie).
- Densité de pixels plafonnée : 1,5 téléphone, 1,75 ordinateur.
- Palier initial selon l'appareil (`hardwareConcurrency`, `deviceMemory`,
  pixels à remplir) puis gouverneur (`NyxNT.governor`) : fenêtres de 1,5 s,
  baisse si trop lent (> 1,4 × budget), remontée après 4 fenêtres rapides ;
  un palier quitté puis repris devient un plancher (jamais d'oscillation).
  Les scènes réduisent d'abord la résolution puis le nombre de particules
  (`S.count(n)` → `drawArrays` partiel ; points rangés pour qu'un préfixe
  reste uniforme).
- Anticrénelage MSAA seulement sur ordinateur puissant.

## Vérification

Banc Playwright (Chromium + SwiftShader), téléphone 412×915 DPR 2 tactile et
ordinateur 1400×860 : chaque thème sans erreur, glisser / toucher / appui
long, tas JS stable sur 30 s, 50 changements rapides sans croissance du tas
ni des objets WebGL (compteur `create*` / `delete*`), rendu des thèmes
historiques identique au pixel près (image fixe, graine aléatoire fixée).
Captures : `img/themes-3d/` (`<thème>-nyx.jpg`, `<thème>-vanille.jpg`,
`picker-*.jpg` pour le parcours ouvrir / appliquer / valider / annuler).

Derniers résultats (SwiftShader, donc GPU logiciel) : 0 erreur sur les 13
thèmes × 2 formats, interactions comprises ; tas JS sur 30 s entre −51 et
+62 ko par thème (bruit du ramasse-miettes) ; objets WebGL vivants sur
Nébuleuse 7 → 7 → 7 après 2 × 50 changements ; tas après 8 séries de 50
changements 1,76 → 2,08 Mo, croissance qui s'éteint (≈ 15 ko par série à la
fin : caches du moteur JS). La Topographie descend au palier le plus léger
sous SwiftShader (≈ 40-45 i/s), les autres scènes restent entre 49 et 60 i/s.
