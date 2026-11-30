#!/usr/bin/env bash
# Cree la cle de SIGNATURE DES MISES A JOUR de Nyx (Ed25519), une seule fois.
#
#   bash windows/update-key.sh        (Git Bash : utilise l'openssl de Git)
#
# Produit ~/Documents/nyx-update-key.pem (cle PRIVEE, A SAUVEGARDER hors
# ligne), affiche la cle PUBLIQUE (a compiler dans Nyx) et explique comment
# ranger la cle privee dans le secret GitHub UPDATE_SIGNING_KEY.
# Voir docs/updates.md (rotation, fuite de la cle).
# Fichier volontairement en ASCII.
set -euo pipefail

DIR="$HOME"
[ -d "$DIR/Documents" ] && DIR="$DIR/Documents"
OUT="$DIR/nyx-update-key.pem"

if [ -e "$OUT" ]; then
    echo "Une cle existe deja : $OUT" >&2
    echo "Elle n'est PAS remplacee : les versions installees ne font confiance qu'a elle." >&2
    echo "Pour changer de cle, suivre la procedure de rotation de docs/updates.md." >&2
    exit 1
fi

command -v openssl >/dev/null || { echo "openssl introuvable (lancer ce script depuis Git Bash)." >&2; exit 1; }

# Cle privee lisible par l'utilisateur seulement (umask), jamais affichee.
umask 077
openssl genpkey -algorithm ed25519 -out "$OUT"
openssl pkey -in "$OUT" -noout -text 2>/dev/null | head -n1 | grep -qi 'ED25519' || {
    rm -f "$OUT"
    echo "Cette version d'openssl ne sait pas creer de cle Ed25519 (OpenSSL 1.1.1 ou plus requis)." >&2
    exit 1
}

# Cle publique brute (32 octets) = 32 derniers octets du SubjectPublicKeyInfo DER.
PUB="$(openssl pkey -in "$OUT" -pubout -outform DER | tail -c 32 | base64 | tr -d '\r\n')"

echo ""
echo "Cle de signature des mises a jour creee : $OUT"
echo "SAUVEGARDE ce fichier hors ligne (cle USB chiffree, coffre de mots de passe)."
echo "Ne le partage jamais, ne le mets jamais dans un depot."
echo ""
echo "1) Secret GitHub (depot Nyx, PAS nyx-releases) :"
echo "   Settings > Secrets and variables > Actions > New repository secret"
echo "   Name   : UPDATE_SIGNING_KEY"
echo "   Secret : TOUT le contenu du fichier, lignes BEGIN/END comprises."
echo "   Pour le copier dans le presse-papier :  cat \"$OUT\" | clip"
echo ""
echo "2) Cle PUBLIQUE a mettre dans assets/update-pubkey.txt (une seule ligne) :"
echo ""
echo "   $PUB"
echo ""
echo "   Elle n'est pas secrete : envoie-la telle quelle pour qu'elle soit compilee dans Nyx."
echo "   Les mises a jour integrees ne s'activent qu'a partir de la version qui la contient."
