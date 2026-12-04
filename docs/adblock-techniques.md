# NyxGuard — catalogue des techniques publicitaires et anti-bloqueurs

État de l'art (2024–2026) des techniques employées par les sites agressifs
(streaming, téléchargement, raccourcisseurs) et par les régies, avec, pour
chacune : son fonctionnement, les parades connues (uBlock Origin, AdGuard,
Brave), ce que faisait NyxGuard **avant** ce travail, ce qu'il fait
**maintenant**, et ce qui reste. Les défenses elles-mêmes sont décrites
dans [`adblock.md`](adblock.md) ; le banc qui les prouve dans
[`tests/adblock/`](../tests/adblock/README.md).

Plateformes : les colonnes décrivent Android ; Windows (WebView2)
applique les mêmes défenses avec les mêmes décisions Rust et le même
`content.js` (passe « Windows » du banc), à quelques limites près de
WebView2 détaillées dans [`adblock.md`](adblock.md#limites-de-webview2)
(`window.open()` vide, tab-under à rebours, canal des iframes selon le
runtime). Les listes téléchargées sont désormais les mêmes sur les deux
plateformes (catalogue partagé `nyx_core::filter_lists`, niveaux Standard
et Strict) ; les défenses du lecteur vidéo (substituts IMA / VAST,
`m3u-prune`, pièges à clic) passent par le même `content.js` et les mêmes
ressources de scriptlets, vérifiées par la colonne Windows du banc.

Légende : ✅ couvert · ◐ partiel · ✗ non couvert.
« uBO » = uBlock Origin, « AG » = AdGuard. Les numéros `[n]` renvoient aux
sources en fin de document.

## Bilan

| | Techniques | ✅ avant | ✅ maintenant | ◐ maintenant | ✗ maintenant |
|---|---|---|---|---|---|
| Popups, popunders, tab-under | 10 | 4 | 9 | 1 | 0 |
| Calques et pièges à clic | 3 | 0 | 2 | 1 | 0 |
| Pubs dans le lecteur vidéo | 4 | 1 | 3 | 1 | 0 |
| Pubs affichées (bannières, stickers, vignettes) | 3 | 3 | 3 | 0 | 0 |
| Arnaques, notifications, abus d'API | 8 | 3 | 7 | 1 | 0 |
| Redirections et historique | 3 | 1 | 1 | 2 | 0 |
| Anti-bloqueurs et réinsertion | 7 | 2 | 5 | 2 | 0 |
| Contournement du filtrage | 7 | 2 | 4 | 3 | 0 |
| **Total** | **45** | **16** | **34** | **11** | **0** |

Aucune technique n'est laissée sans parade ; les 11 « partielles » le
restent par choix (heuristique trop risquée pour des sites légitimes) ou
par limite de la plateforme (WebView), détaillé dans chaque ligne.

## 1. Popups, popunders, tab-under

| Technique | Fonctionnement | Parades connues | Avant | Maintenant | Reste |
|---|---|---|---|---|---|
| Popunder au clic n'importe où | Écouteur `click` sur `document` (PopAds, PopCash, Adsterra, ExoClick [7]) : premier toucher → `window.open(régie)`, souvent derrière l'onglet | uBO : `$popup`, `+js(nowoif)`, `popads.net.js` [1] ; AG Popups filter [12] ; bloqueur de popups du navigateur | ✅ `onCreateWindow` : geste exigé, cible lue dans une WebView temporaire, ouverte seulement vers le même site ou le site du lien touché (`popup_allowed`) | ✅ + liste AdGuard Popups | — |
| Lien créé et « cliqué » par script | `a = createElement('a'); a.target='_blank'; a.click()` (ou `dispatchEvent(new MouseEvent('click'))`) pendant le toucher : l'activation de l'utilisateur est réutilisée [5][6] | uBO : `nowoif` ne voit pas ce chemin ; extensions « No Popunder » qui bloquent `a[target=_blank]` synthétiques [8] | ◐ refusé par `popup_allowed` (aucun lien touché) | ✅ `content.js` : clic non fiable (`!isTrusted`) vers un autre site sur un lien détaché, caché ou en nouvelle fenêtre → refusé avant d'atteindre la WebView ; relais FastClick du même lien permis | — |
| Calque `<a target=_blank>` transparent | Lien invisible plein écran ou posé sur le lecteur : le toucher « réel » vise ce lien | uBO : règles cosmétiques au cas par cas ; AG Popup Blocker : observateurs de calques [8] | ✗ le HitTest d'Android renvoie le lien piège : `popup_allowed` l'autorisait | ✅ retiré au premier toucher (`pointerdown`), le toucher suivant atteint la vidéo | — |
| `form.submit()` vers `_blank` | Formulaire GET/POST vers la régie, cible nouvelle fenêtre | uBO : `$popup` sur l'URL d'arrivée | ◐ Kotlin | ✅ `submit` / `requestSubmit` refusés si cible nouvelle fenêtre vers un autre site (Chromium ignore déjà les formulaires détachés) | — |
| `about:blank` puis `location` / `document.write` | Fenêtre vide ouverte au toucher, remplie ensuite (masque l'URL au bloqueur) | uBO : `nowoif` (motif vide) | ✅ la WebView temporaire attend la vraie cible (4 s max), JS coupé | ✅ | — |
| `window.opener` | La fenêtre ouverte renvoie l'onglet d'origine vers une pub | navigateurs : `noopener` par défaut pour `_blank` | ✅ onglet séparé, sans `opener` | ✅ | — |
| `window.open` « vierge » d'une iframe | `iframe.contentWindow.open` d'une iframe `about:blank` créée par la page : fonction intacte, hors des hooks | AG Popup Blocker : arme les fenêtres enfants [8] | ◐ Kotlin seulement | ✅ `contentWindow` / `contentDocument` arment l'iframe (window.open, click, submit) | accès par `window.frames[i]` non armé (Kotlin reste) |
| `window.open` depuis une iframe de régie | Iframe tierce qui ouvre une fenêtre | uBO : `nowoif` par site | ✅ neutralisé dans tous les sous-cadres | ✅ | — |
| Tab-under | Même geste : fenêtre = la suite du contenu (même site), l'onglet part vers la pub [4][9] | Chrome : *TabUnderNavigationThrottle* — dans `//chrome`, **absent de la WebView** [4] | ✗ régie inconnue des listes : navigation suivie | ✅ `tab_under` : navigation vers un autre site juste après une fenêtre vers ce site-ci, hors lien touché → annulée sur place (retenue le temps de lire la cible) | — |
| Repli `if (!w) location = pub` | Popup refusé → redirection de l'onglet | uBO `$popup`/`$document`, AG Popups | ◐ régies connues | ◐ + AdGuard Popups, Mobile Ads | régie inconnue sans geste : impossible à distinguer d'une redirection légitime (connexion, paiement) |

## 2. Calques et pièges à clic

| Technique | Fonctionnement | Parades connues | Avant | Maintenant | Reste |
|---|---|---|---|---|---|
| Calque vide sur le lecteur | `div` transparent (z-index max) posé sur la vidéo, écouteur `click` → `window.open` ; retiré après le 1er clic | uBO : `+js(aeld, click, …)`, règles par site ; AG : `overlay-buster` (expérimental) [1] | ◐ popup refusé, mais toucher avalé (la vidéo ne démarre pas) | ✅ retiré au toucher si vide, taillé sur la vidéo (≥ 60 %, ≤ 2,5 × sa surface) et hors de la boîte du lecteur | — |
| Iframe tierce invisible étirée | `<iframe>` d'une régie, `opacity:0`, plein écran | uBO : `$subdocument` sur la régie | ✗ (régie inconnue) | ✅ masquée dès qu'elle apparaît (autre site / srcdoc / blob / data, ≥ 15 % de l'écran, opacité ≤ 0,1) | — |
| Calque injecté dans la boîte du lecteur | Même piège, mais voisin direct de la vidéo | règles par site | ◐ | ◐ jamais retiré (indiscernable des contrôles du lecteur) ; le popup reste refusé par Kotlin | un toucher avalé |

## 3. Pubs dans le lecteur vidéo

| Technique | Fonctionnement | Parades connues | Avant | Maintenant | Reste |
|---|---|---|---|---|---|
| VAST / VPAID / IMA (préroll) | `ima3.js` + XML VAST ; lecteurs JW Player, video.js-ima, Clappr | uBO : `$redirect=google-ima.js`, `noop-vast*.xml`, `noop-1s.mp4` [1] | ◐ bloqué : certains lecteurs restent noirs ou en erreur | ✅ substituts : SDK IMA qui répond « aucune pub » (le lecteur lance la vidéo), VAST / VMAP vides, mp4 / mp3 muets, PNG transparents | — |
| Plugins pub des lecteurs | Config `advertising` de JW Player, `videojs-contrib-ads` | uBO : `json-prune`, `set-constant`, `xml-prune` [1] | ◐ `json-prune` seul | ✅ + `json-prune-fetch-response`, `json-prune-xhr-response`, `xml-prune`, `prevent-innerHTML`, `call-nothrow` | dépend des règles des listes |
| Insertion côté serveur (SSAI, HLS / DASH) | Segments pub cousus dans le `.m3u8` (`#EXT-X-DISCONTINUITY`) ou une `Period` MPD [14][15] | uBO : `m3u-prune`, `xml-prune` ; Twitch / YouTube : course permanente | ✗ | ◐ `m3u-prune` / `xml-prune` réécrivent fetch et XHR | flux chiffrés / segments indiscernables ; pas de règle générique possible |
| Pub HTML par-dessus la vidéo (non linéaire) | Bandeau ou bouton « Skip » factice dans le lecteur | règles cosmétiques | ✅ | ✅ | — |

## 4. Pubs affichées

| Technique | Fonctionnement | Parades connues | Avant | Maintenant | Reste |
|---|---|---|---|---|---|
| Bannières (classes / ids / régies) | `.ad-slot`, `#ad`, iframes de régie | listes EasyList, uBO, AG | ✅ réseau + cosmétique générique et spécifique + procédural | ✅ + AdGuard Mobile Ads | — |
| Stickers / pubs ancrées | Bandeau `fixed` / `sticky`, croix minuscule ou cachée | listes ; uBO : `:matches-css(position: fixed)` | ✅ heuristique anti-stickers | ✅ + iframes `srcdoc` / `blob:` / `data:` reconnues | — |
| Interstitiel / vignette AdSense (`#google_vignette`) | Pub plein écran entre deux pages, ajoute `#google_vignette` à l'URL [16] | EasyList : `pagead2.googlesyndication.com` | ✅ réseau | ✅ | — |

## 5. Arnaques, notifications, abus d'API

| Technique | Fonctionnement | Parades connues | Avant | Maintenant | Reste |
|---|---|---|---|---|---|
| Spam de notifications push | Page « Cliquez sur Autoriser » → `Notification.requestPermission` | navigateurs : invites silencieuses ; uBO annoyances | ✅ de fait : la WebView n'implémente pas les notifications web [10] | ✅ refus immédiat explicite (`denied`), `PushManager.subscribe` rejeté | — |
| Fausses pages « téléphone infecté » | Redirection vers une page d'arnaque : alertes, vibrations, plein écran | uBO badware, URLhaus | ◐ listes de malveillance | ✅ listes + dialogues taris + vibrations coupées + redirections bloquées | — |
| Dialogues en boucle | `alert` / `confirm` répétés, impossibles à fermer (pas de case « empêcher d'autres dialogues » dans la WebView) | uBO : `alert-buster`, `prevent-dialog` (2026) [1][2] | ✗ dialogues WebView par défaut | ✅ `dialog_allowed` : jamais depuis une iframe d'un autre site ; au plus 3 en 10 s | — |
| Piège « Quitter la page ? » | `beforeunload` qui retient l'utilisateur | navigateurs : geste exigé | ✗ | ✅ une seule fois par page | — |
| ClickFix (faux CAPTCHA, presse-papiers) | Script qui copie une commande PowerShell / `curl \| sh` et demande de la coller [17][18][19] ; ×3 en mars 2025 via les régies | Malwarebytes Browser Guard : alerte à l'écriture du presse-papiers | ✗ | ✅ commande d'exécution copiée par script et absente de la page → refusée (une doc qui montre sa commande reste libre) | — |
| Vibrations | `navigator.vibrate` des pages d'arnaque | — | ✅ de fait (pas de permission `VIBRATE`) | ✅ refus explicite | — |
| Plein écran abusif | `requestFullscreen` au premier toucher sur une page d'arnaque | Blink : geste exigé, `allow=fullscreen` pour les iframes | ◐ | ◐ inchangé ; le bouton Retour quitte toujours le plein écran | pas d'heuristique (casserait lecteurs et jeux) |
| Audio en lecture automatique | Pub vidéo sonore au chargement | navigateurs : politique d'autoplay | ✅ `mediaPlaybackRequiresUserGesture` | ✅ | — |

## 6. Redirections et historique

| Technique | Fonctionnement | Parades connues | Avant | Maintenant | Reste |
|---|---|---|---|---|---|
| Redirection sans geste (`location`, `meta refresh`, serveur) | Après quelques secondes, l'onglet part vers une régie | uBO : `$document`, `refresh-defuser`, `prevent-navigation` (2025) | ✅ régies connues, annulée sur place | ◐ + `prevent-navigation`, AdGuard Popups | régie inconnue : indiscernable d'une redirection légitime |
| Bourrage d'historique / Retour piégé | `pushState` en boucle sans geste, `popstate` → pub [3][11] | Chromium : entrées sans activation sautées par Retour [3] ; Google : pénalité de recherche (2026) [11] | ◐ intervention Chromium seulement | ✅ `pushState` sans geste sur la même page → remplacement ; au-delà de 5 sans geste, tous | `location.hash = …` en boucle (non interceptable) |
| Redirection au Retour (`popstate`) | Le retour déclenche `location = pub` | listes | ◐ | ◐ régies connues ; l'historique bourré n'existe plus | régie inconnue |

## 7. Anti-bloqueurs et réinsertion

| Technique | Fonctionnement | Parades connues | Avant | Maintenant | Reste |
|---|---|---|---|---|---|
| Appât DOM + `offsetHeight` / `getComputedStyle` | `div.adsbox` masqué par le bloqueur → mur [20][21] | uBO : `spoof-css`, exceptions `#@#` | ◐ exceptions seules | ✅ `spoof-css` | — |
| Script appât (`ads.js`, `prebid-ads.js`) | Variable posée par un faux script de pub | uBO : `$redirect`, `set-constant` | ✅ | ✅ + `prebid-ads.js` | — |
| BlockAdBlock / FuckAdBlock | Bibliothèques de détection | uBO : `nobab`, `nofab` | ✅ | ✅ | — |
| Réinsertion (Ad-Shield, Admiral) | Script obfusqué en ligne, domaines tournants, pubs redessinées (canvas, `innerHTML`) [22][23] | uBO : filtres dédiés (`acs`, `aost`, `prevent-innerHTML`, `prevent-canvas`, `json-prune-*`) | ◐ | ◐ scriptlets disponibles, règles des listes uBO / AG appliquées | course permanente, sans heuristique générique sûre |
| Pubs par WebSocket | Régie qui pousse ses pubs par `wss://` (contournait `webRequest`) [24] | uBO : `$websocket` | ✗ la WebView ne présente pas les WebSocket à `shouldInterceptRequest` | ✅ chaque ouverture soumise au moteur, fermée si régie | messages reçus avant la réponse (quelques ms) |
| Pubs servies par un service worker | Requêtes émises par le worker (ou relayées par lui) | extensions : vues par `webRequest` | ✗ invisibles pour `shouldInterceptRequest` | ✅ `ServiceWorkerClient` : même décision que les sous-ressources (`Referer` = page source) | — |
| Script en ligne obfusqué | Code de pub dans la page même, noms aléatoires | uBO : `acs`, `aost`, `noeval-if` | ◐ | ◐ inchangé (listes) | — |

## 8. Contournement du filtrage

| Technique | Fonctionnement | Parades connues | Avant | Maintenant | Reste |
|---|---|---|---|---|---|
| CNAME cloaking | Sous-domaine du site, alias DNS vers la régie [25][26] | uBO Firefox (`browser.dns`), Brave (résolution) | ◐ listes de traqueurs déguisés (EasyPrivacy, uBO privacy) | ◐ inchangé | la WebView n'expose pas le DNS |
| Pubs servies par le site lui-même | `/static/x.js` du même domaine | règles par chemin, cosmétique | ◐ | ◐ inchangé (listes + heuristiques d'affichage) | — |
| Racine d'ombre fermée | Pub dans `attachShadow({mode:'closed'})`, hors de portée des sélecteurs [27][28] | ABP : racines forcées ouvertes ; Firefox : accès extension | ✗ | ✅ feuille de masquage adoptée dans chaque racine fermée (300 max) | racines ouvertes non traitées (coût de style sur les sites à composants) |
| Classes aléatoires | Noms changés à chaque chargement | uBO : procéduraux (`:has-text`, `:matches-css`, `:upward`) | ✅ procéduraux + heuristiques indépendantes des noms | ✅ | — |
| Iframes `srcdoc` / `blob:` / `data:` | Pub fabriquée sur place, sans URL de régie | uBO : `$csp`, cosmétique | ◐ sous-ressources filtrées | ✅ reconnues par les heuristiques (stickers, iframes invisibles) ; iframes `about:blank` armées | — |
| Faux boutons « Télécharger » / « Regarder » | Gros bouton vers une régie au lieu du fichier | uBO : filtres de site | ◐ lien vers régie connue annulé sur place (`check_navigation` avec geste) | ◐ + pièges invisibles retirés, AdGuard Popups | aucune heuristique générique : les vrais miroirs de téléchargement sont aussi « ailleurs » |
| Chaînes de malvertising | Régie → redirection → arnaque / ClickFix [17] | uBO badware, URLhaus | ✅ listes de malveillance | ✅ + ClickFix | — |

## Sources

1. uBlock Origin — Resources Library : <https://github.com/gorhill/uBlock/wiki/Resources-Library>
2. uBlock Origin — journal des versions (ajout de `prevent-dialog`, `prevent-navigation`) : <https://www.softpedia.com/progChangelog/uBlock-Origin-Chrome-Changelog-255181.html>
3. Chromium — History manipulation intervention : <https://chromium.googlesource.com/chromium/src/+/127.0.6533.99/docs/history_manipulation_intervention.md>
4. Chromium — TabUnderNavigationThrottle (`//chrome`) : <https://chromium.googlesource.com/chromium/src/+/HEAD/chrome/browser/ui/blocked_content/tab_under_navigation_throttle.h>
5. Mozilla bug 1879820 — consommer l'activation à l'ouverture d'un lien `_blank` : <https://bugzilla.mozilla.org/show_bug.cgi?id=1879820>
6. blink-dev — « Initiating main frame navigations consumes a user gesture » : <https://groups.google.com/a/chromium.org/g/blink-dev/c/kPli8ZCUeok/m/WgB3iRpJBAAJ>
7. ExoClick — exemples de popunders pour éditeurs : <https://docs.exoclick.com/docs/tutorials/publishers-tutorials/popunder-redirect-examples/>
8. AdGuard Popup Blocker v2.1 : <https://adguard.com/en/blog/adguard-popup-blocker-v2-1.html> ; extension « No Popunder » : <https://chromewebstore.google.com/detail/egnfpcniepjchocifgegplahbgmnhojn>
9. ghacks — « Chrome to get tab-under blocker » : <https://www.ghacks.net/?p=137661>
10. Pushpad — Web Push et WebView Android : <https://pushpad.xyz/blog/can-i-use-the-web-push-api-with-hybrid-mobile-apps>
11. Google Search Central — « back button hijacking » (2026) : <https://developers.google.com/search/blog/2026/04/back-button-hijacking>
12. AdGuard — filtres (Mobile Ads, Popups) : <https://adguard.com/kb/general/adguard-ad-filters/> ; dépôt (GPL-3.0) : <https://github.com/AdguardTeam/AdguardFilters>
13. Brave — adblock-resources : <https://github.com/brave/adblock-resources>
14. AdGuard — insertion côté serveur sur YouTube : <https://adguard.com/en/blog/youtube-server-side-ad-insertion.html>
15. uAssets — segments pub Twitch (HLS) : <https://github.com/uBlockOrigin/uAssets/issues/5184>
16. Clickio — vignettes AdSense : <https://docs.clickio.com/books/google-adsense-guide/page/how-to-disable-vignette-ads-in-adsense>
17. Splunk — faux CAPTCHA / ClickFix : <https://www.splunk.com/en_us/blog/security/unveiling-fake-captcha-clickfix-attacks.html> ; Media Trust (×3 en mars 2025) : <https://mediatrust.com/named-threats/clickfix-captcha-backdoor-malware-2025/>
18. Malwarebytes — faux CAPTCHA avec tutoriels vidéo (nov. 2025) : <https://www.malwarebytes.com/fr/blog/news/2025/11/fake-captcha-sites-now-have-tutorial-videos-to-help-victims-install-malware>
19. Huntress — évolution de ClickFix : <https://www.huntress.com/blog/the-evolving-tradecraft-of-clickfix>
20. S. Murdoch — « Adblocking and counter-blocking », FOCI'16 : <https://www.cl.cam.ac.uk/%7esjm217/talks/foci16adblocking.pdf>
21. Iqbal, Shafiq, Qian — « The Ad Wars », IMC'17 : <https://arxiv.org/pdf/1705.08568.pdf>
22. Ad-Shield — réinsertion : <https://www.ad-shield.io/blog/what-makes-ad-shield-different-for-adblock-recovery>
23. Admiral — réinsertion vs. dialogue : <https://blog.getadmiral.com/adblock-recovery-ad-reinsertion-vs-engaging-adblock-visitors>
24. Bashir et al. — « How Tracking Companies Circumvent Ad Blockers Using WebSockets », IMC'18 : <https://sajjadium.netlify.app/files/imc2018websockets_paper.pdf>
25. APNIC — CNAME cloaking : <https://blog.apnic.net/2020/08/04/characterizing-cname-cloaking-based-tracking/>
26. Brave — « Fighting CNAME trickery » : <https://brave.com/privacy-updates/6-cname-trickery/>
27. Mozilla bug 1439153 — racines d'ombre fermées et extensions : <https://bugzilla.mozilla.org/show_bug.cgi?id=1439153>
28. UCSD — évasion du filtrage cosmétique, CCS'25 : <https://cseweb.ucsd.edu/~snoeren/papers/local-ccs25.pdf>
