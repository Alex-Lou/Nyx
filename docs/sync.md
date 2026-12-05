# Synchronisation entre appareils — conception et modèle de menace

> Crate : `crates/nyx-sync` · schéma du coffre : v3 (`crates/vault/src/sync.rs`)
> Phase A (ce document) : réseau local uniquement. Phase B (prévue, non
> implémentée) : relais non fiable stockant des blobs opaques.

## Comment associer ses appareils

Il faut Nyx sur l'ordinateur (Windows) et sur le téléphone (Android),
**connectés au même réseau Wi-Fi** (pas un Wi-Fi « invité » qui isole les
appareils). Aucun compte n'est nécessaire.

1. **Sur l'ordinateur** : Paramètres › *Appareils liés* › **Ajouter un
   téléphone**. Un QR code s'affiche, valable 2 minutes et utilisable une
   seule fois, avec dessous un code à 6 chiffres (« Pas de caméra ? ») et
   l'adresse du PC (`192.168.1.20:47420`). La première fois, Windows
   demande l'accès réseau pour Nyx : cochez **Réseaux privés** et
   « Autoriser l'accès » (voir `windows/README-native.md`).
2. **Sur le téléphone** : Réglages › *Appareils liés* › **Associer à un
   ordinateur**, autorisez la caméra et visez le QR. « Connexion à
   l'ordinateur… », puis **Associé ✓** sur les deux écrans : il n'y a
   **rien à comparer**.
3. **Sans caméra** : **Saisir le code**, tapez les 6 chiffres (l'adresse
   n'est utile que si l'ordinateur reste introuvable). Une fois la connexion
   chiffrée établie, et au même moment, l'ordinateur affiche « Vérifiez que
   le téléphone affiche : 123 456 » et le téléphone demande « Le code de
   l'ordinateur est-il 123 456 ? ». Identique → **Oui, c'est le même** sur
   le téléphone, l'ordinateur passe seul à « Associé ✓ ». Différent →
   **Non** : l'association est annulée par sécurité (quelqu'un tente
   peut-être de s'interposer).
4. C'est fait : le téléphone se synchronise aussitôt, puis à chaque
   ouverture de Nyx sur Wi-Fi (ou « Synchroniser maintenant ») ;
   l'ordinateur, lui, se synchronise avec ses autres appareils toutes les
   5 minutes. Mots de passe, favoris, historique et réglages suivent.

**Retirer un appareil** (perdu, vendu) : *Appareils liés* › **Retirer** sur
n'importe quel autre appareil. Il ne pourra plus se synchroniser ; ce qu'il
contient déjà reste lisible pour qui le détient, changez donc vos mots de
passe importants. Synchronisez ensuite vos autres appareils pour qu'ils
l'apprennent.

**Ça ne marche pas ?** Si le téléphone ne joint pas l'ordinateur en ~8 s,
il remplace l'attente par les explications et **Réessayer** :

- **même Wi-Fi** des deux côtés (pas les données mobiles, pas un Wi-Fi
  « invité » qui isole les appareils) ;
- réseau du PC en profil **Privé** : Paramètres Windows › Réseau et
  Internet › Wi-Fi › Propriétés › Type de profil réseau › Privé (Nyx le
  signale dans *Appareils liés* s'il est « Public ») ;
- **pare-feu Windows** : *Appareils liés* › **Autoriser Nyx dans le
  pare-feu** ajoute une règle entrante pour Nyx seul, réseaux privés
  seulement ; Windows affiche son invite administrateur (Nyx ne s'élève
  jamais en silence). Sans droits administrateur : Sécurité Windows ›
  Pare-feu et protection du réseau › Autoriser une application via le
  pare-feu › Modifier les paramètres › cocher Nyx, colonne « Privé » ;
- **VPN** (sur le téléphone ou le PC) : à couper le temps de l'association.

Si un appairage expire sans qu'aucun téléphone ait pu se connecter, le PC
le dit (pare-feu probable). Le service écoute sur le port TCP 47420 (ou le
suivant libre jusqu'à 47429) ; adresse et port sont affichés sous le QR et
dans *Appareils liés* ; une écoute impossible y est signalée.

## 1. Principes

- **Aucun compte, aucun serveur.** L'identité d'un appareil est une paire de
  clés statique Noise X25519 générée localement ; elle ne quitte jamais
  l'appareil.
- **Un profil = une personne.** Les appareils d'une même personne partagent
  un *profil* : un secret de 32 octets et la liste des appareils membres
  (identifiant, nom, clé publique, date d'ajout, drapeau `revoked`). Dans un
  couple, chacun a son profil : secrets différents, étiquettes de découverte
  différentes, les appareils de l'un ne tentent jamais de se synchroniser
  avec ceux de l'autre.
- **Chiffrement de bout en bout.** Tout ce qui circule passe dans un canal
  Noise authentifié par les clés statiques des appareils. Rien n'est jamais
  envoyé en clair sur le réseau, sauf des étiquettes mDNS opaques.

## 2. Ce qui est chiffré, avec quoi

| Donnée | Au repos | En transit |
|---|---|---|
| Mots de passe, favoris, historique, réglages | SQLCipher (AES-256, clé d'appareil ou mot de passe principal) | Noise KK (ChaCha20-Poly1305, clés de session éphémères X25519) |
| Clé privée statique de l'appareil | SQLCipher (`sync_meta`) | **jamais transmise** |
| Secret de profil + liste des appareils | SQLCipher (`sync_meta`) | Noise XXpsk3 (appairage) puis Noise KK (chaque session) |
| Jeton d'appairage (QR) | mémoire du PC uniquement (QR affiché) | jamais en clair : il n'entre que dans le PSK et le prologue Noise |
| Code à saisir (6 chiffres) | mémoire du PC uniquement (affiché) | seulement dans le canal Noise XX, après la confirmation du code de vérification sur le téléphone ; n'entre dans aucune clé |
| Étiquette de profil / indice d'appareil (mDNS) | — | en clair, mais ce sont des HMAC-SHA256 tronqués du secret de profil |
| Filigranes, horloge HLC | SQLCipher | Noise KK |

Suite Noise : `25519_ChaChaPoly_BLAKE2s` (crate `snow` 0.10, primitives
curve25519-dalek / RustCrypto). Les clés de session sont éphémères : la
compromission ultérieure d'une clé statique ne déchiffre pas les sessions
passées (confidentialité persistante des messages après le handshake).

## 3. Appairage

Le PC génère une **offre** valable 2 minutes (`PAIR_TTL` ; jusqu'à 5 min
acceptées au décodage, `MAX_TTL`). Elle sert deux voies, sur la même écoute
TCP ; la première trame les distingue (`nyx-pair/manuel/v1`, 18 octets, pour
la saisie ; sinon le message 1 XXpsk3, 48 octets, comme avant).

### 3.1 Par QR (caméra) — Noise `XXpsk3`, sans code à comparer

```
nyxpair:v1:<base64url( v=1 | jeton 128 bits | clé statique du PC (32)
                     | expiration u64 | port u16 | n | adresses IPv4/IPv6 )>
```

(~100 caractères : QR petit, lisible de loin.) Le **jeton** fait 128 bits,
tirés du CSPRNG de l'OS (`getrandom`), et voyage entier dans le QR. Le PSK
Noise vaut `SHA-256("nyx-pair-psk-v1" ‖ jeton)` : 32 octets portant les 128
bits du jeton (test `jeton_du_qr_128_bits_et_psk_noise` : chaque bit du
jeton change le PSK, aucun octet figé, décodage fidèle). Le prologue
contient les octets exacts de l'offre.

```mermaid
sequenceDiagram
    participant PC as PC (hôte)
    participant T as Téléphone (invité)
    PC->>PC: Offer::new → jeton, expiration 2 min
    PC-->>T: QR « nyxpair:v1:… » (canal visuel)
    T->>PC: TCP + Noise XXpsk3 msg 1 (e)
    PC->>T: msg 2 (e, ee, s, es) — clé statique du PC
    T->>T: clé reçue == clé du QR ? sinon ABANDON (HostKeyMismatch)
    T->>PC: msg 3 (s, se, psk) — prouve la connaissance du jeton
    PC->>PC: jeton CONSOMMÉ (usage unique)
    T->>PC: Join { device_id, nom }
    PC->>T: Welcome { profil : secret + appareils (téléphone inclus) }
    T->>PC: Ack
    PC->>PC: enregistre le téléphone → « Associé ✓ »
    PC->>T: Done
    T->>T: adopte le profil → « Associé ✓ » (+ retour haptique)
```

**Pourquoi aucune comparaison de code n'est nécessaire.** La caméra est un
canal hors bande *authentifié* : ce que le téléphone lit vient de l'écran
du PC. Il apporte (1) la clé statique du PC et (2) un secret de 128 bits.

- Le téléphone exige au message 2 la clé statique du QR : seul le
  détenteur de la clé privée du PC termine le handshake. Un intercepteur
  ne peut pas se faire passer pour le PC, même s'il a vu le QR.
- Le PC exige au message 3 la preuve de connaissance du PSK : seul un
  appareil qui a lu le QR termine le handshake. 2¹²⁸ jetons : ni
  devinable en ligne (5 essais) ni hors ligne (un enregistrement du
  handshake ne permet de tester des jetons qu'à 2¹²⁸ près).
- Noise XXpsk3 authentifie donc mutuellement les deux bouts ; un SAS
  n'ajouterait rien contre un MITM. L'ancien code à 6 chiffres comparé par
  l'utilisateur est supprimé — et il avait le défaut d'arriver sur le PC
  bien avant le téléphone (le PC attendait l'humain avant d'envoyer le
  profil).
- Risque résiduel, assumé : quelqu'un qui **photographie le QR** et
  rejoint le PC avant le vrai téléphone, dans les 2 minutes, depuis le
  même réseau. Parades : usage unique (le vrai téléphone échoue alors —
  « Ce code a déjà servi » — ce qui alerte), PC qui affiche le nom de
  l'appareil ajouté, liste des appareils et **Retirer**.

Compatibilité : le format du QR, les paramètres Noise, le PSK et les
messages (`Join`, `Welcome`, `Ack`, `Done`) sont inchangés. Un téléphone
d'une version précédente reçoit `Welcome` tout de suite, montre encore son
code et confirme ; le PC attend son `Ack` (annulable, 120 s). Un PC d'une
version précédente fait encore confirmer un code sur son écran avant
`Welcome` ; le téléphone patiente (120 s). Les appareils déjà appairés ne
sont pas concernés : les sessions KK n'ont pas changé.

### 3.2 Par saisie d'un code (sans caméra) — Noise `XX` + SAS à engagement

Le PC affiche aussi un **code à 6 chiffres** (tirage uniforme par rejet).
~20 bits : c'est trop peu pour une clé.

**Le piège évité.** Utiliser ce code comme PSK (XXpsk3 avec 6 chiffres)
serait cassable **hors ligne** : un attaquant qui joue le PC reçoit le
message 3 du téléphone, chiffré sous une clé qui dépend du PSK et de DH
qu'il connaît (il a choisi ses éphémères) ; il essaie alors les 10⁶ codes
chez lui en une fraction de seconde, puis termine les deux handshakes
(avec le téléphone et avec le vrai PC) : interception complète. Et
dériver un code de vérification du seul hash de handshake est aussi
faible : l'intercepteur choisit ses éphémères et peut « moudre » ~10⁶
essais jusqu'à ce que les deux codes coïncident.

**Choix retenu** : le code ne sert qu'à **désigner le téléphone** auprès
du PC ; l'authentification vient d'un code de vérification (SAS) à
engagement, comparé par l'utilisateur, au même moment des deux côtés. Pas
de PAKE : aucun n'est disponible dans les dépendances (snow, sha2, hmac)
et en écrire un (CPace sur ristretto255…) serait de la cryptographie
maison ; le SAS à engagement est la construction standard (ZRTP,
Bluetooth « Numeric Comparison ») et n'ajoute aucune dépendance.

```mermaid
sequenceDiagram
    participant PC as PC (hôte)
    participant T as Téléphone (invité)
    PC-->>T: code à saisir « 482 193 » (l'utilisateur le tape)
    T->>T: recherche mDNS _nyx-pair._tcp (≤ 6 s) ou adresse tapée
    T->>PC: « nyx-pair/manuel/v1 » puis Noise XX (e / e,ee,s,es / s,se)
    T->>PC: Join { device_id, nom }
    PC->>PC: nₕ ← 256 bits aléatoires
    PC->>T: Commit { SHA-256("nyx-pair-commit-v1" ‖ h ‖ nₕ) }
    T->>PC: Nonce { nᵢ ← 256 bits }
    PC->>T: Reveal { nₕ }
    T->>T: vérifie l'engagement
    Note over PC,T: SAS = 6 chiffres de SHA-256("nyx-pair-sas-v1" ‖ h ‖ nₕ ‖ nᵢ)<br/>PC : « Vérifiez que le téléphone affiche : 123 456 » (Annuler)<br/>Téléphone : « Le code de l'ordinateur est-il 123 456 ? »
    alt « Oui, c'est le même »
        T->>PC: Confirm { code saisi }
        PC->>PC: code == offre ? (temps constant) sinon WrongCode, retour à l'attente
        PC->>T: Welcome { profil }
        T->>PC: Ack
        PC->>PC: enregistre → « Associé ✓ »
        PC->>T: Done
    else « Non »
        T->>PC: Nack → offre invalidée (SasMismatch)
    end
```

Propriétés :

- **Aucun secret faible hors ligne.** Le code saisi n'entre dans aucune
  clé ; il n'est envoyé que dans le canal chiffré, et seulement après le
  « oui » de l'utilisateur. Un enregistrement du trafic ne contient rien à
  casser (Noise XX à éphémères neuves).
- **Intercepteur (MITM)** : il mène deux handshakes distincts, `h₁` avec
  le téléphone, `h₂` avec le PC. Côté téléphone il joue le PC et doit
  s'engager sur nₕ avant de voir nᵢ ; côté PC il joue le téléphone et doit
  envoyer nᵢ avant de voir nₕ. Quel que soit l'ordre, l'un des deux SAS est
  uniforme et indépendant de ses choix : les deux codes coïncident avec une
  probabilité 10⁻⁶ par tentative. Sinon l'utilisateur voit deux codes
  différents, répond « Non » : le téléphone ne rejoint rien, **le code
  saisi ne part jamais** (test `faux_pc_ne_recoit_jamais_le_code`), et le
  PC invalide l'offre.
- **Intrus sur le réseau qui se fait passer pour un téléphone** : il doit
  envoyer le bon code, inconnu de lui : 5 essais au plus (offre invalidée
  ensuite), soit 5 × 10⁻⁶. Un code faux renvoie le PC à l'attente
  (l'utilisateur qui s'est trompé de chiffre peut recommencer).
- **Validation par le téléphone** : le PC n'a qu'« Annuler » ; il passe à
  « Associé ✓ » quand le téléphone a confirmé et que le code est bon.
- **Délais** : tout se termine à l'expiration de l'offre (2 min), y compris
  l'attente de la réponse de l'utilisateur ; message clair des deux côtés.

### 3.3 Règles communes

- **Usage unique, expiration, limitation** : offre consommée au premier
  appairage abouti, à tout handshake QR réussi, ou à un « Non » ; refusée
  après expiration ; invalidée après 5 tentatives ratées (handshake raté,
  code faux, téléphone parti).
- **Injoignable** : le téléphone essaie chaque adresse au plus 4 s, 8 s en
  tout (`CONNECT_BUDGET`) ; aucune connexion TCP établie →
  `SyncError::Unreachable`, que l'UI transforme en explications (Wi-Fi,
  profil « Privé », pare-feu, VPN, réseau invité) + « Réessayer ».
- Une connexion muette ne bloque pas l'offre : premier message et
  handshake bornés à 10 s côté PC.
- Pendant l'offre seulement, le PC annonce `_nyx-pair._tcp` en mDNS (nom
  d'instance aléatoire, TXT `v=1` : ni nom, ni clé, ni code).
- Le PC valide en premier (après `Ack`), le téléphone après `Done` : si
  `Done` se perd, refaire un appairage remplace simplement l'entrée.

Rejoindre un profil **remplace** le profil du téléphone ; ses données
locales restent et sont fusionnées à la première synchronisation.

## 4. Sessions de synchronisation (Noise `KK`)

Entre appareils appairés, les deux clés statiques sont connues : TCP +
`Noise_KK_25519_ChaChaPoly_BLAKE2s`, prologue `nyx-sync/v1`. Le premier
message ne contient **aucun identifiant en clair** : le répondeur essaie les
clés de ses appareils actifs (≤ 32) jusqu'à ce que le message se déchiffre.
Un appareil inconnu ou révoqué n'obtient jamais de canal.

Cadrage : trames `u16` (≤ 65 535 octets, taille max. d'un message Noise),
messages applicatifs réassemblés ≤ 16 Mio, délais de lecture/écriture
(20 s par défaut), lots ≈ 512 Kio.

```
I → R  Hello { appareil, profil, filigranes que I détient pour R }
R → I  Hello
I → R  Batch { table, enregistrements, upto }* · Done
R → I  Batch* · Done
```

Chaque `Hello` fusionne les profils : union des appareils, révocation
collante, secret de l'époque la plus haute.

### Modèle de données (schéma v3)

Chaque ligne de `passwords`, `bookmarks`, `history`, `settings` porte :

- `uuid` stable — aléatoire (mots de passe, favoris), dérivé pour
  l'historique (`SHA-256(url, date)` : la même visite sur deux appareils est
  le même enregistrement) et les réglages (`SHA-256(clé)`) ;
- `updated_at` : **HLC** 64 bits (48 bits ms + 16 bits compteur), strictement
  monotone, toujours > toute HLC reçue ; persistée dans `sync_clock` ;
- `deleted` : pierre tombale (contenu effacé, uuid conservé), purgée après
  90 jours ;
- `origin_device` : auteur de la dernière modification ;
- `local_hlc` : position dans le journal local, sert de **filigrane**.

Règles de fusion (dans `vault`, une transaction par lot) :

- **dernier écrivain gagne** par enregistrement, ordre total
  `(updated_at, origin_device)` ; une pierre tombale est une écriture comme
  une autre : elle gagne sur les modifications plus anciennes, perd contre
  une modification plus récente (qui « ressuscite » l'élément) ;
- **historique = ensemble** : uuid dérivé de (url, date) → pas de doublon ;
  chaque appareil borne son historique (5 000 visites, élagage par date,
  identique partout → convergence) ;
- HLC distante > maintenant + 24 h → enregistrement **rejeté** (horloge
  cassée) plutôt que de pousser notre horloge dans le futur ;
- idempotent (rejouer un lot ne change rien) et **reprenable** : le
  filigrane du pair avance dans la même transaction que le lot ;
- les réglages préfixés `local.` ne quittent jamais l'appareil.

## 5. Découverte (mDNS)

Service `_nyx-sync._tcp`, TXT `t` = `HMAC(secret, "nyx-discovery-v1")[..8]`,
`d` = `HMAC(secret, "nyx-device-v1" ‖ id)[..6]`. Aucun nom, aucune clé,
aucun identifiant en clair. Un observateur sait qu'un appareil Nyx est
présent et peut relier ses annonces dans le temps jusqu'à la prochaine
rotation du secret. Repli : saisie manuelle de l'IP (port par défaut
47420, puis 47421…47429 s'il est occupé — `SERVICE_PORTS`) ; l'appareil
essaie alors chacun de ses pairs. Le mDNS est une
feature Cargo (`mdns`, activée par défaut) ; les tests réseau mDNS sont
`#[ignore]`.

## 6. Modèle de menace

| Adversaire | Ce qu'il obtient | Parades |
|---|---|---|
| **Passif sur le LAN** (Wi-Fi partagé, box) | métadonnées : IP, volumes, horaires, présence d'un appareil Nyx (étiquette opaque) | Noise : contenu et identités chiffrés ; pas d'identifiant en clair |
| **Actif sur le LAN** (ARP/DNS spoofing, faux service mDNS) | déni de service ; aucune donnée | clé statique du PC vérifiée (QR) ; PSK ; KK mutuel ; fausses annonces mDNS → handshake impossible |
| **Voit le QR** | course pour s'appairer avant le vrai téléphone (même réseau, 2 min) | jeton à usage unique (le vrai téléphone échoue alors, ce qui alerte), nom affiché sur le PC, Retirer ; ne peut pas se faire passer pour le PC (clé épinglée) |
| **Voit le code à 6 chiffres** (sans caméra) | course pour s'appairer avant le vrai téléphone | le PC affiche le code de vérification et le nom ; Annuler ; usage unique, 2 min |
| **Intercepteur actif pendant la saisie du code** | 1 chance sur 10⁶ que les deux codes de vérification coïncident | SAS à engagement ; le code saisi ne part qu'après « Oui » ; « Non » invalide l'offre |
| **Téléphone volé, verrouillé** | rien de plus que ce que protège le coffre | SQLCipher + verrouillage OS ; révoquer depuis le PC |
| **Téléphone volé, déverrouillé / coffre ouvert** | toutes les données déjà synchronisées, le secret de profil, sa clé privée | **révocation** : plus aucune session, rotation du secret ; changer les mots de passe sensibles |
| **Appareil appairé malveillant** | peut lire et écraser les données du profil | hors périmètre : tous les appareils d'un profil sont de confiance égale |
| **Relais (phase B)** | blobs opaques, tailles, horaires | voir §8 |

Non couvert : compromission du système d'exploitation, logiciels espions,
analyse de trafic fine, déni de service réseau.

## 7. Révocation

`SyncEngine::revoke(id)` :

1. marque l'appareil `revoked` (jamais retiré de la liste, sinon une fusion
   avec un pair pas encore informé le réintroduirait) ;
2. **fait tourner le secret de profil** (époque + 1) et oublie les
   filigranes de l'appareil.

Ce que la rotation implique :

- le nouveau secret se propage aux autres appareils à leur prochaine
  session KK avec un appareil déjà informé (époque la plus haute gagne) ;
- l'étiquette mDNS change : l'appareil révoqué ne reconnaît plus le profil
  sur le réseau ; l'ancien secret est conservé une époque pour retrouver un
  appareil légitime pas encore informé ;
- en phase B, la clé des blobs du relais est dérivée du secret : les blobs
  futurs lui sont illisibles ; les anciens doivent être ré-chiffrés puis
  supprimés du relais ;
- **ce que l'appareil révoqué possède déjà reste lisible pour lui** (on ne
  peut pas effacer à distance un appareil qu'on ne contrôle plus). Il faut
  changer les mots de passe importants ;
- tant qu'un autre appareil n'a pas appris la révocation, il accepte encore
  l'appareil révoqué : synchroniser rapidement tous les appareils restants.

## 8. Préparation de la phase B (relais non fiable)

Rien n'est implémenté, mais le format y est prêt :

- les enregistrements (`vault::Record`) sont autonomes (uuid, HLC,
  tombstone, auteur) et se fusionnent sans coordination → un blob = un lot
  chiffré, appliqué dans n'importe quel ordre ;
- clé des blobs = dérivée (HKDF) du secret de profil + époque ; AEAD
  XChaCha20-Poly1305 ; identifiant de boîte = HMAC du secret (le relais ne
  connaît ni appareils ni contenu) ;
- le relais voit tailles et horaires : remplissage (padding) et envoi
  groupé à prévoir.

## 9. Limites connues

- Pierres tombales purgées après 90 jours : un appareil resté hors ligne
  plus longtemps peut ressusciter des éléments supprimés.
- Deux appareils qui créent indépendamment le même favori ou mot de passe
  hors ligne obtiennent deux entrées (uuid aléatoires) ; un dédoublonnage
  par (domaine, identifiant) / url reste à faire côté UI.
- Le nom d'un appareil n'est propagé qu'à l'appairage.
- Android n'écoute pas (aucun service d'arrière-plan en phase A) : un
  téléphone se synchronise vers un PC quand Nyx est ouvert sur le même
  Wi-Fi ; deux téléphones n'échangent qu'en passant par un PC.
- Pas de limitation de débit côté KK (handshake coûteux pour l'attaquant
  aussi, mais un DoS LAN reste possible).

## 10. Intégration (coquilles)

```rust
let vault = Vault::open_with(&path, &key)?;        // connexion dédiée au thread sync
let engine = nyx_sync::SyncEngine::open(&vault)?;  // clés + profil créés au besoin

// PC : afficher le QR, le code à saisir et l'adresse
let listener = TcpListener::bind(("0.0.0.0", 0))?;
let mut offer = pairing::Offer::new(&engine, pairing::lan_addrs(), listener.local_addr()?.port())?;
show_qr(&offer.encode(), offer.manual_code());
let _annonce = discovery::PairAdvertiser::start(listener.local_addr()?.port())?;
let phone = pairing::host_until(&engine, &listener, &mut offer, || ui_cancelled(), |step| match step {
    pairing::HostStep::Verify { sas, device } => ui_show_sas(sas, &device.name), // saisie seulement
    pairing::HostStep::Waiting => ui_show_qr_again(),
})?;

// Téléphone : après scan (aucun code à comparer)
let pc = pairing::accept(&scanned, &engine, "Mon téléphone")?;
// … ou sans caméra : code tapé, PC trouvé par mDNS
let addrs = discovery::browse_pairing(Duration::from_secs(6))?;
let pc = pairing::accept_manual("482193", &addrs, &engine, "Mon téléphone", |sas| ui_ask_same(sas))?;

// Service permanent (thread) + annonce mDNS
let _ad = discovery::Advertiser::start(&engine, port)?;
loop { let _ = session::serve_one(&engine, &listener); }

// Synchronisation à la demande
for f in discovery::browse(&engine, Duration::from_secs(3))? {
    for a in f.addrs { if session::sync_with(&engine, a, Some(&f.device.device_id)).is_ok() { break } }
}
// … ou, en une fois, avec un bilan affichable :
let summary = discovery::sync_all(&engine, Duration::from_secs(3))?; // summary.message(), summary.changed()
```

Coquilles réelles :

- **Windows** (`crates/nyx-win/src/sync_service.rs`, `app/sync.rs`) : un
  thread dédié ouvre sa propre connexion au coffre avec la clé gardée en
  mémoire (clé d'appareil DPAPI ou mot de passe principal, jamais écrite),
  écoute sur le premier port libre de `SERVICE_PORTS` (`bind_first`),
  annonce mDNS, boucle `serve_stream` (écoute non bloquante, sondée toutes
  les 200 ms), `sync_all` au démarrage / toutes les 5 min / à la demande.
  L'appairage utilise `pairing::host_until` (annulable) et annonce
  `_nyx-pair._tcp` le temps de l'offre ; QR, code à saisir, adresse puis,
  pour la saisie, le code de vérification partent vers l'UI par événement ;
  le PC n'a qu'« Annuler » : le thread UI n'attend jamais. Profil réseau
  (« Public ») lu par `INetworkListManager`, règle de pare-feu proposée
  par `netsh` lancé avec `runas` (invite UAC, jamais silencieux), module
  `firewall`. Avant un changement de mot de passe principal
  (rechiffrement), le service est arrêté puis relancé avec la nouvelle clé.
  Après une synchronisation qui a reçu des données, réglages et favoris
  sont relus et les pages internes rechargées.
- **Android** (`crates/nyx-ffi/src/sync_api.rs`, `NyxSync`/`SyncRepo`/
  `DevicesActivity`) : pas de service ; `pairBegin` (QR) lance `accept`
  sur un thread Rust et rend directement le résultat ; `pairBeginCode`
  (saisie, verrou multicast pendant la recherche mDNS) rend le code de
  vérification, `pairConfirm(oui/non)` débloque ce thread ; état
  `unreachable` → écran d'aide + « Réessayer » ;
  `syncNow` (connexion dédiée, `MulticastLock` côté Kotlin pendant la
  découverte) au démarrage et au retour dans l'app sur Wi-Fi, et à la
  demande. Le téléphone n'écoute pas : c'est lui qui initie les sessions
  vers le PC.
- Dernière synchronisation : réglage local `local.sync.last` (JSON), jamais
  synchronisé.
