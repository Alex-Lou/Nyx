# Sûreté & défense — protections de navigation

Pack « safe & défense » de Nyx, Android et Windows. **Protection
seulement** : rien n'attaque ni n'endommage un site distant, on protège et
on bloque. **Aucun service tiers** : pas de Google Safe Browsing, pas de
clé d'API, rien n'est envoyé à Google ni à personne sur la navigation ;
seulement des listes publiques téléchargées et des vérifications locales.

Toutes les décisions sont prises en Rust (`nyx-core`, testé sur l'hôte) :
`guard_api` (verdicts), `domain_risk` (sosies), `https_first`,
`download_policy::alert`, `tld_block`, `filter_lists` ; le script
anti-empreinte est `assets/nyxguard/fp.js`. Android (`WebViewSetup.kt`,
`NyxGuardAndroid.kt`, exports JNI `jni_exports/secu.rs`) et Windows
(`crates/nyx-win/src/guard.rs`, `webview2.rs`, `app/guard.rs`) ne font
que la plomberie.

## Les protections

| Protection | Comment | Listes / données | Licence | Limites |
|---|---|---|---|---|
| Sites de **logiciels malveillants** | navigation principale, sous-ressources, fenêtres : moteur « malveillance » de NyxGuard | uBlock Origin *Badware risks*, URLhaus (malware-filter) | GPLv3 ; données abuse.ch CC0, liste MIT / CC0 | un site absent des listes passe ; mises à jour quotidiennes, pas en temps réel |
| Sites d'**hameçonnage** | moteur « hameçonnage » distinct (verdict `phishing`, page dédiée) | malware-filter **phishing-filter** (variante uBlock Origin), miroirs `malware-filter.gitlab.io/malware-filter/`, `…/phishing-filter/`, `curbengh.github.io/phishing-filter/`, `malware-filter.pages.dev`, `phishing-filter.pages.dev` ; mise à jour deux fois par jour à la source, chaque jour dans Nyx | liste **CC BY-SA 4.0** ; sources OpenPhish (gratuite, conditions OpenPhish) et IPThreat (CC BY-SA 4.0) ; outils du dépôt CC0 / MIT | listes publiques : quelques heures de retard sur une campagne neuve ; URLs d'hameçonnage très éphémères |
| **Sites sosies** (homographes, imitations) | `domain_risk::lookalike` : squelette des confusables (cyrillique, grec, lettres accentuées, `0`/`1`, `rn`/`vv`) identique à une marque ; une faute de frappe sur un nom long ; marque collée par tirets (cibles d'hameçonnage : PayPal, impots, ameli, CAF, ANTAI, La Poste, Colissimo, Chronopost, leboncoin, Netflix, iCloud, FranceConnect, Service-Public, France Travail, La Banque Postale) ; domaine de la marque glissé en sous-domaine (`impots.gouv.fr.verif-compte.com`) ; mélange d'alphabets interdit ; label tout en lettres imitées sous un domaine ASCII | liste intégrée `BRANDS` : grands services (Google, Gmail, YouTube, Apple, iCloud, Microsoft, Outlook, Amazon, PayPal, Facebook, Instagram, WhatsApp, X, LinkedIn, TikTok, Snapchat, Netflix, Spotify, Dropbox, DocuSign, Steam, Binance, Coinbase), livraison et opérateurs (La Poste, Colissimo, Chronopost, Orange), administrations (impots.gouv.fr, ameli, CAF, ANTAI, FranceConnect, Service-Public, France Travail), banques (La Banque Postale, Crédit Agricole, Crédit Mutuel, Société Générale, BNP Paribas, BoursoBank, Caisse d'Épargne, Banque Populaire, LCL, HSBC, ING, Revolut) | — (Nyx) | marques hors liste non protégées ; une faute sur un nom court (< 7 lettres) n'est pas signalée (trop de faux positifs) |
| **HTTPS d'abord** | toute navigation principale `http://` (adresse tapée, lien, redirection) est tentée en `https://` ; échec (connexion, certificat, délai) ou renvoi vers http → « Ce site ne propose pas de connexion chiffrée » avec « Continuer en HTTP » / « Retour » ; exception par hôte pour la session (256 hôtes au plus, jamais écrite) | — | — | jamais pour le réseau local (`localhost`, 10.x, 172.16-31.x, 192.168.x, 169.254.x, 100.64/10, IPv6 ULA / lien local, `.local`, `.lan`, `.home`, `.home.arpa`, `.internal`, `.localdomain`, `.intranet`, `.box`, noms sans point), ni pour une IP brute, ni pour un port explicite ≠ 80 ; une saisie d'adresse du LAN part en `http://` ; un formulaire POST vers http n'est pas réécrit |
| **Téléchargements** d'exécutables et de scripts | `download_policy::alert` : `.apk`, `.exe`, `.msi`, `.msix`, `.bat`, `.cmd`, `.com`, `.scr`, `.ps1`, `.vbs`, `.vbe`, `.js`, `.jse`, `.wsf`, `.hta`, `.cpl`, `.reg`, `.lnk`, `.jar`, `.sh`, `.py`, `.deb`, `.rpm`, `.dmg`, `.pkg`, `.ipa`… (ou type MIME exécutable) → alerte nommant le site, « Télécharger quand même » / « Annuler ». Formulation **forte** si le site n'a été ni tapé ni ouvert depuis les favoris / l'historique, si le type annoncé contredit l'extension, double extension, http, nom d'hôte inhabituel | — | — | « tapé » = même site que la dernière adresse tapée ou choisie dans une page interne de l'onglet ; le contenu du fichier n'est pas inspecté (WebView2 garde SmartScreen et la marque « Web ») |
| **Anti-empreinte** léger | `fp.js`, tous les cadres, début de document : bruit de relecture des canevas 2D (`toDataURL`, `toBlob`, `getImageData`) et de `readPixels` WebGL (≥ 64 × 64), 4 à 64 pixels opaques, bit de poids faible d'une couleur ; graine = session (128 bits jamais écrits) + site de la page + site du cadre → stable sur un site pendant la session, différente d'un site à l'autre ; `hardwareConcurrency` / `deviceMemory` arrondis à 2, 4 ou 8 ; `queryLocalFonts()` refusé ; fonctions présentées comme natives ; **coupé sur les sites autorisés** (« Autoriser ce site ») | — | — | canevas < 16 ou > 640 × 480 pixels, lectures WebGL plus petites (sélection d'objets), `toDataURL` d'un canevas WebGL, workers, OffscreenCanvas, mesure de largeur de texte : non modifiés ; agent utilisateur, écran, fuseau, audio et paramètres WebGL inchangés (banques, captchas, lecteurs vidéo) |

## Alertes

| Situation | Forme | Choix |
|---|---|---|
| L'utilisateur a tapé l'adresse, ouvert un favori / l'historique, ou un lien venu d'une autre appli | **page pleine** `assets/nyxguard/blocked.html` (Android : `appassets…/nyxguard/blocked.html`, Windows : `nyx://nyxguard/blocked`) — variantes *malware*, *phishing*, *lookalike* (ce que l'œil voit, caractères trompeurs surlignés, puis l'adresse réelle ASCII / punycode), *http*, *ip* | « Retour » (focus par défaut) / « Continuer quand même » (« Continuer en HTTP ») |
| La page en cours emmène l'onglet vers un site dangereux, un sosie, une IP brute | **par-dessus la page** : la navigation est annulée sur place, la page et sa vidéo restent ; Android : fenêtre `confirmDangerous` ; Windows : barre du chrome | « Rester ici » (défaut) / « Continuer quand même » |

« Continuer quand même » vaut pour l'hôte et l'onglet ; la page d'alerte
n'accepte le lien de recours que depuis elle-même (et sur un vrai geste sous
Android). « Autoriser ce site » coupe les alertes de sosie et d'IP pour ce
site (pas celles de malveillance ni d'hameçonnage).

## Faux positifs

Tests : `crates/nyx-core/src/domain_risk.rs`
(`legitimate_names_are_quiet` : les vrais domaines et sous-domaines des
marques, d'autres extensions — `google.de`, `amazon.co.uk` —, IDN légitimes
d'un seul alphabet — `société.fr`, `bücher.de`, `çalışma.com.tr`,
`яндекс.рф`, `ελλάδα.gr` —, mélanges japonais / coréens usuels, noms
proches mais légitimes — `appie.nl`, `fortune.com`, `finance.com`,
`applied.com`, `googleblog.com`, `applebees.com`, `cafe.fr`, `revolt.com`,
`chrono24.fr`…), banc `tests/adblock/` (volet « sûreté & défense »).
Risques connus : un site légitime dont le nom est à une lettre d'une
marque longue (`laposte` → `la-poste`), ou qui accole par tiret le nom
d'une cible d'hameçonnage (`suivi-colissimo…`), est signalé — « Continuer
quand même » ou « Autoriser ce site » le règle.

## Tests

- Rust : `domain_risk`, `https_first`, `download_policy`, `tld_block`,
  `filter_lists`, `url` (réseau local), `guard_api` (bout en bout),
  `nyx-win` `guard.rs` (navigations, chargements tapés, HTTPS, repli,
  téléchargements), `nav.rs` (liens de la page d'alerte), `lists.rs`.
- Navigateur : `tests/adblock/run.mjs`, volet « sûreté & défense ».
