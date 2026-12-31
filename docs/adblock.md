# NyxGuard — blocage des pubs, popups et redirections

NyxGuard s'appuie sur le moteur `adblock` de Brave (crate Rust, version
0.12, feature `css-validation`), partagé par Android (`nyx-ffi`), Windows
(`nyx-win`) et le desktop (`browser`). Toutes les décisions sont prises en
Rust (`nyx_core::adfilter`, `nyx_core::guard_api`, réexporté par
`nyx_ffi::guard_api`) ; les coquilles ne font que la plomberie.

Hameçonnage, sites sosies, HTTPS d'abord, alertes de téléchargement,
anti-empreinte et pays bloqués : [`securite.md`](securite.md).

## Défenses

| Attaque | Défense | Où |
|---|---|---|
| Requêtes publicitaires / traqueurs | moteur principal (`shouldInterceptRequest`), type déduit de `Sec-Fetch-Dest` puis `Accept` puis extension, source = page de premier niveau | Android, Windows, desktop |
| Script publicitaire attendu par la page | `$redirect=` : réponse neutre (`noop.js`, `1x1.gif`, substituts `adsbygoogle`, `analytics`, `gpt`) | Android, Windows |
| `window.open` / popunder | fenêtres multiples activées ; `onCreateWindow` refuse sans geste, sinon WebView temporaire (JS coupé, rien chargé) pour lire l'URL, vérifiée comme popup (`$popup`, `$document`, domaine publicitaire, malveillance) ; autorisée seulement vers le même site ou le site du lien réellement touché (`popup_allowed`) → onglet d'arrière-plan ; sinon supprimée sans rien ouvrir | Android, Windows (`NewWindowRequested` : geste = `IsUserInitiated`, lien touché signalé par `content.js` ; onglet au premier plan) |
| `window.open` dans une iframe | neutralisé par `assets/nyxguard/content.js` | Android, Windows |
| Redirection sans geste (`location = …`, redirection serveur) vers un autre site | `check_navigation` : règles `$document`/`$popup`, toute règle réseau visant ce document, domaines publicitaires entiers ; navigation **annulée sur place** (la page et la vidéo restent, l'historique ne bouge pas) ; malveillance, hameçonnage, sosie, IP brute : fenêtre par-dessus la page « Rester ici / Continuer quand même » | Android, Windows (`NavigationStarting` annulée ; alerte : barre du chrome) |
| Lien cliqué (geste) vers un autre site | `$popup`, `$document`, `$all` explicites, domaines publicitaires entiers (toucher détourné par un lecteur piégé) et malveillance ; annulé sur place | Android, Windows |
| Stickers (bandeau / vignette collés à l'écran, croix cachée) inconnus des listes | `content.js` (cadre principal) : élément `fixed`/`sticky` < ½ écran portant une iframe d'un autre site (ou `srcdoc` / `blob:` / `data:`) au format pub (≤ 420 × 320) ou un lien vers un autre site autour d'une image avec peu de texte → masqué ; jamais le plein écran, les champs de saisie, `header`/`nav`/`footer` | Android, Windows |
| Tab-under (fenêtre = suite du contenu sur ce site, l'onglet part vers la pub) | `tab_under` : dans les 1,5 s qui suivent une fenêtre ouverte sur un geste, navigation vers un autre site alors que la fenêtre visait ce site-ci et que le lien touché ne mène pas là → annulée sur place ; tant que la cible de la fenêtre n'est pas lue, la navigation est retenue puis rejouée ou annulée. Jamais quand la fenêtre visait un autre site (raccourcisseur, repli de paiement) | Android, Windows (cible de la fenêtre connue tout de suite : rien à retenir) |
| Clics synthétiques (`a.click()`, `dispatchEvent`, `form.submit()` en `_blank`) | `content.js` (tous les cadres) : clic non fiable vers un autre site sur un lien détaché, caché ou en nouvelle fenêtre → refusé ; sauf relais d'un vrai toucher sur ce même lien (FastClick). Iframes `about:blank` empruntées par la page (`contentWindow`) armées à leur tour | Android, Windows |
| Pièges à clic | `content.js` : au toucher (`pointerdown`), lien invisible vers un autre site couvrant l'écran (fixe) ou un lecteur, ou calque vide taillé sur une vidéo / iframe de lecteur hors de la boîte du lecteur → retiré avant le relâcher ; iframe tierce invisible (opacité ≤ 0,1) couvrant ≥ 15 % de l'écran → masquée | Android, Windows |
| Dialogues JS (`alert`/`confirm`/`prompt`, « Quitter la page ? ») | `dialog_allowed` (`onJsAlert`…) : jamais depuis une iframe d'un autre site ; au plus 3 en 10 s ; « Quitter la page ? » une fois par page ; sinon tus (alerte acquittée, confirmation annulée, départ accepté) | Android, Windows (`ScriptDialogOpening`, dialogues natifs coupés, réponse dans la barre du chrome) |
| Historique bourré, Retour piégé | `content.js` (cadre principal) : `pushState` sans geste vers la même page → `replaceState` ; au-delà de 5 sans geste, tous | Android, Windows |
| Presse-papiers (ClickFix) | `content.js` : commande d'exécution (PowerShell, `mshta`, `curl … \| sh`…) copiée par script (`writeText`, `execCommand('copy')`, `setData`) et absente du texte affiché → refusée | Android, Windows |
| Notifications, vibrations | la WebView n'affiche pas de notifications web ; `content.js` répond `denied` tout de suite, `PushManager.subscribe` rejeté, `navigator.vibrate` refusé | Android, Windows |
| WebSocket | invisibles pour `shouldInterceptRequest` : `content.js` soumet chaque ouverture (`websocket_blocked`), fermée si régie | Android, Windows |
| Requêtes des service workers | invisibles pour `shouldInterceptRequest` : `ServiceWorkerClient` → `worker_response` (mêmes règles, `Referer` = page source) | Android ; Windows : `WebResourceRequested` avec toutes les sources (`ICoreWebView2_22`), même décision |
| Racines d'ombre fermées | `content.js` : feuilles de masquage adoptées dans chaque racine `closed` (300 max) | Android, Windows |
| Lecteurs vidéo (IMA, VAST) | substituts `$redirect` : SDK IMA qui répond « aucune pub », VAST / VMAP vides, mp4 / mp3 muets — la vidéo démarre au lieu d'un écran noir | Android, Windows |
| `intent:` / `market:` | jamais vers un autre navigateur : cible web ouverte dans l'onglet après NyxGuard ; sans geste ou depuis une iframe sans geste : supprimé | Android |
| Adresse tapée, favori, lien externe | jamais bloqué par les règles publicitaires ; page d'alerte pleine page pour malveillance, hameçonnage, sosie, IP brute (« Continuer quand même »), pays bloqué et dark web (sans recours) ; HTTPS tenté d'abord | Android, Windows |
| Bannières | filtrage cosmétique : règles du site + génériques complexes livrées d'office, règles génériques par classe/id envoyées au fil de la page (MutationObserver, lots anti-rebond), `$generichide`, filtres procéduraux (`:has-text`, `:upward`, `:matches-css`, `:xpath`…), actions (`:remove()`, `:style()`, `:remove-attr()`, `:remove-class()`) | Android, Windows |
| Anti-bloqueurs, popunders en ligne | scriptlets (`##+js(…)`) | Android, Windows |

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
`set-local-storage-item`, `set-session-storage-item`,
`json-prune-fetch-response`, `json-prune-xhr-response`, `m3u-prune`,
`xml-prune`, `spoof-css`, `prevent-innerHTML`, `prevent-navigation`,
`call-nothrow`, `disable-newtab-links`, `window-close-if`
(`close-window`), `window.name-defuser`, `alert-buster`, `prevent-dialog`,
`prevent-canvas`, `evaldata-prune`, `set-cookie-reload`, `fingerprint2`,
`fingerprint3`, alias `adjust-setTimeout` / `adjust-setInterval`.
Volontairement absents : les `trusted-*` (écriture de contenu arbitraire).
Un `+js(…)` inconnu est ignoré par le moteur.

Substituts `$redirect=` (`crates/nyx-core/src/adfilter/resources.rs`,
fichiers binaires dans `adfilter/redirects/`) : `noop.js`, `noop.txt`,
`noop.html`, `noop.css`, `noop.json`, `empty`, `1x1.gif`, `2x2.png`,
`3x2.png`, `32x32.png`, `noop-0.1s.mp3`, `noop-1s.mp4`, `noop-vast2.xml`,
`noop-vast3.xml`, `noop-vast4.xml`, `noop-vmap1.xml`, `google-ima.js`,
`googlesyndication_adsbygoogle.js`, `googletagservices_gpt.js`,
`google-analytics_analytics.js`, `google-analytics_ga.js`,
`amazon_apstag.js`, `amazon_ads.js`, `doubleclick_instream_ad_status.js`,
`scorecardresearch_beacon.js`, `prebid-ads.js`. Les médias muets sont
générés pour Nyx (ffmpeg, silence / image noire), sans contenu tiers.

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

## Extension de navigateur

NyxGuard existe aussi en extension pour Chrome, Edge, Brave et Firefox
(Manifest V3) : mêmes listes, mêmes règles maison, parades de `content.js`
portées, règles converties en `declarativeNetRequest` à la construction.
Voir [`extension/README.md`](../extension/README.md).

## Listes

Intégrées (hors-ligne, toujours présentes) : **EasyList** et
**EasyPrivacy** (`assets/filterlists/*.txt.gz`, `scripts/update-filterlists.sh`).

Téléchargées à l'exécution, **mêmes listes sur Android et sous Windows**
(jamais redistribuées dans le dépôt, l'APK ni l'installeur). Catalogue,
niveaux et bornes : **une seule source**, `nyx_core::filter_lists`
(`CATALOG`, `Level`) ; Windows le lit directement, Android le reçoit en
JSON par JNI (`NyxCore.guardListCatalog`). HTTPS uniquement, 6 Mio max par fichier (12 Mio avec ses
`!#include`, résolus dans le même dossier, 24 max), une fois par semaine sur
réseau non facturé à l'usage (tout réseau si jamais téléchargées), ou via
« Mettre à jour les listes ». Listes de sécurité (uBlock badware,
URLhaus, phishing-filter) : chaque jour en plus (réseau non facturé, tout
réseau au-delà de 3 jours), vérifié au retour dans l'app. Une liste ajoutée au catalogue par une
mise à jour de Nyx est récupérée sans attendre la semaine (un essai par
jour, mêmes conditions de réseau). Analyse sur un fil d'arrière-plan ; en cas
d'échec, le moteur précédent reste en place. Directives `!#if` évaluées
pour Chromium mobile. Windows : au démarrage (fil `nyx-adfilter`), puis
quand une liste est due (sécurité : chaque jour, pubs : chaque semaine ;
15 min tant qu'une liste n'a jamais pu être téléchargée), ou via
« Mettre à jour les listes » et le changement de niveau ; miroirs essayés
dans l'ordre, réponses gzip acceptées, taille bornée après décompression.

| Liste | URL (miroir de repli) | Licence |
|---|---|---|
| uBlock filters (`filters.txt` + inclusions annuelles) | `https://ublockorigin.github.io/uAssets/filters/filters.txt` (`raw.githubusercontent.com/uBlockOrigin/uAssets/master/filters/…`) | GPLv3 |
| uBlock badware risks (malveillance) | `…/filters/badware.txt` | GPLv3 |
| uBlock privacy | `…/filters/privacy.txt` | GPLv3 |
| uBlock quick fixes | `…/filters/quick-fixes.txt` | GPLv3 |
| uBlock unbreak | `…/filters/unbreak.txt` | GPLv3 |
| Peter Lowe's Ad and tracking server list (format ABP) | `https://pgl.yoyo.org/adservers/serverlist.php?hostformat=adblockplus&showintro=0&mimetype=plaintext` | conditions de pgl.yoyo.org (usage libre non commercial ; usage commercial sur autorisation de l'auteur) |
| AdGuard Mobile Ads (variante syntaxe uBO) | `https://filters.adtidy.org/extension/ublock/filters/11.txt` | GPLv3 (dépôt AdguardTeam/AdguardFilters) |
| AdGuard Popups (popups, popunders, pages de redirection ; variante syntaxe uBO) | `https://filters.adtidy.org/extension/ublock/filters/19.txt` | GPLv3 (dépôt AdguardTeam/AdguardFilters) |
| Phishing URL Blocklist (malware-filter « phishing-filter », hameçonnage ; variante uBlock Origin, deux mises à jour par jour) | `https://malware-filter.gitlab.io/malware-filter/phishing-filter.txt` (miroirs `malware-filter.gitlab.io/phishing-filter/…`, `curbengh.github.io/phishing-filter/…`, `malware-filter.pages.dev`, `phishing-filter.pages.dev`) | liste CC BY-SA 4.0 ; sources OpenPhish (gratuite, conditions OpenPhish) et IPThreat (CC BY-SA 4.0) ; outils du dépôt CC0 / MIT |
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

Windows : même moteur, même cache (`%LOCALAPPDATA%\Nyx\lists\engine.dat`,
clé = version de Nyx + niveau + taille/date des listes ; le format porte
son `MAGIC`). Reconstruction sur le fil `nyx-adfilter`, listes lues puis
**consommées** (`guard_api::build_kinds_owned` : chaque liste devient son
texte sans copie), l'ancien moteur sert jusqu'à l'échange atomique ; pic
mesuré comme ci-dessus, ancien moteur en plus (~10–15 Mio).

## Réglages (Android et Windows)

« Protection contre les pubs » (Android) / section « NyxGuard » des
Paramètres (Windows, `crates/nyx-win/src/bouclier.rs`) : niveau Standard /
Strict (+ désagréments), « Listes à jour le … », « Mettre à jour les
listes » (état poussé en direct à la page ouverte), compteurs (page
courante, total), « Sites autorisés : N » (Windows : liste, retrait un par
un, « Tout réactiver »), lien « Pays bloqués ». Windows ajoute les
protections toujours actives (HTTPS d'abord et ses exceptions « Continuer
en HTTP » de la session, retirables ; alertes de téléchargement ;
anti-empreinte — sans interrupteur, comme sur Android) et l'économie de
données. Menu ⋮ → « Autoriser ce site (N bloquées) » : liste locale
(préférences, jamais synchronisée), le site et ses sous-domaines ne sont
plus filtrés (sauf la malveillance). Préférences Windows :
`%LOCALAPPDATA%\Nyx\nyxguard-prefs.txt` (niveau, économie de données,
compteur total), jamais synchronisées.

Windows, bouclier à côté de la barre d'adresse (comme Brave) : compteur
discret de la page (rafraîchi au plus deux fois par seconde), bulle
« N éléments bloqués », « Autoriser ce site » / « Réactiver NyxGuard »,
« Signaler un problème » (note locale préremplie — adresse, site, compteur,
niveau, date des listes, version —, à copier ; **rien n'est envoyé**),
« Réglages ».

## Tests

- Rust : `crates/nyx-core/src/adfilter/tests.rs` (popup, document,
  cosmétique, scriptlets, générique, redirections, ressources réclamées
  par les listes, cache), `crates/nyx-ffi/src/guard_api.rs` (bout en
  bout, tab-under, dialogues, WebSocket, service workers, liste
  d'autorisation, LRU).
- Navigateur : `tests/adblock/` (page « streaming » hostile + Playwright,
  décisions du vrai code Rust, 19 scénarios offensifs et 11 cas
  légitimes), passe Android et passe Windows (vrai pont
  `guard_bridge.js`, `page_message`, lien touché par `tap`), cf. son README.
- Windows : `crates/nyx-win/src/guard.rs` (canal, secrets, fenêtres,
  navigations, tab-under, dialogues, chargements de l'app, liste
  d'autorisation, amorçage, compteurs), `lists.rs` (catalogue, niveaux,
  échéances, échecs), `adblock.rs` (fil des listes et ses commandes),
  `bouclier.rs` (préférences, section des Paramètres, bulle, note),
  `media.rs`, `menu.rs`, `ipc.rs` ; câblage COM vérifié par
  `cargo clippy --target x86_64-pc-windows-gnu`. Banc du chrome
  `tests/chrome/run.mjs` : bouclier, bulle, section NyxGuard de la vraie
  page des Paramètres.
- Catalogue des techniques et de leur couverture :
  [`adblock-techniques.md`](adblock-techniques.md).

## Windows

`nyx-win` (WebView2) applique les mêmes défenses qu'Android, avec les
mêmes décisions : `nyx_core::guard_api` (déplacé de `nyx-ffi`, que
celui-ci réexporte) et `assets/nyxguard/content.js`, sans politique
dupliquée. La coquille ne fait que la plomberie : `guard.rs` (pur, testé
partout), `webview2.rs` (seul module `unsafe`), `app/guard.rs`.

### Livraison dans la page (Windows)

1. Script de début de document : pont `crates/nyx-win/src/guard_bridge.js`
   puis `content.js`, posés par wry avec `AddScriptToExecuteOnDocumentCreated`
   — sous Windows, ces scripts valent pour **tous les cadres** (iframes
   comprises), quel que soit `for_main_frame_only`.
2. Pont `nyxguard` : objet `postMessage` / évènement `message` au-dessus de
   `chrome.webview`. Page → Nyx : `WebMessageReceived` du cadre principal,
   et de chaque iframe suivie par `FrameCreated` (`ICoreWebView2Frame2`,
   iframes imbriquées par `ICoreWebView2Frame7` si le runtime l'a ; 128
   cadres suivis au plus par onglet). Chaque message est préfixé d'un
   secret de 128 bits tiré par WebView et gardé dans la fermeture du pont :
   un script de la page qui écrit lui-même sur `chrome.webview` est ignoré.
   Nyx → cadre : `PostWebMessageAsString` sur ce cadre seulement, adressé à
   son origine (`secret sortant + origine + \n + paquet`), remis par le
   pont seulement à un document de cette origine.
3. Origine : celle du document émetteur selon WebView2 (`Source`), jamais
   un hôte déclaré par la page ; paquet calculé pour `origine/`, comme
   Android. Protocole : `guard_api::page_message` (le même que le pont
   Android : `init`, `ids`, `ws`, compteurs) + `tap`.
4. Lien touché : WebView2 n'a pas de `HitTestResult`. Quand le pont le
   demande (`taps`, absent sur Android), `content.js` signale au
   `pointerdown` de confiance le lien sous le doigt (`""` hors lien ou
   piège retiré). Sert à `popup_allowed` et `tab_under` (5 s au plus).
5. Amorçage : à chaque navigation principale admise, les scriptlets de
   l'hôte visé sont enregistrés en début de document **pour son origine
   seulement** (un script par onglet, remplacé à la page suivante, retiré
   si le site est autorisé). L'enregistrement est asynchrone : il précède
   en pratique la réponse du serveur ; sinon la réponse `init` du pont
   prend le relais.

### Décisions (Windows)

- Réseau : `WebResourceRequested` → `block_response` (page de premier
  niveau = page engagée de l'onglet), réponses `$redirect` servies par
  `CreateWebResourceResponse` (200, type d'origine), sinon 403.
- Fenêtres : `NewWindowRequested`, fenêtre native toujours refusée.
  Sans geste (`IsUserInitiated`) : rien. Sinon `popup_allowed` (même site,
  ou site du lien touché) puis la politique de navigation habituelle →
  nouvel onglet ; le reste est supprimé sans rien ouvrir, la page n'est
  jamais remplacée. Hors web : seulement les pages internes.
- Navigations décidées par la page : `NavigationStarting` (après la
  politique interne de wry) → `check_navigation` puis `tab_under` dans les
  1,5 s qui suivent une fenêtre tentée ; annulée sur place (`Cancel`), la
  page et la vidéo restent. Malveillance, hameçonnage, sosie, IP brute :
  barre du chrome (texte de `guard_api::alert_text`) avec « Rester ici » /
  « Continuer quand même » (cet hôte, cet onglet), jamais de page de
  remplacement. Chargements de l'app (barre d'adresse, favori, Accueil,
  onglet ouvert par Nyx) : jamais bloqués par les règles publicitaires,
  redirections comprises ; page d'alerte pleine page
  (`nyx://nyxguard/blocked`) pour les sites dangereux, sosies, IP brutes ;
  pays bloqués et dark web refusés partout, historique et rechargements
  compris (cf. [`securite.md`](securite.md)).
- Dialogues : dialogues natifs coupés (`AreDefaultScriptDialogsEnabled`),
  `ScriptDialogOpening` → `dialog_allowed` (fenêtre de 10 s, « Quitter la
  page ? » une fois par document) ; admis : affichés dans la barre du
  chrome (OK / Annuler, champ de saisie pour `prompt()`), le dialogue
  restant retenu par WebView2 jusqu'à la réponse ; tus sinon (alerte
  acquittée, confirmation / saisie annulées, départ accepté). Un dialogue
  d'un onglet en arrière-plan, ou pendant qu'un autre attend, est tu.
- WebSocket : `content.js` (`websocket_blocked`), comme Android.
- Service workers : leurs requêtes passent par `WebResourceRequested`
  (`AddWebResourceRequestedFilterWithRequestSourceKinds`, toutes sources).
- Menu ⋮ : « Autoriser ce site (N bloquées) » / « Réactiver NyxGuard sur
  ce site » — liste locale `%LOCALAPPDATA%\Nyx\nyxguard-allow.txt` (jamais
  synchronisée), même règle qu'Android (sous-domaines compris, sauf la
  malveillance), puis rechargement. Compteur : requêtes, fenêtres,
  navigations, dialogues et défenses en page de la page en cours.
- Gestionnaires COM : retirés à la fermeture de l'onglet (jetons gardés,
  y compris ceux des iframes, raccourcis et console), avant la WebView.

### Limites de WebView2

- `chrome.webview` dans les iframes : dépend du runtime (cadres annoncés
  par `FrameCreated`) ; une iframe sans canal garde les défenses locales
  de `content.js` mais pas le filtrage cosmétique ni ses scriptlets.
  Iframes `about:blank` / `srcdoc` : pas d'origine http(s) côté WebView2,
  pas de paquet (défenses locales seulement).
- Pas de `HitTestResult` : le lien touché vient de la page ; une page
  hostile qui détourne les prototypes DOM avant le toucher peut mentir sur
  ce lien (le geste reste exigé, et le secret empêche d'écrire au canal
  sans passer par `content.js`).
- `window.open()` vide puis rempli : WebView2 annonce `about:blank`, pas la
  cible ; refusé (Android attend la cible dans une WebView temporaire).
  Une fenêtre ouverte n'a jamais de `window.opener` (onglet séparé).
- Tab-under à rebours (navigation lancée AVANT la fenêtre, sur le même
  geste) : pas de retenue de navigation comme sur Android ; l'ordre
  habituel (fenêtre puis navigation) est couvert.
- WebSocket : WebView2 ne les présente pas toujours à
  `WebResourceRequested` ; la défense est celle de `content.js` (messages
  reçus dans les premières millisecondes non couverts).
- Listes : celles d'Android, toutes (cf. « Listes » : même catalogue
  `nyx_core::filter_lists`, transport `ureq` rustls + gzip, HTTPS
  seulement) dans `%LOCALAPPDATA%\Nyx\lists\`. Pas de notion de réseau
  facturé à l'usage : les listes sont vérifiées sur tout réseau.

## Vidéo et streaming (Windows)

`crates/nyx-win/src/media.rs` (pur, testé), `app/bouclier.rs`,
`webview2.rs`. Au niveau d'Android :

| Fonction | Windows (WebView2) | Android |
|---|---|---|
| Défenses du lecteur (IMA / VAST, `m3u-prune`, pièges à clic, appâts) | même `content.js`, mêmes ressources de scriptlets ; colonne Windows du banc | idem |
| Vidéo en incrustation | ⋮ › « Vidéo en incrustation » : `crates/nyx-win/src/pip.js` exécuté dans le cadre principal (API standard `requestPictureInPicture`, vidéo qui joue sinon la plus grande) ; `disablePictureInPicture` posé par la page levé **seulement** sur cette action ; si Chromium exige un geste dans la page, le clic suivant (10 s) la lance ; même commande = sortie. Vidéo d'une iframe d'un autre site : hors d'atteinte (son propre bouton reste) | miniature automatique au bouton d'accueil (`VideoPip.kt`) |
| Lecteur sans pub | — | Lecteur Nyx : flux direct (HLS, DASH, MP4, WebM) vu par la page, lu par Media3 ExoPlayer hors de la page, sans cookies ; jamais DRM ni YouTube (`LecteurNyx.kt`, cf. `android/README.md`) |
| Plein écran HTML | `ContainsFullScreenElementChanged` : chrome retiré, fenêtre en plein écran, onglet sur toute la fenêtre ; Échap (`AcceleratorKeyPressed`, jamais retenue) ou tout autre raccourci en sort | vue plein écran de la WebView |
| Touches multimédia, commandes multimédia de Windows (SMTC) | Media Session API gérée par Chromium ; `--enable-features=HardwareMediaKeyHandling` ; rien dans Nyx ne coupe `navigator.mediaSession` | notification média du système |
| Son en arrière-plan | jamais suspendu : aucun `TrySuspend`, fenêtre réduite ignorée par la mise en page, onglets cachés seulement masqués (`IsVisible`) | idem (service de lecture) |
| Lecture automatique | `--autoplay-policy=document-user-activation-required` : avec le son seulement après une interaction avec la page (une vidéo muette peut démarrer) ; permission `Autoplay` laissée au runtime | `mediaPlaybackRequiresUserGesture` |
| Économie de données | Paramètres › NyxGuard : images refusées par le filtre réseau (contexte `IMAGE`, `nyx_core::datasaver`), `assets/datasaver/datasaver.js` (cadres à cliquer, vidéos sans lecture automatique) par le pont `nyxdatasaver` de `guard_bridge.js` (préfixe « D » sur le même canal secret) ; pas de « seulement sur données mobiles » (PC) | `DataSaver.kt`, même script |
| DRM (Netflix, Prime Video…) | PlayReady pris en charge par le runtime WebView2 (Widevine selon le runtime installé) ; Nyx ne pose aucune CSP sur les pages web et ne refuse pas les permissions inconnues (`Other` → décision du runtime) : rien ne bloque `protected-media` | Widevine de la WebView |

Limites : WebView2 n'a pas de miniature automatique quand on quitte la
fenêtre (l'incrustation reste une commande) ; un runtime qui refuse
l'incrustation (`pictureInPictureEnabled` faux, politique de la page)
donne « Incrustation indisponible sur cette page ».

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
- Défenses en page (`content.js`) : heuristiques volontairement étroites,
  chacune couverte par un cas légitime au banc. Cas limites connus : un
  lien externe invisible posé sur un lecteur est retiré (un lien « Voir
  sur … » visible ne l'est pas) ; un site qui, sans geste, ajoute plus de
  5 entrées d'historique les voit devenir des remplacements ; une
  bibliothèque qui « clique » par script un lien externe caché est
  refusée ; une confirmation JS répétée plus de 3 fois en 10 s est tue ;
  « Quitter la page ? » n'est montré qu'une fois par page.
- Les iframes ne peuvent toujours pas ouvrir de fenêtre (`window.open`
  neutralisé dans les sous-cadres) : un bouton de connexion tierce en
  iframe qui ouvre une fenêtre (certains « Se connecter avec … ») ne
  s'ouvre pas — « Autoriser ce site » le rétablit.
- Windows : les dialogues JS admis s'affichent dans la barre du chrome
  (non modale) au lieu d'une boîte native ; ceux d'un onglet en
  arrière-plan sont tus. `window.open()` vide puis rempli (certains
  paiements / connexions) n'ouvre plus d'onglet vide : « Autoriser ce
  site » ne le rétablit pas (cible inconnue de WebView2).
- Navigation retenue (tab-under) : rejouée par `loadUrl` une fois la
  cible de la fenêtre lue (au pire 4 s) ; le `Referer` d'origine est
  perdu pour cette seule navigation.
