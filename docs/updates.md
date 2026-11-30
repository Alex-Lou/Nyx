# Mises à jour intégrées (Windows + Android)

Nyx se met à jour sans magasin d'applications : l'appli lit un manifeste
publié avec chaque version, vérifie sa **signature Ed25519**, télécharge le
fichier, vérifie son **empreinte SHA-256**, puis l'installe (Android) ou
remplace l'exécutable (Windows).

Code : `crates/nyx-update` (toute la logique de confiance, pure, testée),
`crates/nyx-win/src/update.rs` + `app/update.rs` (Windows),
`android/.../UpdateChecker.kt` + `crates/nyx-ffi/src/update_api.rs`
(Android), étape « Manifeste de mise à jour signé » de
`.github/workflows/release.yml`.

## Modèle de menace

L'attaquant peut contrôler **le réseau** (Wi-Fi public, proxy, DNS), **le
contenu de GitHub Pages** (`alex-lou.github.io/nyx-releases`) et même **les
fichiers d'une Release** (jeton `RELEASES_TOKEN` volé, compte compromis).
Il ne doit jamais pouvoir faire exécuter son code.

**Seule ancre de confiance** : la clé privée Ed25519 de signature des mises
à jour. Elle n'existe qu'à deux endroits : le secret GitHub
`UPDATE_SIGNING_KEY` du dépôt Nyx (privé) et ta sauvegarde hors ligne. Sa
clé publique est compilée dans les applis (`assets/update-pubkey.txt`).

| Attaque | Parade |
|---|---|
| Manifeste modifié / fabriqué | Signature Ed25519 vérifiée sur les octets exacts (`verify_strict`) **avant** toute lecture du JSON. |
| Fichier (exe/APK) remplacé dans la Release | SHA-256 + taille exacte du manifeste signé ; fichier rejeté sinon. Android : certificat de signature de l'APK identique à celui de l'app installée (défense supplémentaire). |
| Ancien manifeste signé rejoué (retour à une version vulnérable) | Version strictement supérieure exigée (`is_newer`) ; Android refuse en plus tout versionCode inférieur. |
| URL de téléchargement détournée | URL figée à `https://github.com/Alex-Lou/nyx-releases/releases/download/<même tag>/<nom simple>` ; HTTPS seul. |
| Réponses géantes (déni de service) | Manifeste ≤ 16 Kio, signature ≤ 1 Kio, notes ≤ 2 Kio, fichier ≤ 300 Mo et jamais plus que la taille annoncée. |
| Fichier modifié sur le disque entre vérification et exécution | Windows : la copie posée à côté de l'exe est **revérifiée** juste avant l'échange. Android : APK dans le cache privé, octets re-hachés pendant l'écriture dans la session `PackageInstaller`. |
| Page web qui déclenche une mise à jour | Actions `nyx://update/…` acceptées seulement depuis les pages internes (Windows) ; Android : boutons natifs seulement. |

Limites assumées :

- **Gel** : un attaquant réseau peut bloquer ou servir un ancien manifeste
  valide ; Nyx ne voit alors pas la nouvelle version (aucune exécution de
  code possible). La page de téléchargement reste le recours.
- TLS (rustls / HttpURLConnection) n'est qu'une défense en profondeur : la
  sécurité ne repose pas dessus.
- Sans clé publique compilée (fichier vide, comme livré initialement), le
  module est **désactivé** : aucun appel réseau, section « À propos »
  qui renvoie vers la page de téléchargement.
- La première version qui contient la clé doit être installée **à la main**
  (les versions précédentes ne savent pas se mettre à jour).

## Format publié

À chaque Release (si le secret existe), la CI publie à la racine du site
**et** en fichiers de la Release :

- `latest.json` :
  `{"schema":1,"version":"v0.3.3","version_code":303,"published_at":"…",`
  `"notes":"…","android":{"url","sha256","size"},"windows":{"url","sha256","size"}}`
- `latest.json.sig` : base64 de la signature Ed25519 des octets exacts de
  `latest.json` (`openssl pkeyutl -sign -rawin`).

La CI refuse de publier si la clé du secret ne correspond pas à
`assets/update-pubkey.txt` (quand celui-ci n'est pas vide), revérifie la
signature avec la clé publique avant publication et efface la clé privée
du runner. Secret absent : avertissement, Release publiée sans mise à jour
intégrée.

## Créer la clé (une seule fois)

Dans Git Bash, à la racine du dépôt :

```bash
bash windows/update-key.sh
```

1. Le script crée `~/Documents/nyx-update-key.pem` (refuse d'écraser une
   clé existante). **Sauvegarde ce fichier hors ligne** (clé USB chiffrée,
   gestionnaire de mots de passe). Ne le mets jamais dans un dépôt.
2. GitHub › dépôt **Nyx** › Settings › Secrets and variables › Actions ›
   New repository secret : nom `UPDATE_SIGNING_KEY`, valeur = **tout** le
   contenu du `.pem` (lignes `BEGIN`/`END` comprises) : `cat
   ~/Documents/nyx-update-key.pem | clip` puis Ctrl+V.
3. Copie la **clé publique** affichée (une ligne base64 de 44 caractères)
   dans `assets/update-pubkey.txt`, commit, puis publie une version.
   Cette version-là s'installe à la main ; les suivantes arrivent toutes
   seules.

Vérifier une publication à la main :

```bash
openssl pkey -in ~/Documents/nyx-update-key.pem -pubout -out pub.pem
base64 -d latest.json.sig > sig.bin
openssl pkeyutl -verify -rawin -pubin -inkey pub.pem -in latest.json -sigfile sig.bin
```

## Rotation (changer de clé sans incident)

Une version installée ne fait confiance qu'à la clé compilée en elle. La
nouvelle clé publique ne peut donc arriver **que par une mise à jour
signée par l'ANCIENNE clé** :

1. Renomme l'ancien `~/Documents/nyx-update-key.pem` (garde-le !), puis
   crée la nouvelle clé avec `bash windows/update-key.sh`.
2. Déplace l'ancienne clé publique dans `assets/update-pubkey.previous.txt`
   et mets la **nouvelle** dans `assets/update-pubkey.txt`.
3. Publie une version N **sans toucher au secret** (il contient encore
   l'ancienne clé). La CI reconnaît la transition (clé du secret = clé
   « previous ») : `latest.json` de N est signé par l'ancienne clé, que les
   appareils connaissent, et N embarque la nouvelle.
4. Une fois les appareils passés à N, remplace le secret
   `UPDATE_SIGNING_KEY` par la nouvelle clé et supprime
   `assets/update-pubkey.previous.txt`. Les versions suivantes sont signées
   par la nouvelle clé.
5. Conserve l'ancienne clé hors ligne quelque temps, puis détruis-la.

Les appareils restés sur une version antérieure à N après le changement de
secret ne verront plus de mise à jour : ils se mettent à jour à la main
depuis la page de téléchargement.

## Si la clé privée fuit

Un attaquant qui a la clé ET la maîtrise de GitHub Pages ou du réseau peut
pousser du code. Agir vite :

1. Supprime aussitôt le secret `UPDATE_SIGNING_KEY` (plus aucune
   publication signée par la CI) et retire `latest.json` / `.sig` de la
   branche gh-pages de nyx-releases.
2. Crée une nouvelle clé, mets sa clé publique dans
   `assets/update-pubkey.txt`, publie une version **sans** mise à jour
   intégrée, et annonce sur la page de téléchargement qu'il faut la
   réinstaller **à la main** (la clé compromise ne doit plus jamais servir,
   même pour une rotation).
3. Révoque/renouvelle aussi `RELEASES_TOKEN` et vérifie l'historique de
   gh-pages et des Releases.
4. Remets le nouveau secret `UPDATE_SIGNING_KEY` : les versions suivantes
   se mettent à jour normalement.

Android ajoute une protection : l'APK doit être signé par le même
certificat que l'app installée (clé de signature Android, secrets
`ANDROID_KEYSTORE_*`). Une fuite de la seule clé de mise à jour ne suffit
donc pas à remplacer l'app Android ; sous Windows, si.

## Comportement des applis

- **Windows** : après déverrouillage du coffre, si « Vérifier les mises à
  jour » est actif (défaut) et que la dernière vérification réussie date de
  plus de 24 h. Bandeau « Nyx vX est disponible — Mettre à jour / Plus
  tard », entrée dans le menu ⋮, Paramètres › À propos (version,
  interrupteur, « Vérifier maintenant »). Téléchargement dans
  `%LOCALAPPDATA%\Nyx\update\`, puis « Redémarrer pour mettre à jour » :
  l'exe courant devient `Nyx.old.exe` (supprimé au lancement suivant). Si
  le dossier de Nyx n'est pas modifiable (Program Files), Nyx l'explique
  et ouvre la page de téléchargement.
- **Android** : au démarrage / retour dans l'appli (24 h, réseau
  disponible), Snackbar « Nyx vX est disponible » → Mettre à jour.
  Android demande d'autoriser Nyx à installer des applications (une fois),
  puis la confirmation d'installation. Paramètres › À propos.
- Réglages locaux, jamais synchronisés (`local.update.*` dans le coffre
  Windows, préférences `nyx_update` sur Android).
