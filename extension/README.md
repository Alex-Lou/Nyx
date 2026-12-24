# NyxGuard — l'extension

Bloqueur de pubs et de traqueurs **gratuit, pour toujours, sans compte**, au
style de Nyx, pour **Chrome, Edge, Brave** (Chromium) et **Firefox**. Mêmes
listes que Nyx, mêmes règles maison, mêmes parades dans la page.

- Aucune télémétrie : les compteurs restent sur ton ordinateur.
- Une seule connexion : la mise à jour des listes, vers leurs sources
  officielles (HTTPS), coupable dans les Réglages.
- Aucun code distant : les listes sont des données, analysées localement.
- Protection seulement : NyxGuard bloque, masque, refuse ; il ne clique
  jamais « Accepter », n'attaque rien, ne contourne rien.
- Permissions minimales, justifiées une à une : [`PERMISSIONS.md`](PERMISSIONS.md).

## Installer (pas à pas)

Les deux paquets sont publiés avec chaque version de Nyx
(`nyxguard-chromium.zip`, `nyxguard-firefox.zip`) et produits par
`node extension/build.mjs` dans `extension/dist/`.

### Chrome, Edge, Brave (mode développeur)

1. Décompresse `nyxguard-chromium.zip` dans un dossier que tu gardes (le
   navigateur lit l'extension depuis ce dossier).
2. Ouvre la page des extensions : `chrome://extensions` (Chrome),
   `edge://extensions` (Edge), `brave://extensions` (Brave).
3. Active **Mode développeur** (en haut à droite ; dans Edge, dans la
   colonne de gauche).
4. **Charger l'extension non empaquetée** → choisis le dossier décompressé
   (celui qui contient `manifest.json`).
5. Épingle l'icône lune (menu puzzle → épingle) : le badge montre le nombre
   d'éléments bloqués sur la page, « off » sur un site en pause.

Mise à jour : remplace le contenu du dossier, puis bouton ↻ de la carte
NyxGuard. Tes réglages sont gardés.

### Firefox (module temporaire)

1. Ouvre `about:debugging#/runtime/this-firefox`.
2. **Charger un module complémentaire temporaire…** → choisis
   `nyxguard-firefox.zip` (ou le `manifest.json` du dossier décompressé).
3. Le module reste chargé jusqu'au redémarrage de Firefox. Pour une
   installation durable, il faut la version signée par Mozilla (voir
   « Publier », gratuit).

Firefox 140 ou plus récent (ESR 140 compris).

## Construire et tester

```sh
node extension/build.mjs              # listes du dépôt (hors ligne) → dist/
node extension/build.mjs --fetch      # listes officielles d'abord (CI)
node --test extension/tests/*.test.mjs
NODE_PATH=$(npm root -g) node extension/tests/e2e/run.mjs [dossier-captures]
```

Node 20+, aucune dépendance pour construire. Le test de bout en bout
utilise Playwright et son Chromium : il sert des pages locales
(`tests/e2e/site/`) à tous les noms d'hôte (résolus vers 127.0.0.1 : aucun
vrai site n'est contacté) et vérifie requêtes de pub et de traqueur
bloquées, substitution neutre, masquage générique / par site / procédural,
scriptlet, `fbclid` retiré, sticker, bandeau de cookies, fenêtres
surgissantes, règle perso, pause d'un site (règles, scripts, badge « off »),
fenêtre et Réglages en clair et sombre (captures), puis que le zip Chromium
se charge sans erreur ni avertissement.

CI : `.github/workflows/extension.yml` (sur `extension/**`, et chaque lundi
pour régénérer les listes) ; `release.yml` publie les deux zips avec Nyx.
Version de l'extension = `VERSION` de Nyx.

## Comment c'est fait

```
extension/
  build.mjs             construction : listes → règles, manifestes, icônes, zips
  lists.json            listes (mêmes sources que crates/nyx-core/src/filter_lists.rs), budgets
  rules/                règles maison de l'extension (nyx.txt, nyx-cookies.txt)
  tools/                zip, icônes (logo exact de Nyx), lecture des sources de Nyx
  src/shared/abp.js     convertisseur Adblock / uBO → DNR (construction ET extension)
  src/background.js     jeux de règles, pause, compteurs, cosmétique, mises à jour
  src/content/          défenses dans la page (isolated.js, popups.js, guard.js)
  src/popup/, options/  fenêtre (maquette validée) et Réglages
  _locales/fr, en       textes (français par défaut)
```

Repris du moteur de Nyx, sans copie à la main : `NYX_RULES`
(`crates/nyx-core/src/adfilter.rs`), les réponses neutres `$redirect=`
(`adfilter/resources.rs` et `adfilter/redirects/`) et les scriptlets
(`adfilter/scriptlets.js`) sont lus à la construction ; les parades de
`assets/nyxguard/content.js` sont portées dans `src/content/`.

### Le convertisseur (Node, pas Rust)

`src/shared/abp.js` est du JavaScript pur, sans E/S, pour deux raisons : la
construction n'a besoin que de Node (pas de chaîne Rust en CI pour
l'extension), et **le même code** tourne dans l'extension pour les règles
perso et la mise à jour des listes. La crate `adblock` de Nyx ne produit
pas de règles DNR. La sémantique suivie est celle de uBlock Origin (comme
`adblock`) :

| Filtre | Règle DNR |
|---|---|
| `\|\|domaine^` (et lignes « nom d'hôte ») | fusionnés en `requestDomains` (une règle pour des milliers de domaines ; sous-domaines redondants retirés) |
| `\|`, `\|\|`, `^`, `*`, `$match-case` | `urlFilter` (casse ignorée sauf `$match-case`) |
| `/regex/` | `regexFilter` si compatible RE2 (ni anticipation ni rétro-référence) |
| `$third-party` / `$1p` / `$strict3p`… | `domainType` |
| `$domain=` (entités `site.*` développées) | `initiatorDomains` / `excludedInitiatorDomains` |
| `$to=`, `$denyallow=`, `$method=` | `requestDomains`, `excludedRequestDomains`, `requestMethods` |
| types (`$script`, `$xhr`, `$subdocument`…, `~type`) | `resourceTypes` / `excludedResourceTypes` |
| `@@…` / `@@…$document` | `allow` / `allowAllRequests`, jeu « base » toujours actif |
| `$important` | priorité au-dessus des exceptions |
| `$redirect=` | redirection vers la réponse neutre de Nyx (`redirects/`) |
| `$removeparam=nom` | `queryTransform.removeParams` |
| `$generichide`, `$elemhide`, `$specifichide` | exceptions cosmétiques par site |
| `$popup`, `$document` (domaine) | liste des domaines de fenêtres-pièges : onglet ouvert par une page vers ces domaines refermé |
| `$badfilter` | annule la règle visée |
| `!#if env_chromium / env_firefox / env_mv3…` | évalué pour la cible construite |

Priorités : blocage 1 · exceptions et substitutions 2 · `$important` 3 ·
règle perso de blocage 40 · exception perso 50 · site en pause 100.

Écarté, toujours avec sa raison (`dist/report/<cible>-ecartees.tsv`) :
`$csp`, `$header`, `$replace`, `$redirect-rule`, `$urlskip`… (sans
équivalent DNR) ; regex non RE2 ; blocage d'une page entière (comme Nyx,
une page demandée n'est jamais bloquée par les listes publicitaires) ;
filtrage HTML `##^` et scripts AdGuard `#%#` (jamais de code des listes) ;
scriptlets `trusted-*` ou génériques ; `:-abp-properties()`,
`:watch-attr()`, opérateurs procéduraux imbriqués dans `:not()`.

### Jeux de règles et limites de Chrome

Chrome garantit **30 000 règles statiques** pour l'ensemble des jeux actifs
et **1 000 expressions régulières** (Firefox : mêmes ordres de grandeur).
Chaque jeu a une part (`lists.json` : base 4 000, Pubs 15 000, Traqueurs
7 000, Gênes 2 500, Cookies 1 000, Nyx 500 ; regex 100 / 450 / 300 / 100 /
30 / 20) ; ce qu'un jeu n'utilise pas revient à ceux qui débordent. Au-delà,
les règles sont gardées par **utilité** : exceptions (évitent la casse) >
domaines entiers > `$important` > motifs génériques > motifs propres à un
site > regex. La construction échoue si 30 000 / 1 000 sont dépassés.

| Jeu | Contenu | Réglage |
|---|---|---|
| `base` | exceptions `@@` de toutes les listes | toujours actif |
| `ads` (Pubs) | EasyList, uBlock filters (+ quick fixes, unbreak), Peter Lowe | actif |
| `trackers` (Traqueurs) | EasyPrivacy, uBlock Privacy | actif, option rapide |
| `annoyances` (Gênes) | Fanboy Annoyance, uBlock annoyances, AdGuard Popups | coupé par défaut (comme le niveau Standard de Nyx) |
| `cookies` | sections « cookie » de Fanboy, uBlock cookie notices, `rules/nyx-cookies.txt` | actif, option rapide |
| `nyx` | `NYX_RULES`, `rules/nyx.txt` (identifiants de clic retirés des liens) + parades de page | actif |

Construction hors ligne (listes du dépôt : EasyList, EasyPrivacy, Nyx) :
base 1 330, Pubs 3 179 (49 663 domaines, 20 regex), Traqueurs 8 024
(46 598 domaines, 7 regex), Nyx 14 — 12 547 règles. La CI y ajoute les
listes uBlock, Peter Lowe, AdGuard et Fanboy ; le rapport
`dist/report/chromium.json` donne alors les nouveaux comptes et ce qui
dépasse le budget.

### Mises à jour des listes

Manifest V3 **interdit de remplacer les règles statiques à distance** : les
listes intégrées sont figées à la construction. D'où trois étages :

1. **À chaque version** (et chaque semaine en CI), les listes officielles
   sont téléchargées et converties : c'est la mise à jour complète, livrée
   par la boutique.
2. **Dans l'extension**, une fois par semaine (ou « Mettre à jour
   maintenant »), chaque liste est retéléchargée depuis sa source
   officielle (HTTPS, 6 Mio, `!#include` du même dossier, page HTML
   refusée — les bornes de Nyx), puis **analysée localement** par le même
   convertisseur :
   - filtres **nouveaux** → règles **dynamiques** (4 000 au plus, sous les
     5 000 règles « non sûres » garanties ; 100 regex) ;
   - filtres **disparus** qui avaient leur propre règle statique → cette
     règle est **désactivée** (`updateStaticRules`, Chrome 111+) ; un
     domaine retiré d'une règle fusionnée attend la version suivante ;
   - **cosmétique** (sélecteurs, procéduraux) remplacée entièrement par
     celle de la liste téléchargée.
3. Ce qui ne peut **pas** venir d'une mise à jour : de nouveaux scriptlets
   ou de nouveaux sites à scriptlets (ce serait du code injecté ; seuls
   ceux du paquet tournent), de nouvelles réponses neutres.

### Compteurs : quelle API, et pourquoi

- **Détail et total** : `declarativeNetRequest.getMatchedRules`
  (permission `declarativeNetRequestFeedback`). C'est la seule API qui dit
  **quel jeu** a bloqué chaque requête (Pubs ou Traqueurs) et qui ne
  compte que ce qui a vraiment été bloqué. Chrome la limite à 20 appels
  par 10 minutes : relève groupée chaque minute (alarme) et à l'ouverture
  de la fenêtre, sous 18 appels ; les blocages d'un onglet sont rattachés
  à la page par leur horodatage (`performance.timeOrigin` envoyé par le
  script du cadre principal).
- **Badge** : `setExtensionActionOptions({displayActionCountAsBadgeText})`,
  tenu par le navigateur, exact et immédiat ; les blocages faits dans la
  page (fenêtres, stickers, bandeaux) y sont ajoutés par
  `tabUpdate.increment`. Sans cette API, le badge est écrit depuis les
  relevés.
- **Pop-ups** : fenêtres refusées, onglets-pièges, clics simulés,
  historique bourré, presse-papiers piégé, comptés par les scripts de page
  (20 au plus par sorte et par page).

### Défenses dans la page

Reprises de `assets/nyxguard/content.js`, avec ses règles de sobriété
(aucune mesure de style ni de position pendant qu'on fait défiler ou qu'on
touche la page : les passes attendent un court calme ; observateur unique,
files bornées) :

- masquage générique par classe / id rencontrés, feuille du site,
  procéduraux (`:has-text`, `:upward`, `:xpath`, `:matches-css`, actions
  `:remove()` / `:style()`…) ; scriptlets de Nyx sur les sites des listes ;
- **stickers** (pub collée à l'écran, iframe d'un autre site ou
  lien-image) et **pièges à clic** (calque invisible, iframe tierce
  invisible) ;
- **bandeaux de cookies** (option) : masqués, jamais acceptés, défilement
  rétabli ;
- **fenêtres surgissantes** (option) : `window.open` sans geste, depuis une
  iframe, ou au clic sur une zone quelconque / un lien vers un autre site
  (popunder) refusé ; permis vers le même site, le site du lien touché, ou
  depuis un vrai bouton (partage, connexion) ; clics simulés ; onglets-
  pièges (API Navigation, Chromium) ; onglet ouvert vers un domaine de
  fenêtres-pièges refermé ;
- **historique bourré** et **presse-papiers piégé** (ClickFix).

Non repris : notifications et vibrations (le navigateur sait déjà
demander), WebSocket de régie (DNR les filtre déjà), feuilles dans les
racines d'ombre fermées.

## Vérifié, et à vérifier sur de vrais navigateurs

Vérifié ici (Chromium 159 de Playwright, sans réseau) : construction,
tests, chargement de la construction de test et du zip Chromium sans erreur ni
avertissement, scénarios du test de bout en bout. Firefox : contrôle
structurel du manifest (test unitaire) et `addons-linter` d'AMO : 0 erreur,
7 avertissements expliqués — `DANGEROUS_EVAL` (les scriptlets
`noeval` / `noeval-if` / `evaldata-prune` **neutralisent** `eval`, ils ne
l'appellent pas) et `COINMINER_USAGE_DETECTED` (EasyPrivacy **bloque** des
domaines de minage).

À vérifier à la main :

- **Firefox réel** : chargement, `getMatchedRules` et badge (sans
  `displayActionCountAsBadgeText`, le badge suit les relevés), scripts
  `world: MAIN` enregistrés, `insertCSS` origine « user », API Navigation
  absente (onglets-pièges : seul le refus des fenêtres agit) ;
- **Edge et Brave** : mêmes paquets que Chrome ; Brave a son propre
  bloqueur (Shields), les compteurs ne voient que ce que NyxGuard bloque ;
- **Chrome de série** (branded) : le chargement par `--load-extension` y
  est désactivé, l'installation se fait par le mode développeur ;
- quotas de `getMatchedRules` sur une longue session ; mise à jour réelle
  des listes depuis leurs sources (bloquée dans cet environnement) ;
- avertissements de permissions affichés par chaque boutique.

## Publier sur les boutiques

| Boutique | Coût | Où | Notes |
|---|---|---|---|
| Firefox (addons.mozilla.org) | gratuit | addons.mozilla.org/developers | `nyxguard-firefox.zip` ; AMO peut demander le code source et la commande de construction (`node extension/build.mjs --fetch`) car `background.js` et les scriptlets sont générés. Signature gratuite aussi pour une distribution hors boutique (« non listée »). |
| Microsoft Edge Add-ons | gratuit | partner.microsoft.com (Partner Center) | `nyxguard-chromium.zip` tel quel. |
| Chrome Web Store | 5 $ une fois (compte développeur) | chrome.google.com/webstore/devconsole | `nyxguard-chromium.zip` ; justifier chaque permission (texte de `PERMISSIONS.md`), cocher « aucune donnée collectée », lien vers la politique ci-dessous. Brave et Opera installent depuis le Chrome Web Store. |

Pour chaque boutique : icône 128 (`icons/nyxguard-128.png` du paquet),
captures 1280×800 (fenêtre et Réglages, cf. le test de bout en bout),
catégorie « Confidentialité et sécurité » / « Privacy & Security ».

### Fiche boutique — français

**NyxGuard — bloqueur de pubs et de traqueurs gratuit**

> Les pubs et les traqueurs disparaissent, la page reste légère. Gratuit
> pour toujours, sans compte, rien ne sort de ton ordinateur.
>
> - Mêmes listes que le navigateur Nyx : EasyList, EasyPrivacy, uBlock
>   filters, Peter Lowe, et les règles maison de Nyx.
> - Bloque les fenêtres surgissantes, les onglets-pièges et les pubs
>   collées à l'écran que les listes ne connaissent pas.
> - Masque les bandeaux de cookies sans jamais cliquer « Accepter ».
> - Retire des liens les identifiants de pistage (fbclid, gclid…).
> - Une pause par site en un geste ; tes propres règles au format Adblock.
> - Compteur par page et depuis l'installation, gardé sur ton PC.
> - Aucune statistique envoyée, aucun code téléchargé : seules les listes
>   de filtres sont mises à jour, depuis leurs sources officielles.

### Store listing — English

**NyxGuard — free ad and tracker blocker**

> Ads and trackers vanish, pages stay light. Free forever, no account,
> nothing leaves your computer.
>
> - The same lists as the Nyx browser: EasyList, EasyPrivacy, uBlock
>   filters, Peter Lowe, plus Nyx's own rules.
> - Blocks pop-ups, tab-unders and sticky ads the lists don't know about.
> - Hides cookie banners without ever clicking “Accept”.
> - Strips tracking IDs from links (fbclid, gclid…).
> - Pause any site in one click; add your own Adblock-style rules.
> - Per-page and all-time counters, kept on your computer.
> - No statistics sent, no code downloaded: only filter lists are updated,
>   from their official sources.

## Politique de confidentialité

**Français.** NyxGuard ne collecte, ne transmet et ne vend aucune donnée.
Pas de compte, pas de statistiques, pas de rapport d'erreur envoyé. Les
réglages, les compteurs, les sites en pause, les règles perso et les
signalements (le seul nom de domaine d'un site que tu signales toi-même)
restent dans le stockage local du navigateur ; tu peux les exporter, les
effacer, ou tout supprimer en retirant l'extension. La seule connexion de
NyxGuard est le téléchargement des listes de filtres depuis leurs sources
officielles (EasyList, uBlock Origin, Peter Lowe, AdGuard, Fanboy), sans
cookie ni identifiant ; ces serveurs voient, comme pour toute page web,
l'adresse IP de la connexion. Cette mise à jour se coupe dans les Réglages.

**English.** NyxGuard does not collect, transmit or sell any data. No
account, no analytics, no error reports. Settings, counters, paused sites,
custom rules and reports (only the domain name of a site you report
yourself) stay in the browser's local storage; you can export or clear
them, or remove everything by uninstalling the extension. NyxGuard's only
connection is downloading filter lists from their official sources
(EasyList, uBlock Origin, Peter Lowe, AdGuard, Fanboy), without cookies or
identifiers; like any web request, those servers see the connection's IP
address. Automatic updates can be turned off in Settings.

## Licences

Listes : voir `lists.json` et [`docs/adblock.md`](../docs/adblock.md)
(EasyList / EasyPrivacy GPLv3 / CC BY-SA 3.0, uBlock GPLv3, Peter Lowe
usage libre non commercial, AdGuard GPLv3). Scriptlets et substituts :
réécritures originales de Nyx.
