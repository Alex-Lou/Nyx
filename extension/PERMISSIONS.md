# NyxGuard (extension) — permissions demandées, et pourquoi

NyxGuard demande le minimum qui permet de bloquer les pubs et les traqueurs
**sur tous les sites**. Rien n'est demandé « au cas où » : chaque ligne
ci-dessous correspond à du code de `src/background.js` ou des scripts de
page. Ni `tabs`, ni `webRequest`, ni `webNavigation`, ni `cookies`, ni
`history`, ni `downloads`, ni `clipboardWrite`, ni `unlimitedStorage`.

| Permission | Sert à | Sans elle |
|---|---|---|
| `declarativeNetRequest` | Les jeux de règles (Pubs, Traqueurs, Gênes, Cookies, Nyx, exceptions) : le **navigateur** bloque les requêtes lui-même, NyxGuard ne lit jamais leur contenu. Aussi : sites en pause (règle `allowAllRequests` sur le domaine), règles perso, badge compteur (`setExtensionActionOptions`). | Aucun blocage. |
| `declarativeNetRequestFeedback` | `getMatchedRules` : savoir **quel jeu** a bloqué chaque requête, pour le détail Pubs / Traqueurs de la fenêtre et le total depuis l'installation. Les résultats restent dans `chrome.storage` (local / session). | Seul le badge du navigateur, sans détail ni total. |
| `scripting` | Enregistrer les scripts de page **sauf sur les sites en pause** (`registerContentScripts`, `excludeMatches`) et poser la feuille de masquage cosmétique (`insertCSS`, origine « user » : la page ne peut pas la retirer, la CSP ne la bloque pas). | Pas de masquage des emplacements de pub ni des bandeaux, pas de pause propre. |
| `storage` | Réglages, sites en pause, règles perso, compteurs, signalements (domaine seulement), listes mises à jour. Tout reste sur l'appareil ; jamais `storage.sync`. | Rien ne serait retenu. |
| `alarms` | Relève des compteurs une fois par minute (Chrome limite `getMatchedRules` à 20 appels par 10 minutes) et mise à jour hebdomadaire des listes. | Compteurs justes seulement à l'ouverture de la fenêtre ; listes jamais mises à jour. |
| `host_permissions: <all_urls>` | Injecter les défenses et la cosmétique dans les pages ; substitutions neutres `$redirect` et retrait des paramètres de pistage (`$removeparam`), que Chrome n'autorise qu'avec l'accès aux sites ; lire l'adresse de l'onglet (domaine affiché, pause, badge « off ») ; télécharger les listes depuis leurs sources officielles. | Bloqueur réseau seul, sans cosmétique ni pause par site. |

## Ce que voit chaque permission, et ce qui en est fait

- **Adresses des onglets** (`host_permissions`) : seul le **nom d'hôte**
  sert (domaine affiché, pause, signalement). Aucune adresse n'est gardée,
  sauf le domaine d'un signalement que tu fais toi-même.
- **Contenu des pages** : les scripts de page lisent des **noms de classes
  et d'id** pour choisir les règles de masquage, et mesurent des éléments
  collés à l'écran (stickers, bandeaux) ; rien n'est envoyé hors du
  navigateur. Le texte d'une page n'est lu que pour les filtres
  `:has-text()` des listes, les bandeaux de cookies et la parade ClickFix
  (comparer une commande copiée au texte affiché), sur place.
- **Réseau** : la seule connexion de NyxGuard est la mise à jour des listes,
  vers les adresses de `lists.json` (HTTPS seulement, 6 Mio par fichier,
  page d'erreur refusée), sans cookie (`credentials: 'omit'`). Elle se
  coupe dans les Réglages. Aucune télémétrie, aucun rapport d'erreur
  envoyé, aucun code distant : les listes sont des **données**, analysées
  localement en règles DNR et en sélecteurs ; les scriptlets exécutés sont
  ceux du paquet, avec des arguments venus des listes figées à la
  construction.

## Avertissements affichés à l'installation

- Chrome / Edge / Brave : « Lire et modifier toutes vos données sur tous les
  sites » (`<all_urls>`) et « Bloquer le contenu sur n'importe quelle
  page » (`declarativeNetRequest`). `declarativeNetRequestFeedback`,
  `scripting`, `storage` et `alarms` n'ajoutent pas d'avertissement
  distinct (à confirmer sur la fiche du Chrome Web Store au moment de la
  publication).
- Firefox : « Accéder à vos données pour tous les sites web » et « Bloquer
  le contenu sur n'importe quelle page ». Depuis Firefox 127, l'accès aux
  sites est accordé à l'installation ; l'utilisateur peut le retirer site
  par site (NyxGuard ne fait alors plus rien sur ces sites).
  `data_collection_permissions: none` : aucune donnée collectée.

## Ressources accessibles aux pages

`web_accessible_resources` : seulement `redirects/*`, les réponses neutres
(`noop.js`, GIF 1×1, VAST vide, substituts `gpt.js` / `analytics.js`…) vers
lesquelles DNR redirige une requête publicitaire attendue par la page. Une
page peut donc détecter la présence de NyxGuard en les demandant ; c'est le
prix des substitutions, qui évitent des sites cassés.
