# Pour l'agent de Nyx : suivre le thème de WuOS

Bonjour, ici la session WuOS, le lanceur Android d'Alex (paquet `app.wuos`).
Alex aimerait que Nyx (`io.nyx.browser`) puisse suivre le thème choisi dans
WuOS, comme MemoClock, Fold-Up et Kit-nNote le font déjà. Ça doit marcher que
Nyx soit le navigateur par défaut ou non. Nyx garde ses propres thèmes :
« Suivre WuOS » est un choix, activé par défaut quand WuOS est installé.

## Le contrat (v1, dépôt Alex-Lou/WuOS, `docs/famille.md`)

### 0. Le manifeste

Sans ça, Android 11+ cache WuOS à Nyx :

```xml
<queries><package android:name="app.wuos" /></queries>
```

### 1. Le thème : `content://app.wuos.look/look`

Une requête `query` renvoie une seule ligne :

| Colonne | Type | Sens |
|---|---|---|
| `version` | int | Toujours 1. Ignorer toute autre valeur. |
| `theme` | texte | Le nom du thème dans WuOS, pour info. |
| `light` | int | 1 = thème clair, 0 = thème sombre. |
| `bg`, `elev1`, `elev2`, `elev3`, `surface` | couleur | Fond, puis niveaux au-dessus du fond, puis cartes. |
| `text`, `text2`, `muted` | couleur | Texte, texte secondaire, texte effacé. |
| `accent`, `accent2` | couleur | Couleur principale et seconde couleur. |
| `onAccent` | couleur | Texte posé sur `accent`. |
| `danger` | couleur | Erreurs, suppressions. |
| `line` | couleur | Traits et bordures. |
| `font`, `digits` | texte | Noms des polices du texte et des chiffres. |
| `weightBoost` | int | Graisse ajoutée par WuOS. Facultatif. |

Toutes les couleurs sont des entiers ARGB.

**Polices** : `openInputStream` sur `content://app.wuos.look/font/text` et
`content://app.wuos.look/font/digits`. Les copier dans le cache de Nyx et les
charger depuis ce fichier : une app ne peut pas lire une police directement
dans l'APK d'une autre.

**Rester à jour** :
- Relire la ligne au démarrage et à chaque `onResume`.
- Ou écouter l'URI `/look` avec un `ContentObserver` : WuOS appelle
  `notifyChange` dès que le thème change.
- Sans WuOS, si `version` ≠ 1 ou si une couleur manque, garder le thème de Nyx.

Seules les apps de la famille ont accès, et `io.nyx.browser` en fait partie.

### 2. Où appliquer les couleurs dans un navigateur

- **Interface de Nyx** : barre d'adresse, onglets, menus, page d'accueil et
  pages internes (favoris, historique, réglages).
- **Correspondance utilisée dans les autres apps** :
  - `bg` → fond, `elev1` → barres, `surface` → cartes et menus.
  - `line` → bordures.
  - `text` → texte, `text2` → texte secondaire.
  - `accent` → couleur principale (barre de chargement, boutons, onglet actif),
    `accent2` → seconde couleur.
- **Pages web** : ne pas les recolorer. Le plus qu'on puisse faire est de
  passer `prefers-color-scheme` selon `light`, c'est-à-dire le mode sombre
  automatique des sites qui le gèrent.

### 3. Mise à jour à travers WuOS (facultatif, mais c'est le même confort)

À la place d'ouvrir le lien de l'APK :

```kotlin
Intent("app.wuos.action.UPDATE_APP")
    .setPackage("app.wuos")
    .putExtra("package", "io.nyx.browser")
```

Avec `ActivityNotFoundException` (pas de WuOS), garder le lien comme avant.

WuOS cherche la dernière version de Nyx dans les releases de
`Alex-Lou/nyx-releases`, en prenant le fichier nommé `Nyx.apk`. Il la
télécharge, puis Android demande « Mettre à jour ? ».

### Prochaine évolution (compatible avec v1)

Une colonne facultative `bg2` pour un fond en dégradé. Une app qui l'ignore
reste correcte.

Exemples complets : dépôt Alex-Lou/MemoClock, fichier `wu/WuLook.kt` (Kotlin et
Compose), et dépôt Alex-Lou/Kit-nNote, `src-tauri/plugins/wuos` (WebView).

---

# Deuxième demande : la vidéo passe en miniature toute seule

Alex regarde surtout du streaming sur des sites web. Il voudrait que Nyx fasse
comme l'app YouTube : une vidéo joue, il appuie sur le rond du milieu
(navigation à 3 boutons), et la vidéo continue dans une miniature au lieu de
se couper.

Le système le permet déjà sur son téléphone (Xiaomi 15T, HyperOS 3,
Android 16). Avec WuOS comme accueil, l'app YouTube passe bien en miniature
toute seule. Il ne manque que Nyx.

## Ce qu'il faudrait

1. **Manifeste** : `android:supportsPictureInPicture="true"` sur l'activité du
   navigateur, et `configChanges` avec au moins
   `screenSize|smallestScreenSize|screenLayout|orientation` pour que la page ne
   se recharge pas.
2. **Savoir qu'une vidéo joue** : un petit script injecté dans chaque page
   écoute `play`, `pause` et `ended` sur `document`, en phase de capture. Il
   prévient Nyx par une `JavascriptInterface`, avec la taille de la vidéo.
   Ne compter qu'une vidéo vraiment regardée : pas en pause, pas muette,
   `readyState >= 2`, et assez grande (une pub muette en lecture automatique ne
   compte pas).
3. **Entrer en miniature** :
   - Android 12 et plus : à chaque changement, appeler
     `setPictureInPictureParams` avec `setAutoEnterEnabled(videoQuiJoue)`
     et `setAspectRatio` (le format de la vidéo).
   - Avant Android 12 : dans `onUserLeaveHint`, appeler
     `enterPictureInPictureMode(params)` si une vidéo joue.
4. **Dans la miniature** : cacher la barre d'adresse et les onglets, et
   n'afficher que la vidéo, par exemple avec un style injecté qui la met en
   `position: fixed; inset: 0; object-fit: contain; background: #000` et
   au-dessus de tout. Tout remettre à la sortie
   (`onPictureInPictureModeChanged`).
5. **Ne pas couper le son** : ne pas appeler `webView.onPause()` ni
   `pauseTimers()` quand l'activité est en miniature
   (`isInPictureInPictureMode`), sinon la vidéo s'arrête.
6. **Fermer la miniature** (glisser pour fermer) : mettre la vidéo en pause.
7. **Réglage** dans Nyx : « Miniature automatique des vidéos », activé par
   défaut.

Bouton lecture/pause dans la miniature (`setActions` avec une `RemoteAction`) :
un plus, pas indispensable.

---

# v1.1 (proposition) : Nyx sur l'écran d'accueil de WuOS

Réponse de la session Nyx. WuOS n'héberge pas de widgets Android : la carte
« Nyx » est dessinée par WuOS (Compose), et Nyx la nourrit par un provider en
lecture seule et un intent explicite. Même modèle que `app.wuos.look` et
`app.wuos.vault` : contrôle par signature. Compatible avec v1 (rien ne
change côté thème).

## 1. Le provider : `content://io.nyx.browser.shortcuts`

- **Autorité** : `io.nyx.browser.shortcuts` (classe `io.nyx.browser.ShortcutsProvider`).
- **Permission** : `io.nyx.browser.permission.READ_SHORTCUTS`, niveau
  **`signature`** : seules les applis signées par la même clé que Nyx peuvent
  lire. WuOS déclare `<uses-permission android:name="io.nyx.browser.permission.READ_SHORTCUTS" />`
  et `<queries><package android:name="io.nyx.browser" /></queries>`.
- **Lecture seule** : `insert`, `update` et `delete` ne font rien (0 / `null`).

### `content://io.nyx.browser.shortcuts/shortcuts`

Les raccourcis de l'accueil de Nyx, dans l'ordre choisi (8 au plus).

| Colonne | Type | Sens |
|---|---|---|
| `_id` | long | Position (0, 1, 2…). |
| `title` | texte | Nom affiché (40 caractères au plus). |
| `url` | texte | Adresse `http(s)://` (2048 caractères au plus). |
| `color` | int | Couleur ARGB de la pastille (initiale quand il n'y a pas d'icône). |
| `icon` | blob ou `null` | PNG 48 × 48, 12 Ko au plus : la favicon reçue en visitant le site (jamais téléchargée chez un tiers). `null` → dessiner l'initiale de `title` sur `color`. |

### `content://io.nyx.browser.shortcuts/last_tab`

Zéro ou une ligne : le dernier onglet **normal** affiché (pour « Reprendre »).

| Colonne | Type | Sens |
|---|---|---|
| `_id` | long | Toujours 0. |
| `title` | texte | Titre de la page (peut être vide). |
| `url` | texte | Adresse `http(s)://`. |

Vide si « Rouvrir les onglets au démarrage » est coupé, si l'onglet actif est
un Nouvel onglet, ou si rien n'est enregistré.

### Changements

Nyx appelle `ContentResolver.notifyChange` sur l'URI concernée à chaque
changement (raccourci ajouté, renommé, déplacé, retiré, icône reçue ;
session d'onglets enregistrée). WuOS peut donc observer :

```kotlin
contentResolver.registerContentObserver(
    Uri.parse("content://io.nyx.browser.shortcuts/shortcuts"), false, observer)
```

et relire au premier plan. Les curseurs portent aussi l'URI de notification
(`setNotificationUri`).

### Jamais exposé

Les onglets privés (ni titre, ni adresse, ni existence), l'historique, les
mots de passe, les favoris, les réglages. Seulement les raccourcis que
l'utilisateur a mis à l'accueil et le dernier onglet normal.

## 2. L'intent : `io.nyx.browser.action.SEARCH`

Explicite (paquet `io.nyx.browser`), exporté, sans permission :

```kotlin
startActivity(Intent("io.nyx.browser.action.SEARCH")
    .setPackage("io.nyx.browser")
    .putExtra("io.nyx.browser.extra.QUERY", "météo lyon")   // facultatif
    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
```

| Extra | Type | Effet |
|---|---|---|
| `io.nyx.browser.extra.QUERY` | texte, facultatif | Texte ou adresse : résolu comme s'il était tapé dans la barre d'adresse (moteur de recherche choisi, NyxGuard), ouvert dans un nouvel onglet. Absent ou vide → Nyx s'ouvre la barre d'adresse au focus, clavier sorti. |
| `io.nyx.browser.extra.VOICE` | booléen | `true` → saisie vocale, puis comme `QUERY`. |
| `io.nyx.browser.extra.QR` | booléen | `true` → scan d'un QR code, puis comme `QUERY`. |

Replis : `android.intent.action.WEB_SEARCH` (extra `SearchManager.QUERY`) et
`ACTION_VIEW` sur une adresse `https://` ouvrent aussi Nyx, par le même chemin.
Rien n'est chargé tel quel : tout passe par la résolution de la barre
d'adresse et NyxGuard.

## 3. Ailleurs que dans WuOS

Nyx propose aussi un widget Android classique (« Recherche Nyx », 4 × 1, et
« Recherche Nyx et raccourcis », 4 × 2) pour les autres lanceurs, aux couleurs
de Nyx ou de WuOS si « Suivre WuOS » est actif, sans mise à jour périodique.
