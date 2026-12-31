# Nyx pour Android

Version Android native de Nyx : application Kotlin bâtie sur la WebView
système d'Android, qui réutilise la logique Rust de `nyx-core` et le
coffre chiffré `vault` via la petite crate JNI `crates/nyx-ffi`.

**Contenu** : navigation par onglets, barre d'adresse (URL ou recherche
avec le moteur choisi), page « Nouvel onglet » Nyx avec ses ambiances,
thème sombre, splash animé, blocage publicitaire NyxGuard (EasyList +
EasyPrivacy), et le **coffre chiffré** (favoris, historique, mots de
passe, réglages) au même comportement que sur PC, et les **appareils
liés** : synchronisation chiffrée de bout en bout avec Nyx Windows sur le
même Wi-Fi (Réglages › Appareils liés ; guide : `docs/sync.md`).

**Usage quotidien** :

- **Téléchargements** : confiés au gestionnaire de téléchargements
  d'Android (dossier *Téléchargements*, notification à la fin), avec les
  cookies et l'User-Agent de la page. Le nom du fichier est assaini par
  `nyx_core::download_policy` (export JNI `sanitizeFilename`). Liens
  `blob:` / `data:` pas encore pris en charge. Android 8–9 : la permission
  de stockage est demandée au premier téléchargement.
- **Envoi de fichiers** (`<input type=file>`, sélection multiple).
- **Vidéos plein écran** : barres système masquées, paysage autorisé,
  le bouton retour quitte d'abord le plein écran.
- **Caméra, micro, position, DRM** : toujours un dialogue « *site* veut
  utiliser… » puis, si besoin, la permission Android. Seules les origines
  https sont éligibles ; l'accord DRM est mémorisé pour la session, les
  autres valent pour une seule demande.
- **Rechercher dans la page** : menu ⋮, ou appui long sur le compteur
  d'onglets.
- **Menu ⋮** (à droite du compteur d'onglets) : ajouter / retirer la page
  des favoris (étoile), nouvel onglet, rechercher, **Version
  ordinateur**, **Installer l'application…**, **Voir le code source**,
  **Console (lecture seule)**, **Favoris**, **Historique**, **Mots de
  passe**, **Réglages**.
- **Version ordinateur** : UA de bureau (`(X11; Linux x86_64)`, sans
  `Mobile`, dérivé par `NyxCore.desktopUserAgent`) + vue large. Activée par
  défaut sur **tablette** (`smallestScreenWidthDp ≥ 600`), désactivée sur
  téléphone (Réglages › Navigation). Le choix fait dans le menu ⋮ est
  retenu **par site** (500 derniers hôtes, préférences locales, jamais
  synchronisé) et s'applique aussi aux applis installées.
- **Applis web (PWA)** : « Installer l'application… » (https, ou http en
  réseau local) lit le manifeste *dans la page* (mêmes cookies, ≤ 64 Kio),
  Rust l'analyse (`nyx_core::webapp` : portée, `start_url`, couleurs,
  icône ≥ 192 px) ; l'icône est téléchargée par la page (≤ 1 Mio, type
  vérifié par magic bytes : PNG/JPEG/GIF/WebP), centrée sur la couleur de
  l'appli (icône adaptative). Dialogue : aperçu, nom modifiable, origine.
  Puis raccourci épinglé (`ShortcutManagerCompat.requestPinShortcut`) ;
  si le lanceur ne le permet pas, l'appli reste ouverte depuis **Réglages ›
  Applications installées** (Ouvrir / Désinstaller). Chaque appli
  (`WebAppActivity`) est sa propre tâche dans les Récents (nom, icône,
  couleur), plein écran sans barre d'adresse mais avec une barre fine qui
  affiche **toujours** son nom et l'**origine** chargée (signalée hors
  portée). Même processus et mêmes cookies que le navigateur : on reste
  connecté ; coffre, capture et pré-remplissage des mots de passe
  identiques aux onglets. Un lien suivi hors de la portée s'ouvre dans
  Nyx ; une redirection (connexion OAuth) reste dans l'appli. Liste locale
  (`nyx_webapps`), jamais synchronisée.
- **Code source** : instantané en lecture seule du DOM (≤ 2 Mio), numéros
  de ligne, défilement horizontal, coloration calculée par Rust
  (`NyxCore.highlightHtml`), « Copier ». **Console** : messages
  `console.*` de l'onglet (500 derniers, 4 Kio max chacun), filtres Tout /
  Erreurs / Avertissements / Infos, « Effacer ». Aucune évaluation de code.
- **Tablette** : barre d'outils et cibles tactiles agrandies
  (`values-sw600dp`), écrans de réglages en colonne centrée (720 dp max),
  paysage et multi-fenêtre (`resizeableActivity`), aucune orientation
  imposée.

## Coffre chiffré

Comme sur PC, tout est dans une base **SQLCipher** (AES-256),
`filesDir/vault.db`, privée à l'application (`allowBackup="false"` ; la
clé Keystore ne quitte jamais l'appareil). Seule l'origine de la clé
change :

- **Clé d'appareil (par défaut)** : 32 octets aléatoires, enveloppés par
  une clé AES-256-GCM du **Keystore Android** (alias `nyx_vault_wrap`,
  non exportable, sans authentification) dans `filesDir/vault.key.enc`.
  Le coffre s'ouvre sans rien demander.
- **Mot de passe principal (optionnel)** : demandé à chaque lancement,
  aucun fichier de clé. Au premier lancement, une carte de bienvenue
  propose « **Plus tard** » (défaut : clé d'appareil) ou « **Définir un
  mot de passe principal** ». Ensuite : **Réglages → Mot de passe
  principal** (définir / changer / retirer).
- **Ordre sûr** (identique à `vault::keymode`) : chaque changement de clé
  est vérifié en rouvrant le coffre ; en cas d'échec la clé précédente est
  restaurée. Le fichier de clé n'est supprimé qu'*après* un rechiffrement
  vérifié, et il est écrit puis relu *avant* de rechiffrer vers une clé
  d'appareil. Un fichier de clé illisible n'efface rien : Nyx demande
  alors le mot de passe principal.
- Les octets de clé traversent JNI en `ByteArray`, effacés des deux côtés
  après usage.

Fonctions du coffre :

- **Mots de passe** : après une connexion sur un site **https**, Nyx
  propose « Enregistrer le mot de passe de … pour *site* ? » (Oui / Non).
  Le script de capture est celui du PC (`assets/password_capture.js`) ;
  il parle à Nyx par `WebViewCompat.addWebMessageListener` (cadres https
  seulement) et Rust revalide l'origine de l'émetteur contre l'hôte de la
  page principale. Désactivable dans les réglages.
- **Pré-remplissage** : https, hôte exact, cadre principal, un seul
  compte enregistré — même politique que Windows
  (`nyx_core::vault_autofill::fill_script`).
- **Écran Mots de passe** : masqués par défaut ; « Afficher » et
  « Copier » demandent le verrouillage de l'appareil (biométrie ou code,
  `androidx.biometric`) s'il est configuré.
- **Historique** : navigations principales http(s), recherche, « Tout
  effacer ». **Favoris** : liste, suppression.
- **Réglages** : moteur de recherche (DuckDuckGo, Brave, Ecosia), page
  d'accueil des nouveaux onglets, bloqueur on/off, enregistrement des
  mots de passe on/off — stockés dans le coffre au même format que le PC.
- **Appareils liés** : nom du téléphone, appareils du profil (Retirer),
  « Associer à un ordinateur » (scan du QR affiché par Nyx Windows —
  lecteur ZXing embarqué, sans Google Play Services — ou « Saisir le
  code »), comparaison du code à 6 chiffres, « Synchroniser maintenant ».
  Synchronisation automatique à l'ouverture et au retour dans l'app quand
  le téléphone est sur Wi-Fi ; aucun service en arrière-plan.

Android n'a pas encore de navigation privée : quand elle arrivera, ni
historique, ni capture, ni pré-remplissage (déjà prévu côté Rust).

### Importer les mots de passe de Chrome ou Brave

Android interdit à une appli de lire les mots de passe d'une autre (bac à
sable + chiffrement) : on passe par l'export CSV du navigateur.

1. Réglages › **Importer des mots de passe (Chrome, Brave)** : l'écran
   rappelle les 3 étapes et propose **Ouvrir Chrome** / **Ouvrir Brave**
   (seulement s'ils sont installés).
2. Dans le navigateur : ⋮ › Gestionnaire de mots de passe › Paramètres ›
   **Exporter les mots de passe** › **Partager** › **Nyx**. Un fichier déjà
   enregistré (Téléchargements…) se choisit avec **Choisir le fichier…**.
3. Nyx confirme, demande le mot de passe principal si le coffre est
   verrouillé, puis importe par lots de 50 (barre de progression,
   **Annuler** entre deux lots, l'écran survit à la rotation).
4. Résumé : importés, déjà présents, conflits (même site + identifiant
   avec un autre mot de passe : **l'existant est conservé**), ignorés
   (entrées d'applis `android://`, lignes incomplètes). Ré-importer le même
   fichier ne crée aucun doublon.
5. **Supprimez le fichier exporté** : il contient tous les mots de passe
   en clair. Nyx le supprime lui-même quand le fichier vient du sélecteur
   (et que son emplacement le permet) ; sinon l'écran explique comment le
   faire depuis l'appli Fichiers.

Sécurité : seule `PasswordImportActivity` est exportée en plus du
navigateur, uniquement pour recevoir un CSV (`ACTION_SEND` / `ACTION_VIEW`).
Uri `content://` seulement (jamais `file://` ni un fournisseur de Nyx),
10 Mo au plus, lue en mémoire via le ContentResolver (jamais copiée sur le
stockage), tampons effacés après l'analyse ; rien n'est importé sans
confirmation. Logique commune avec Windows : `nyx_core::import::password_import`
(analyse, lots, dédoublonnage) et `Vault::import_passwords` (un lot = une
transaction).

## Suivre WuOS

Nyx peut prendre le thème du lanceur WuOS (`app.wuos`), selon le contrat
v1 décrit dans `docs/wuos-contrat.md`. Réglages → Apparence → « Suivre le
thème de WuOS » : activé par défaut quand WuOS est installé, grisé (et
expliqué) sinon. Coupé, Nyx garde exactement son propre thème.

- **Lecture** (`WuLook`) : `content://app.wuos.look/look`, hors du thread
  UI, au lancement, à chaque retour au premier plan et sur `notifyChange`
  (un `ContentObserver` unique, au niveau de l'application). La dernière
  palette valide est gardée pour le démarrage suivant.
- **Sécurité** : l'autorité `app.wuos.look` n'est interrogée que si elle
  est servie par le paquet `app.wuos` (`resolveContentProvider`) ;
  `version` ≠ 1 ou une couleur manquante → thème Nyx. Polices copiées
  dans `cache/wuos/` (5 Mo au plus, signature TTF/OTF/TTC vérifiée,
  chargement protégé) ; au moindre échec, polices système.
- **Interface** (`NyxTheme`, seul fournisseur de couleurs) : `bg` → fonds,
  `elev1` → barres, `surface` → cartes, menus, feuilles et dialogues,
  `line` → bordures, `text` / `text2` / `muted` → textes, `accent` →
  progression, onglet actif, boutons, interrupteurs, liens, `accent2` →
  accents secondaires, `onAccent`, `danger` → erreurs ; icônes des barres
  système claires ou sombres selon `light`. La fenêtre principale est
  re-teinte sans perdre ses onglets ; Réglages et Bibliothèque sont
  recréés ; Appareils liés et Code source prennent le nouveau thème à la
  prochaine ouverture.
- **Nouvel onglet** : jetons `--nyx-*` calculés en Rust
  (`nyx_core::theme::render_tokens`, réutilisable par le desktop), polices
  WuOS servies à `/wuos/font-text` et `/wuos/font-digits` à cette seule
  page (CSP `font-src 'self'`).
- **Pages web** : jamais recolorées ; seul `prefers-color-scheme` suit
  `light` (thème clair ou sombre de la WebView). Un changement clair ↔
  sombre vaut pour les onglets ouverts ensuite.
- **Mises à jour** : le programme signé de Nyx reste la voie principale
  (manifeste Ed25519, SHA-256, certificat). « Via WuOS »
  (`app.wuos.action.UPDATE_APP`) n'est proposé qu'en secours, quand
  l'installation d'applis inconnues est refusée à Nyx.

## Miniature automatique des vidéos

Comme l'app YouTube : une vidéo joue, bouton d'accueil → elle continue
dans une miniature (Picture-in-Picture), dans le navigateur comme dans les
applis web installées. Réglages → Navigation → « Miniature automatique des
vidéos » (activé par défaut).

- **Détection** (`VideoPip`) : script injecté au début de chaque document,
  dans tous les cadres (`addDocumentStartJavaScript`), qui écoute `play`,
  `pause`, `ended`, `volumechange` en phase de capture. Seule compte une
  vidéo vraiment regardée : en lecture, son audible, `readyState >= 2`,
  au moins 200 × 112 px affichés (une pub muette ne déclenche rien). Il
  prévient Nyx par `addWebMessageListener` (objet `nyx_pip`, aucun objet
  Java exposé comme avec `addJavascriptInterface`) ; seuls les messages de
  l'onglet courant pilotent la miniature.
- **Entrée** : Android 12+ `setPictureInPictureParams` (`setAutoEnterEnabled`
  armé seulement pendant une vidéo, format borné à 1:2.39 – 2.39:1) ;
  avant, `onUserLeaveHint` → `enterPictureInPictureMode`. Jamais sur la page
  Nouvel onglet, ni pendant un plein écran vidéo, ni réglage coupé.
- **Dans la miniature** : barres de Nyx masquées, la vidéo occupe tout le
  cadre (style injecté, rendu à la sortie) ; la WebView n'est pas mise en
  pause. Fermer la miniature met la vidéo en pause.

## Lecteur Nyx

Une vidéo de la page lue dans le lecteur de Nyx : la vidéo seule, sans la
pub ni les faux boutons posés sur le lecteur du site. Réglages ›
Navigation › « Lecteur Nyx » (activé par défaut).

- **Détection** (`LecteurNyx.observe`, appelé par `shouldInterceptRequest`
  après NyxGuard) : chemins en `.m3u8`, `.mpd`, `.mp4` / `.m4v`, `.webm`
  vus par l'onglet, 8 au plus (`FluxList`), avec la page en Referer. Liste
  vidée à chaque document principal, jamais en navigation privée. Aucune
  requête en plus, aucun travail sur le thread UI (un seul `post`
  coalescé quand la liste change). Un manifeste HLS principal l'emporte
  sur ses sous-listes (même dossier ou plus bas) ; les plages d'un même
  fichier ne comptent qu'une fois. `.mp4` / `.webm` : écartés s'ils
  viennent d'une régie connue de NyxGuard ou durent moins de 30 s
  (durée lue par la sonde) ; sinon un seul gardé, le plus long (le
  `Content-Length` n'est pas visible depuis `shouldInterceptRequest`, et
  aucune requête n'est ajoutée pour le lire).
- **Pastille** « ▶ Lecteur Nyx N » en bas à droite de la page (au-dessus
  de la barre quand elle est en bas), 1,2 s après le premier flux
  lisible. Au toucher, une sonde lit les `<video>` du document : DRM
  (`mediaKeys`) → rien. Jamais de pastille sur YouTube ni les plateformes
  à DRM (Netflix, Disney+, Prime Video, Canal+, Max…, `FluxRules.DRM_HOSTS`),
  ni quand la page demande une licence Widevine / PlayReady / FairPlay.
  Glisser vers la droite : rangée pour ce site (200 sites au plus,
  préférences locales ; « Annuler », et Réglages pour tout rétablir).
- **Choix** : plusieurs vidéos → feuille avec titre, durée et qualité
  quand elles sont connues (sinon le type), « Lisible » ou « Sur le
  site » (lien signé expiré, lecture déjà refusée).
- **Lecteur** (`LecteurActivity`, AndroidX Media3 ExoPlayer 1.5.1) :
  plein écran noir aux couleurs de Nyx ; lecture / pause, −10 / +10 s
  (boutons ou double toucher à gauche / à droite), progression, vitesse
  0,5× à 2×, qualité (pistes vidéo), sous-titres s'il y en a, plein écran
  paysage ; commandes masquées après 3 s de lecture. Petite fenêtre : bouton
  ou automatique en quittant l'appli pendant la lecture (Android 12+
  `setAutoEnterEnabled`, avant `onUserLeaveHint`), commandes lecture /
  pause par la session média. Pas de lecture écran éteint (elle
  demanderait un service de premier plan).
- **Réseau** : User-Agent de la WebView et Referer = la page, **jamais de
  cookies** ; pas de redirection https → http ; rien sur le disque
  (aucun cache de fichiers, tampon mémoire borné : 40 s / 32 Mo).
- **Page** : ses vidéos sont mises en pause à l'ouverture (document +
  vidéo d'une iframe via `VideoPip`), la WebView est en pause pendant la
  lecture ; Retour ramène à la page au même endroit, sans relancer sa
  vidéo.
- **Échec** (401 / 403, lien expiré, format non pris en charge, DRM) : le
  lecteur se ferme, bulle Nyx « Cette vidéo se lit seulement sur le
  site », détails techniques repliés (code HTTP, format, erreur du
  lecteur).
- **Cycle de vie** : lecteur créé en `onStart`, libéré en `onStop` (un
  seul `release()`, écouteur retiré, session média libérée) ; la petite
  fenêtre ne stoppe pas l'écran, la fermer termine le lecteur.
  `configChanges` : rotation et petite fenêtre ne recréent rien. Écran
  gardé allumé seulement pendant la lecture.
- **Tests JVM** : `android/app/src/test` (`./gradlew testDebugUnitTest`) —
  tri et filtrage des flux, manifeste principal, sites masqués, liste DRM.

## Installer l'APK sur son téléphone

1. Sur GitHub, ouvrir l'onglet **Actions** du dépôt, puis le workflow
   **Android**.
2. Choisir la dernière exécution réussie (coche verte) sur `develop`.
   Pour en lancer une à la main : bouton **Run workflow**.
3. En bas de la page, section **Artifacts**, télécharger
   **`nyx-android-debug`** (une archive `.zip`, il faut être connecté
   à GitHub).
4. Décompresser l'archive : elle contient `app-debug.apk`. Transférer ce
   fichier sur le téléphone (câble USB, Google Drive, e-mail…), ou
   télécharger l'artefact directement depuis le navigateur du téléphone.
5. Sur le téléphone, ouvrir `app-debug.apk` depuis l'application
   **Fichiers**. Android demande d'autoriser l'installation :
   **Paramètres → Applications → Accès spécial → Installer des applications
   inconnues**, puis activer l'application depuis laquelle l'APK est ouvert
   (Fichiers, Chrome, Drive…).
6. Valider l'installation. Nyx apparaît dans le tiroir d'applications.
   Play Protect peut afficher un avertissement (application non publiée sur
   le Play Store) : choisir **Installer quand même**.

**Mises à jour intégrées** (APK signé par la clé permanente) : au
démarrage ou au retour dans l'appli, au plus une fois par 24 h
(Paramètres › **À propos** › « Vérifier les mises à jour »), Nyx lit le
manifeste signé (Ed25519, clé publique compilée), propose « Mettre à
jour », télécharge l'APK, vérifie son SHA-256 **et** que son certificat de
signature est celui de l'appli installée, puis l'installe via
`PackageInstaller` (Android demande d'autoriser Nyx à installer des
applications, puis une confirmation). Détails et modèle de menace :
`docs/updates.md`.

Pour mettre à jour à la main : installer le nouvel APK par-dessus l'ancien. L'APK
de debug est signé avec la clé de debug du runner CI ; si la clé change
(nouveau runner sans cache), Android refuse la mise à jour : désinstaller
Nyx puis réinstaller.

Appareils compatibles : Android 8.0 (API 26) ou plus récent, en
**arm64-v8a** (quasiment tous les téléphones actuels) ou **x86_64**
(émulateur).

## Comment le build fonctionne

Le SDK et le NDK Android ne sont pas nécessaires en local : l'APK est
produit par GitHub Actions (`.github/workflows/android.yml`), déclenché
par chaque push sur `develop` qui touche `android/`, `crates/nyx-core/`,
`crates/nyx-ffi/`, `crates/vault/` (ou le workflow lui-même), ou à la main.

1. **Rust → `libnyx_ffi.so`** : `cargo-ndk` compile la crate `nyx-ffi`
   pour `arm64-v8a` et `x86_64` (API 26) avec le NDK préinstallé du
   runner, et dépose les bibliothèques dans
   `android/app/src/main/jniLibs/` (non versionné). SQLCipher et OpenSSL
   sont compilés depuis les sources et liés dans la même bibliothèque
   (feature rusqlite `bundled-sqlcipher-vendored-openssl`, comme sous
   Windows) : Perl (présent sur le runner) pour le `Configure` d'OpenSSL,
   et la chaîne LLVM du NDK dans le `PATH`.
2. **Kotlin → APK** : `./gradlew assembleDebug` (wrapper Gradle 8.9,
   Android Gradle Plugin 8.7, Kotlin 2.0, JDK 17).
3. L'APK est publié comme artefact `nyx-android-debug` (30 jours).

### Architecture

| Couche | Rôle |
|---|---|
| `crates/nyx-core` | Logique pure partagée avec le desktop : résolution de la barre d'adresse, règles NyxGuard, moteur EasyList (`adfilter`), palette des pages (`theme`). |
| `crates/vault` | Coffre SQLCipher partagé avec le PC (schéma, clés, rechiffrement). |
| `crates/nyx-sync` | Appairage QR (Noise XXpsk3) et synchronisation LAN (Noise KK, mDNS) partagés avec le PC. |
| `crates/nyx-ffi` | Pont JNI mince (`io.nyx.browser.NyxCore`, `io.nyx.browser.NyxVault`, `io.nyx.browser.NyxSync`) : helpers purs testés sur l'hôte (`vault_api`, `sync_api`, `webapp_api`) + marshalling. État global en `OnceLock` / `Mutex`, sûr entre threads ; listes en JSON. |
| `android/app` | Interface Kotlin : `MainActivity` (onglets, barre, menu, retour, recherche), `WebViewSetup` (WebView communes aux onglets et aux applis : sécurité, NyxGuard, téléchargements, fichiers, plein écran, permissions, console), `DesktopMode` (Version ordinateur), `WebAppInstaller` + `WebAppStore` + `WebAppActivity` (applis web), `SourceActivity` + `PageTools` (code source, console), `NewTabPage` (page servie par `WebViewAssetLoader` sur `https://appassets.androidplatform.net/`), `NyxApp` (chargement des listes en arrière-plan), `WuLook` + `NyxTheme` (« Suivre WuOS », palette de l'interface), `VideoPip` (miniature des vidéos), `LecteurNyx` + `LecteurFlux` + `LecteurActivity` (Lecteur Nyx, Media3), `VaultRepo` + `KeyStoreWrap` (coffre, clé d'appareil), `VaultDialogs` (bienvenue, déverrouillage, mot de passe principal), `PasswordCapture` (capture, pré-remplissage), `LibraryActivity` (Favoris / Historique / Mots de passe), `SettingsActivity`, `NyxSync` + `SyncRepo` + `DevicesActivity` (appareils liés). |

Les fichiers `assets/newtab.html`, `assets/password_capture.js` et
`assets/filterlists/*.txt.gz` du dépôt
sont empaquetés directement comme assets Android (pas de copie) : desktop
et mobile partagent la même source.

### Sécurité de la WebView

- JavaScript et DOM storage activés ; accès fichiers et content providers
  **désactivés** ; contenu mixte **interdit** ; Safe Browsing par défaut ;
  cookies tiers refusés ; pas de fenêtres multiples.
- Une page ne peut jamais naviguer vers `file:`, `content:` ou
  `javascript:`. Les liens `intent:`, `market:`, `tel:`, `mailto:` sont
  confiés à Android après assainissement de l'intent.
- Les sous-ressources (scripts, images, iframes…) sont filtrées par
  NyxGuard ; le document principal n'est jamais bloqué.
- Permissions de site : aucune accordée automatiquement ; refus d'office
  pour les origines non https et la page Nouvel onglet. Toute demande en
  attente (permission, sélecteur de fichiers, plein écran) est soldée à la
  fermeture de l'onglet.

### Compiler en local (optionnel)

Avec Android Studio ou un SDK + NDK installés :

```sh
cargo install cargo-ndk --version 3.5.4 --locked
rustup target add aarch64-linux-android x86_64-linux-android
cargo ndk -t arm64-v8a -t x86_64 --platform 26 \
    -o android/app/src/main/jniLibs build --release -p nyx-ffi
cd android && ./gradlew assembleDebug
# APK : android/app/build/outputs/apk/debug/app-debug.apk
```
