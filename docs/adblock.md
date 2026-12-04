# NyxGuard — blocage des pubs, popups et redirections

NyxGuard s'appuie sur le moteur `adblock` de Brave (crate Rust, version
0.12, feature `css-validation`), partagé par Android (`nyx-ffi`), Windows
(`nyx-win`) et le desktop (`browser`). Toutes les décisions sont prises en
Rust (`nyx_core::adfilter`, `nyx_ffi::guard_api`) ; les coquilles ne font
que la plomberie.

## Défenses

| Attaque | Défense | Où |
|---|---|---|
| Requêtes publicitaires / traqueurs | moteur principal (`shouldInterceptRequest`), type déduit de `Sec-Fetch-Dest` puis `Accept` puis extension, source = page de premier niveau | Android, Windows, desktop |
| Script publicitaire attendu par la page | `$redirect=` : réponse neutre (`noop.js`, `1x1.gif`, substituts `adsbygoogle`, `analytics`, `gpt`) | Android |
| `window.open` / popunder | fenêtres multiples activées ; `onCreateWindow` refuse sans geste, sinon WebView temporaire (JS coupé, rien chargé) pour lire l'URL, vérifiée comme popup (`$popup`, `$document`, domaine publicitaire, malveillance) ; autorisée seulement vers le même site ou le site du lien réellement touché (`popup_allowed`) → onglet d'arrière-plan ; sinon supprimée sans rien ouvrir | Android (Windows : vérification `$popup` des nouvelles fenêtres) |
| `window.open` dans une iframe | neutralisé par `assets/nyxguard/content.js` | Android |
| Redirection sans geste (`location = …`, redirection serveur) vers un autre site | `check_navigation` : règles `$document`/`$popup`, toute règle réseau visant ce document, domaines publicitaires entiers ; navigation **annulée sur place** (la page et la vidéo restent, l'historique ne bouge pas) ; malveillance : fenêtre par-dessus la page « Rester ici / Continuer quand même » | Android |
| Lien cliqué (geste) vers un autre site | `$popup`, `$document`, `$all` explicites, domaines publicitaires entiers (toucher détourné par un lecteur piégé) et malveillance ; annulé sur place | Android |
| Stickers (bandeau / vignette collés à l'écran, croix cachée) inconnus des listes | `content.js` (cadre principal) : élément `fixed`/`sticky` < ½ écran portant une iframe d'un autre site au format pub (≤ 420 × 320) ou un lien vers un autre site autour d'une image avec peu de texte → masqué ; jamais le plein écran, les champs de saisie, `header`/`nav`/`footer` | Android |
| `intent:` / `market:` | jamais vers un autre navigateur : cible web ouverte dans l'onglet après NyxGuard ; sans geste ou depuis une iframe sans geste : supprimé | Android |
| Adresse tapée, favori, lien externe | jamais bloqué, sauf liste de malveillance (page NyxGuard, « Continuer quand même ») | Android |
| Bannières | filtrage cosmétique : règles du site + génériques complexes livrées d'office, règles génériques par classe/id envoyées au fil de la page (MutationObserver, lots anti-rebond), `$generichide`, filtres procéduraux (`:has-text`, `:upward`, `:matches-css`, `:xpath`…), actions (`:remove()`, `:style()`, `:remove-attr()`, `:remove-class()`) | Android |
| Anti-bloqueurs, popunders en ligne | scriptlets (`##+js(…)`) | Android |

### Scriptlets

Implémentations originales (`crates/nyx-core/src/adfilter/scriptlets.js`),
compatibles avec les noms et alias de uBlock Origin : `abort-on-property-read`
(`aopr`), `abort-on-property-write` (`aopw`), `abort-current-script` (`acs`,
`acis`), `abort-on-stack-trace` (`aost`), `set-constant` (`set`),
`no-window-open-if` (`nowoif`), `prevent-addEventListener` (`aeld`),
`no-setTimeout-if` (`nostif`), `no-setInterval-if` (`nosiif`),
`nano-setInterval-booster` / `nano-setTimeout-booster`, `no-requestAnimationFrame-if`,
`noeval`, `noeval-if`, `json-prune`, `no-fetch-if`, `no-xhr-if`,
`remove-attr` (`ra`), `remove-class` (`rc`), `set-attr`, `remove-node-text`
(`rmnt`), `href-sanitizer`, `refresh-defuser`, `nowebrtc`, `nobab`/`nofab`,
`popads-dummy`, `popads.net`, `set-cookie`, `remove-cookie`,
`set-local-storage-item`, `set-session-storage-item`.
Volontairement absents : les `trusted-*` (écriture de contenu arbitraire).
Un `+js(…)` inconnu est ignoré par le moteur.

### Livraison dans la page (Android)

1. `content.js` : `WebViewCompat.addDocumentStartJavaScript`, tous les cadres.
2. Pont `nyxguard` : `WebViewCompat.addWebMessageListener` (aucune
   `addJavascriptInterface`). Le paquet est calculé pour l'**origine
   réelle** du cadre (fournie par la WebView), jamais pour un hôte déclaré
   par la page ; tailles de messages bornées.
3. Amorçage synchrone : avant chaque navigation principale (et chaque
   `loadUrl` de l'app), les scriptlets de l'hôte visé sont enregistrés en
   début de document pour **son origine seulement** : ils passent avant les
   scripts de la page, et hors CSP. La réponse asynchrone du pont sert aux
   iframes et aux navigations non interceptées (historique).
4. Feuille de style : `adoptedStyleSheets` (non soumise à la CSP, rétablie
   si la page la retire), repli `<style>`.
5. Cache par hôte côté Rust (LRU, 48 hôtes), vidé à chaque nouveau moteur.
6. Jamais sur les pages internes (`appassets.androidplatform.net`,
   `nyx.localhost`), ni sur un site autorisé.

## Listes

Intégrées (hors-ligne, toujours présentes) : **EasyList** et
**EasyPrivacy** (`assets/filterlists/*.txt.gz`, `scripts/update-filterlists.sh`).

Téléchargées à l'exécution par l'app Android (jamais redistribuées dans le
dépôt ni l'APK) — HTTPS uniquement, 6 Mio max par fichier (12 Mio avec ses
`!#include`, résolus dans le même dossier, 24 max), une fois par semaine sur
réseau non facturé à l'usage (tout réseau si jamais téléchargées), ou via
« Mettre à jour les listes ». Analyse sur un fil d'arrière-plan ; en cas
d'échec, le moteur précédent reste en place. Directives `!#if` évaluées
pour Chromium mobile.

| Liste | URL (miroir de repli) | Licence |
|---|---|---|
| uBlock filters (`filters.txt` + inclusions annuelles) | `https://ublockorigin.github.io/uAssets/filters/filters.txt` (`raw.githubusercontent.com/uBlockOrigin/uAssets/master/filters/…`) | GPLv3 |
| uBlock badware risks (malveillance) | `…/filters/badware.txt` | GPLv3 |
| uBlock privacy | `…/filters/privacy.txt` | GPLv3 |
| uBlock quick fixes | `…/filters/quick-fixes.txt` | GPLv3 |
| uBlock unbreak | `…/filters/unbreak.txt` | GPLv3 |
| Peter Lowe's Ad and tracking server list (format ABP) | `https://pgl.yoyo.org/adservers/serverlist.php?hostformat=adblockplus&showintro=0&mimetype=plaintext` | conditions de pgl.yoyo.org (usage libre non commercial ; usage commercial sur autorisation de l'auteur) |
| Online Malicious URL Blocklist (URLhaus, malveillance) | `https://malware-filter.gitlab.io/urlhaus-filter/urlhaus-filter-online.txt` (`urlhaus-filter.pages.dev`) | données URLhaus (abuse.ch) CC0 ; liste malware-filter MIT/CC0 |
| *Strict* : Fanboy's Annoyance List (bandeaux cookies, social, désagréments) | `https://secure.fanboy.co.nz/fanboy-annoyance.txt` (`easylist.to/easylist/fanboy-annoyance.txt`) | GPLv3 / CC BY-SA 3.0 (EasyList) |
| *Strict* : uBlock annoyances — cookies, autres | `…/filters/annoyances-cookies.txt`, `…/filters/annoyances-others.txt` | GPLv3 |
| Intégrées : EasyList, EasyPrivacy | `assets/filterlists/` | GPLv3 / CC BY-SA 3.0 |

Les listes sont des données lues par le moteur, téléchargées depuis leurs
sources officielles sur l'appareil de l'utilisateur. Les scriptlets de Nyx
sont une réécriture indépendante (aucun code de uBlock Origin n'est inclus).

## Cache et mémoire

Le moteur compilé (3 moteurs : principal, popup, malveillance) est
sérialisé dans `cacheDir/nyxguard-engine.dat`, clé = niveau + version de
l'app + taille/date des listes. Mesures (`cargo run --release -p nyx-core
--example adblock_bench -- <dossier de listes>`, poste x86-64 ; compter
×5 à ×10 sur un téléphone milieu de gamme) :

| Listes | Lignes | Construction | Cache sérialisé | Relecture | Requête |
|---|---|---|---|---|---|
| EasyList + EasyPrivacy | 138 k | 0,20 s | 6,4 Mio | 29 ms | ~3 µs |
| + uBlock filters/badware/privacy/quick-fixes/unbreak | 199 k | 0,24 s | 9,2 Mio | 28 ms | ~4 µs |

Pic de mémoire à la construction : +50 Mio de RSS (textes des listes +
structures temporaires), libérés ensuite ; au démarrage suivant, seule la
relecture du cache (≈ taille du fichier) est payée. Paquet cosmétique
d'un site sans règle propre : ~35 Kio de CSS générique, calculé en < 1 ms
puis mis en cache par hôte.

## Réglages (Android)

« Protection contre les pubs » : niveau Standard / Strict (+ désagréments),
« Listes à jour le … », « Mettre à jour les listes », compteurs (page
courante, total). Menu ⋮ → « Autoriser ce site (N bloquées) » : liste
locale (préférences, jamais synchronisée), le site et ses sous-domaines ne
sont plus filtrés (sauf la malveillance).

## Tests

- Rust : `crates/nyx-core/src/adfilter/tests.rs` (popup, document,
  cosmétique, scriptlets, générique, redirections, cache),
  `crates/nyx-ffi/src/guard_api.rs` (bout en bout, liste d'autorisation, LRU).
- Navigateur : `tests/adblock/` (page « streaming » hostile + Playwright,
  décisions du vrai code Rust), cf. son README.

## Windows

`nyx-win` partage le moteur (réseau) et refuse les popups publicitaires
connus (`adblock::is_ad_popup`). **TODO** : filtrage cosmétique et
scriptlets — réutiliser `guard_api::cosmetic_json` / `generic_css` et
`assets/nyxguard/content.js` ; il manque un canal de réponse par cadre
(WebView2 `PostWebMessageAsJson` ne vise que le cadre principal : passer
par `ICoreWebView2Frame` / `FrameCreated`), puis l'amorçage par
`AddScriptToExecuteOnDocumentCreated`. Téléchargement des listes : même
catalogue qu'Android à porter (aujourd'hui EasyList/EasyPrivacy intégrées).

## Risques connus

- Casse de sites : les règles `$document` / domaines entiers sur les
  redirections sans geste peuvent intercepter un parcours légitime
  (connexion tierce, raccourcisseurs) — « Continuer quand même » et
  « Autoriser ce site » existent pour cela. Les fenêtres de connexion
  OAuth en popup s'ouvrent dans un onglet séparé, sans `window.opener`.
- Les scriptlets reçus de façon asynchrone (iframes, retour arrière)
  peuvent arriver après les scripts de la page ; l'amorçage synchrone
  couvre le cadre principal des navigations interceptées.
- Listes tierces : leur contenu change sans revue de Nyx ; les règles CSS
  sont assainies (`{}`, `url(`, `@import` refusés) et les scriptlets
  « trusted » jamais exécutés.
