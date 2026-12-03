# Nyx natif Windows (WebView2) — phase 2 : le coffre

`crates/nyx-win` : Nyx sans WSL, sur le moteur **WebView2** (Chromium/Edge)
déjà présent sur Windows 10/11. Plus léger que la capsule (pas de VM),
décodage vidéo GPU, SmartScreen + Mark-of-the-Web sur les téléchargements,
moteur mis à jour par Microsoft. DRM : celui fourni par le runtime WebView2
(PlayReady) — Netflix & co. sont à vérifier sur ta machine.

Même philosophie qu'Android : coquille mince, **toute la politique dans
`nyx-core`** (navigation, barre d'adresse, blocage pub/traqueurs, noms de
téléchargement, pré-remplissage, palette) et **le même coffre `vault`**
(SQLCipher) que le Nyx Linux.

## Lancer depuis Git Bash

Prérequis :

- Rust **MSVC** (`rustup default stable-x86_64-pc-windows-msvc`) + Visual
  Studio Build Tools, charge « Développement Desktop en C++ » ;
- **Strawberry Perl** (`winget install StrawberryPerl.StrawberryPerl`) : le
  coffre compile SQLCipher et OpenSSL depuis les sources (aucune DLL à
  livrer). Le Perl de Git Bash ne convient pas au `Configure` d'OpenSSL ;
- le runtime WebView2 (préinstallé sur Windows 10/11).

```bash
export OPENSSL_SRC_PERL='C:\Strawberry\perl\bin\perl.exe'
export OPENSSL_RUST_USE_NASM=0   # OpenSSL sans assembleur : pas besoin de NASM
cargo run --release -p nyx-win
```

Le premier build est long (OpenSSL), les suivants sont incrémentaux.

Installation + raccourci Bureau « Nyx » (remplace celui de la capsule) :

```bash
powershell -ExecutionPolicy Bypass -File windows/nyx-native.ps1
```

Sans compiler : onglet **Actions → Windows** du dépôt, artefact
`nyx-windows` → `Nyx.exe` (la CI règle Perl / NASM toute seule).

## Le coffre

- **Emplacement** : `%APPDATA%\Nyx\vault.db` (chiffré AES-256 par
  SQLCipher). Le profil WebView2 (cookies, cache) reste dans
  `%LOCALAPPDATA%\Nyx\WebView2`.
- Le coffre est **toujours chiffré**. Seule l'origine de la clé change :
  - **Clé d'appareil (défaut)** : 32 octets aléatoires (CSPRNG de l'OS),
    clé brute SQLCipher, rangés dans `%APPDATA%\Nyx\vault.key` scellés
    par **DPAPI** (`CryptProtectData`, utilisateur courant). Nyx s'ouvre
    sans rien demander, comme Chrome/Firefox.
  - **Mot de passe principal (optionnel)** : demandé à chaque lancement,
    aucun `vault.key`. Irrécupérable si oublié.
- **Premier lancement** : carte « Bienvenue dans Nyx ». **Plus tard**
  (bouton principal) crée le coffre avec une clé d'appareil ; **Définir un
  mot de passe principal** révèle mot de passe + confirmation (8 caractères
  minimum). L'import de la capsule reste proposé sur cet écran.
- **Lancements suivants** : `vault.key` présent → ouverture silencieuse.
  S'il est illisible (autre compte Windows, fichier corrompu, profil copié
  sur une autre machine) → écran « Coffre Nyx verrouillé » avec
  explication ; rien n'est supprimé. Sans `vault.key` (coffres créés
  avant cette version) → mot de passe principal, comme avant.
- **Paramètres → Mot de passe principal** : *Définir…* (le coffre est
  rechiffré, `vault.key` n'est supprimé qu'après réouverture vérifiée),
  *Changer…* (ancien + nouveau), *Retirer* (mot de passe actuel ; la
  nouvelle clé d'appareil est écrite et relue AVANT le rechiffrement ;
  tout échec restaure l'état précédent). Sans mot de passe principal, la
  section affiche « Protection : session Windows ».
- Les mots de passe n'entrent que par le chrome Nyx (origine interne
  `nyxui.localhost`, IPC validé, commandes acceptées seulement quand le
  panneau correspondant est ouvert, lui-même ouvert par l'action interne
  `nyx://master/…` d'une page interne) : jamais dans une URL, jamais
  journalisés, champs vidés dès l'envoi, copie Rust effacée après usage.

#### Compromis de sécurité

Sans mot de passe principal, toute personne (ou tout programme) qui agit
**dans ta session Windows ouverte** peut desceller `vault.key` et lire les
mots de passe enregistrés — exactement comme Chrome. Le coffre reste
protégé contre le vol du disque ou d'un fichier isolé, et contre les autres
comptes Windows. Le mot de passe principal ajoute une protection contre un
accès à la session ouverte, au prix d'un oubli irrécupérable.

### Reprendre les données de la capsule Nyx (Linux)

Si la capsule WSL existe, Nyx la détecte via
`\\wsl.localhost\NyxCapsule\home\nyx\.local\share\nyx\vault.db`
(ou `\\wsl$\…`) :

- **à la création** du coffre : case « Importer depuis la capsule Nyx
  (Linux) » + passphrase de la capsule, indépendante du mode choisi pour
  Windows (vide = clé d'appareil de la capsule, `vault.key` à côté de son
  coffre, si elle n'a pas de mot de passe principal) ;
- **plus tard** : *Paramètres → Importer la capsule*.

Mots de passe, favoris, historique et réglages sont recopiés **sans
doublon** (un identifiant déjà présent est conservé, les réglages Windows
ne sont jamais écrasés). Le coffre de la capsule n'est **jamais modifié** :
Nyx en lit une copie temporaire, supprimée ensuite.

Capsule « injoignable » = WSL arrêté. Démarre-la dans un terminal puis
clique **Réessayer** :

```bash
wsl -d NyxCapsule -e true
```

### Importer les mots de passe de Chrome ou Brave

Chrome et Brave chiffrent leurs mots de passe avec une clé liée à
l'application : Nyx ne les lit pas directement, on passe par leur export.

1. Dans Chrome : `chrome://password-manager/settings` (Brave :
   `brave://password-manager/settings`) › **Exporter les mots de passe** ›
   enregistrer le fichier CSV.
2. Nyx : Paramètres › Importer › **Mots de passe (fichier CSV de Chrome ou
   Brave)** › **Choisir le fichier…** (sélecteur Windows natif).
3. Import par lots de 50 avec barre de progression ; **Annuler** s'arrête
   entre deux lots (ce qui est déjà ajouté reste). Fermer le panneau
   n'interrompt pas l'import.
4. Résumé : importés, déjà présents, conflits (même site + identifiant avec
   un autre mot de passe : **l'existant est conservé**, sites listés),
   ignorés (entrées `android://`, lignes incomplètes). Ré-importer le même
   fichier ne crée aucun doublon.
5. **Supprimer le fichier** (après confirmation, suppression définitive,
   sans Corbeille) : fortement recommandé, il contient les mots de passe en
   clair.

Le fichier (10 Mo au plus) est lu en mémoire puis effacé après l'analyse ;
il n'est jamais copié. Même code qu'Android : `nyx_core::import::password_import`
et `Vault::import_passwords` (un lot = une transaction).

## Appareils liés (synchronisation PC ↔ téléphone, réseau local)

Paramètres › **Appareils liés** : nom de ce PC, liste des appareils
(« Retirer », avec confirmation), **Ajouter un téléphone**, **Synchroniser
maintenant** et l'état de la dernière synchronisation. Mots de passe,
favoris, historique et réglages sont chiffrés de bout en bout (Noise), sans
compte ni serveur ; détails et modèle de menace : `docs/sync.md`.

- **Ajouter un téléphone** : un QR s'affiche (valable 5 minutes, à usage
  unique). Sur Android : Paramètres › Appareils liés › « Associer à un
  ordinateur » → scanner (ou « Saisir le code » : coller la chaîne
  `nyxpair:v1:…` affichée sous le QR). Les deux écrans montrent alors un
  code à 6 chiffres : s'ils sont identiques, « Les codes correspondent ».
- Dès le déverrouillage du coffre, un service tourne en arrière-plan (thread
  dédié, sa propre connexion au coffre, même clé — jamais écrite) : écoute
  TCP sur le port **47420** (ou le suivant libre jusqu'à 47429), annonce
  mDNS `_nyx-sync._tcp`, synchronisation avec les autres appareils trouvés
  toutes les 5 minutes et à la demande. Le téléphone se synchronise vers le
  PC à son ouverture quand il est sur le même Wi-Fi.

### Pare-feu Windows

La première fois que Nyx ouvre ce port, **Windows affiche « Le pare-feu
Windows Defender a bloqué certaines fonctionnalités de cette
application »**. Coche **Réseaux privés** (domicile, travail) et clique
« Autoriser l'accès ». Ne coche pas « Réseaux publics » (Wi-Fi d'hôtel, de
gare…) : la synchronisation n'y a rien à faire.

Si la fenêtre a été refusée ou fermée, le téléphone ne trouve pas le PC
(« Aucun appareil lié trouvé sur le réseau local ») : Paramètres Windows ›
Confidentialité et sécurité › Sécurité Windows › Pare-feu et protection du
réseau › **Autoriser une application via le pare-feu** › Modifier les
paramètres → cocher `nyx-win` (ou `Nyx`) dans la colonne **Privé**. Vérifie
aussi que le réseau Wi-Fi du PC est en profil **Privé** (Paramètres › Réseau
et Internet › Wi-Fi › propriétés du réseau). Les routeurs avec « isolation
des clients » (Wi-Fi invité) empêchent les appareils de se voir.

## Ce que fait Nyx Windows

- Onglets (Ctrl+T, Ctrl+W, Ctrl+Tab, Ctrl+L/F6), précédent/suivant,
  recharger/arrêter, accueil = page d'accueil des réglages.
- Chaque navigation passe par `nyx_core::security::decide` ; `file://` est
  refusé depuis le web ; les actions internes (`nyx://apply`, `nyx://move`,
  `nyx://history/clear`, imports, `nyx://devices/…`) ne sont acceptées **que depuis une page
  interne** (canal natif dont WebView2 certifie l'émetteur, ou lien direct
  non issu d'une redirection).
- **Mots de passe** : à la connexion sur un site, barre « Enregistrer le mot
  de passe de … ? Oui / Non » (ou « Mettre à jour »). Même script de
  capture que le Linux (`assets/password_capture.js`) ; l'hôte annoncé doit
  être celui de la page principale de l'onglet. Désactivable dans les
  réglages.
- **Pré-remplissage** : décidé par `nyx_core::vault_autofill` — https,
  hôte exact, cadre principal, un seul compte enregistré pour le site,
  formulaire qui ne part pas vers une autre origine. Jamais en navigation
  privée.
- **Historique** : pages http(s) chargées (titre mis à jour ensuite), rien
  en navigation privée. `nyx://history`, « Tout effacer ».
- **Favoris** : étoile ☆/★ dans la barre, `nyx://bookmarks` (dossiers,
  glisser-déposer).
- **Paramètres** `nyx://settings` : moteur de recherche, page d'accueil,
  NyxGuard, connexions tierces, enregistrement des mots de passe,
  navigation privée ; **Importer depuis Chrome** (favoris + historique d'un
  profil de `%LOCALAPPDATA%\Google\Chrome\User Data`, Chrome fermé pour
  l'historique) et **Importer la capsule**. Réglages stockés dans le coffre
  (`app_settings`, même format que le Linux).
- Popups (`target=_blank`, `window.open`) → nouvel onglet, jamais de fenêtre.
- Blocage des sous-ressources : NyxGuard dès le démarrage, puis
  EasyList + EasyPrivacy (chargées en arrière-plan) ; prévention du pistage
  WebView2 en mode Strict.
- Téléchargements natifs WebView2, nom assaini par `download_policy`.
- Permissions (caméra, micro, position, notifications) : jamais accordées
  automatiquement, invite native WebView2.
- **Menu ⋮** (à droite de la barre ; clavier : Entrée/↓ pour ouvrir,
  ↑/↓/Début/Fin, Échap ou clic à côté pour fermer) :
  - **Voir le code source** : instantané du DOM de l'onglet
    (`outerHTML`, 2 Mo max) ouvert dans un nouvel onglet
    `nyx://source?tab=<n>` — lecture seule, numéros de ligne, coloration
    (balises, attributs, chaînes, commentaires), « Copier ». Le code de la
    page est échappé, jamais interprété ; la seule ligne de script autorisée
    (CSP par empreinte) est celle du bouton Copier.
  - **Console (lecture seule)** : `nyx://console?tab=<n>` liste les 500
    derniers messages de l'onglet (`console.*`, exceptions, journal du
    navigateur ; 4 Ko max par message), filtres Tout / Erreurs /
    Avertissements / Infos, rafraîchie toutes les 2 s, « Effacer » (vide
    seulement le tampon de Nyx). Captés nativement par le protocole
    DevTools de WebView2 (`Runtime.enable`, `Log.enable`) : aucune saisie,
    aucune évaluation, et les DevTools restent désactivés.
  - **Zoom − / 100 % / +** (paliers de Chromium, Ctrl+molette toujours
    disponible) et **Paramètres**.

## Mises à jour intégrées

Après déverrouillage du coffre, au plus une fois par 24 h (Paramètres ›
**À propos** › « Vérifier les mises à jour », actif par défaut), Nyx lit
`latest.json` sur la page de téléchargement et vérifie sa **signature
Ed25519** avec la clé publique compilée (`assets/update-pubkey.txt`).
Nouvelle version → bandeau « Nyx vX est disponible — Mettre à jour / Plus
tard » (aussi dans le menu ⋮). Le fichier est téléchargé dans
`%LOCALAPPDATA%\Nyx\update\`, son SHA-256 vérifié, puis « Redémarrer pour
mettre à jour » remplace l'exe (l'ancien devient `Nyx.old.exe`, effacé au
lancement suivant). Dossier non modifiable (Program Files) → explication +
page de téléchargement. Sans clé compilée : désactivé, aucun appel réseau.
Modèle de menace, création et rotation de la clé : `docs/updates.md`.

## Hors périmètre (pour l'instant)

- Mots de passe Chrome (chiffrés DPAPI) : non importés ; passer par
  l'export CSV de Chrome côté Linux, puis importer la capsule.
- Gestion des mots de passe enregistrés (liste / suppression) dans l'UI.
- Modes Banking / Shadow, mode sombre des sites, refus automatique des
  bannières cookies (réglages conservés tels quels dans le coffre).
- `window.open` avec `opener` (certaines connexions OAuth en popup).
