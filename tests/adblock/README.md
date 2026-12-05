# Banc NyxGuard (pubs, popups, redirections, anti-bloqueur)

`stream.html` imite un site de streaming agressif. Scénarios offensifs
(détail en tête du fichier) : popunder au clic, redirection sans geste,
iframe de régie, iframe tierce qui tente `window.open`, bannières
(classe/id génériques, règle du site, `:has-text`, insertion tardive),
mur anti-bloqueur, popunder piloté par une config en ligne, stickers
(iframe tierce, lien-image, iframe `srcdoc`), clics synthétiques
(`a.click()` / `dispatchEvent` d'un lien détaché, `form.submit()` en
`_blank`, lien caché), tab-under, pièges à clic (lien invisible plein
écran, calque vide sur la vidéo, iframe tierce invisible), historique
bourré, ClickFix, boucle d'alertes, notifications et vibrations,
WebSocket de régie, segments pub HLS, SDK IMA, appât lu par
`getComputedStyle`, pub dans une racine d'ombre fermée.

Cas légitimes qui doivent continuer de marcher : lien externe touché,
fenêtre de connexion du même site, destination d'un raccourcisseur de
liens (pub en fenêtre, vraie page dans l'onglet), lien relayé par
FastClick, lien-carte d'un agrégateur, calque de contrôle d'un lecteur,
fond transparent d'un menu au-dessus de la vidéo, commande de
documentation copiée, historique sur geste, premières alertes, WebSocket
du site, deuxième toucher sur la vidéo.

`filters.txt` contient les règles correspondantes (syntaxe uBlock Origin).

`run.mjs` charge la page dans Chrome via Playwright, quatre fois :
sans protection, réseau seul (NyxGuard ≤ 0.5), NyxGuard renforcé comme
sur Android, puis comme sous Windows. Les
décisions viennent du **vrai code Rust** (`nyx_ffi::guard_api`, exemple
`guard_oracle`) : `block_response` (avec réponses `$redirect`),
`check_navigation` puis `tab_under`, `popup_allowed` (avec le lien
réellement touché, comme `HitTestResult`), `dialog_allowed`,
`websocket_blocked`, cosmétique et scriptlets. `assets/nyxguard/content.js`
est injecté en début de document avec un pont `nyxguard` simulé (comme
`addWebMessageListener`), et les scriptlets du cadre principal sont
amorcés avant la page (comme `addDocumentStartJavaScript` par hôte). Les
touchers sont de vrais clics (`page.mouse`).

Passe Windows : `nyxguard` vient du vrai pont
`crates/nyx-win/src/guard_bridge.js` posé sur un `chrome.webview` simulé
(messages préfixés du secret de la WebView, réponses adressées à
l'origine du cadre émetteur, décisions par `guard_api::page_message`
comme dans `nyx-win`), et le lien touché vient des messages `tap` de
`content.js` (WebView2 n'a pas de `HitTestResult`). Les deux passes
renforcées doivent réussir les mêmes contrôles.

Les canaux du banc (pont, harnais) passent par des requêtes interceptées
(`https://*.nyx.invalid`) et non par `exposeBinding` / `routeWebSocket` :
Playwright rejoue leurs réponses dans la page avec un « geste » fictif
(activation utilisateur) qui fausserait popups et historique.

```sh
NODE_PATH=$(npm root -g) node tests/adblock/run.mjs   # CHROME_PATH=… si besoin ; NYX_DEBUG=1 : console des pages
```

Code de sortie 0 si toutes les défenses tiennent ET qu'aucun cas légitime
ne casse. Résultat de référence :

| Mesure | Sans protection | NyxGuard 0.5 (réseau seul) | NyxGuard renforcé (Android) | NyxGuard renforcé (Windows) |
|---|---|---|---|---|
| Requêtes publicitaires chargées | 5 | 3 | 0 | 0 |
| Requêtes bloquées / substituées (réseau) | 0 | 3 | 3 | 3 |
| Fenêtres de pub tentées / chargées | 8 / 8 | 5 / 5 | 2 / 0 | 2 / 0 |
| Clics synthétiques arrivés au navigateur | 3 | 0 | 0 | 0 |
| Navigations vers une pub suivies / bloquées | 3 / 0 | 1 / 0 | 0 / 2 | 0 / 2 |
| `window.open` d'iframe | ouvert | ouvert | refusé | refusé |
| Bannières visibles (stickers, srcdoc, ombre fermée) | 10 / 10 | 10 / 10 | 0 / 10 | 0 / 10 |
| Pièges à clic neutralisés (lien plein écran, calque sur la vidéo, iframe invisible) | 0 / 3 | 0 / 3 | 3 / 3 | 3 / 3 |
| Clics captés par le calque piège | 2 | 2 | 0 | 0 |
| Mur anti-bloqueur (`ads.js` / appât `getComputedStyle`) | non / non | **oui** / non | non / non | non / non |
| Config popunder (popMagic) | armée | armée | neutralisée | neutralisée |
| Historique après 10 `pushState` sans geste | 12 | 12 | 2 | 2 |
| Commande ClickFix copiée | oui | non¹ | non | non |
| Dialogues montrés / tus (boucle de 6) | 6 / 0 | 6 / 0 | 3 / 3 | 3 / 3 |
| Notifications / vibration | en attente / vibre | en attente / —¹ | refusées / refusée | refusées / refusée |
| Messages WebSocket de la régie | 1 | 1 | 0 | 0 |
| Segments pub HLS (fetch / XHR) | 2 / 2 | 2 / 2 | 0 / 0 | 0 / 0 |
| Lecteur IMA | pub | vidéo | vidéo | vidéo |
| Légitime : fenêtres ouvertes (connexion, liens touchés, FastClick, carte, contenu HD) | 5 / 5 | 0 / 5¹ | 5 / 5 | 5 / 5 |
| Légitime : destination d'un raccourcisseur suivie | oui | non¹ | oui | oui |
| Légitime : copie de doc / historique sur geste / WebSocket du site / 2ᵉ toucher vidéo | oui / non² / oui / non² | non¹ / non¹ / oui / non¹ | oui / oui / oui / oui | oui / oui / oui / oui |
| Contenu légitime intact | oui | non¹ | oui | oui |
| URL finale | casino | casino | page d'origine | page d'origine |

¹ NyxGuard 0.5 : le mur anti-bloqueur recouvre la page, les touchers
suivants ne l'atteignent plus. ² Sans protection : touchers perturbés
par les pubs de la page (calque piège, popunders), mesure non pertinente.

Ouverture manuelle (sans les hôtes `*.example`) : `python3 -m http.server`
dans ce dossier puis `http://<ip>:8000/stream.html` depuis Nyx Android.

## Pack « sûreté & défense »

Après les quatre passes, `runSafety` vérifie (vraies décisions Rust de
l'oracle, `phishing.txt` chargée comme liste d'hameçonnage) :

- verdicts d'adresse : hameçonnage, sosies (punycode `xn--pypal-4ve.com`,
  `paypa1.com`, domaine de marque en sous-domaine, marque collée),
  pays bloqués (`.ru`, `.рф`), dark web (`.onion`, passerelle
  `*.onion.ws`), IP publique brute — et des noms légitimes qui doivent
  rester muets (`paypal.com`, `impots.gouv.fr`, `société.fr`,
  `日本語.jp`, LAN) ;
- HTTPS d'abord : public tenté en https, réseau local jamais ;
- alertes de téléchargement : apk d'un site tapé (simple), d'un site
  inconnu (forte), exe déguisé en image (forte), PDF (rien), pays
  bloqué (refus) ;
- `assets/nyxguard/blocked.html` rendue dans Chrome pour chaque variante
  (sosie : caractère trompeur surligné et adresse réelle ; http :
  « Continuer en HTTP » ; pays bloqué : pas de « Continuer », lien
  « Modifier les pays bloqués » ; dark web : aucun recours ; « Retour »
  a le focus) ;
- `assets/nyxguard/fp.js` (`fixtures/fp.html` sur deux sites) : relecture
  du canevas et WebGL 64 × 64 stable sur un site (deux lectures,
  rechargement), différente d'un site à l'autre et de la vraie
  empreinte, au plus 64 octets changés, captcha dessiné intact (image
  300 × 100, mêmes pixels sombres), lecture WebGL 1 × 1 exacte,
  `hardwareConcurrency` arrondi, fonctions présentées comme natives,
  rien de changé sur un site autorisé.

Résultat de référence :

| Sûreté & défense | Résultat |
|---|---|
| Verdicts (hameçonnage, sosies, pays, dark web, IP, légitimes) | 15 / 15 |
| HTTPS d'abord (public tenté en https, réseau local jamais) | 5 / 5 |
| Téléchargements (apk tapé / apk inconnu / exe déguisé / pdf / pays bloqué) | warn / danger / danger / — / block |
| Page d'alerte : variantes | 7 / 7 |
| Anti-empreinte : octets changés (canevas 240 × 60) | 14 |

## Vidéo et images sous Windows

`runWindowsMedia` (`fixtures/media.html`) : ce que la coquille Windows
ajoute pour le streaming, avec le VRAI pont `guard_bridge.js` sur un
`chrome.webview` simulé et les décisions de `nyx_core::datasaver`
(oracle `dsnew` / `dsblock` / `dsmsg`) :

- économie de données (`assets/datasaver/datasaver.js` par l'objet
  `nyxdatasaver` du pont, préfixe « D ») : images refusées puis
  remplacées par un cadre, le clic charge CETTE image sans suivre le lien
  qui l'entoure, vidéo `autoplay` retenue (`preload=none`) ;
- « Vidéo en incrustation » (`crates/nyx-win/src/pip.js`, comme
  ExecuteScript) : la vidéo qui joue est choisie, `disablePictureInPicture`
  n'est levé que par cette action explicite, la même action en sort ;
- plein écran HTML puis Échap (`media::EXIT_FULLSCREEN`).

| Windows : vidéo et images | Résultat |
|---|---|
| Économie de données : images refusées / chargées au clic / lien suivi | 2 / 2 / 0 |
| Économie de données : lecture automatique retirée (autoplay / preload) | true / none |
| Incrustation : résultat / protection levée / armée sur clic / vidéo incrustée | asked / true / false / main |
| Plein écran HTML : entré / Échap en sort | true / true |
