#!/usr/bin/env bash
# Test de démarrage Nyx sur Android virtuel (appelé par android.yml).
# Cinq cycles « installation neuve » (données effacées) : lancement à
# froid, attente, relance à froid (relecture de la session). Au premier
# plantage (Java, natif, moteur web) ou processus disparu : trace
# complète dans le log, échec.
set -u
APK="$1"; OUT="$2"; PKG=io.nyx.browser
adb install -r "$APK" >/dev/null || exit 1

# Fin du journal de diagnostic de Nyx (filesDir/logs/nyx.log, déjà masqué).
# `run-as` ne marche que sur un APK débogable (CI sans clé de signature) ;
# sur un APK de publication, on le dit simplement.
journal_tail() {
  echo "── Journal de diagnostic de Nyx (fin) ──"
  if adb shell run-as $PKG ls files/logs/nyx.log >/dev/null 2>&1; then
    adb shell run-as $PKG cat files/logs/nyx.log | tail -n 120
  elif adb shell run-as $PKG true >/dev/null 2>&1; then
    echo "(aucun journal écrit)"
  else
    echo "(APK non débogable : journal privé illisible par run-as — voir Paramètres › Journal de diagnostic)"
  fi
}

dump_and_fail() {
  echo "::error::$1"
  journal_tail
  adb logcat -d -b all -v threadtime > "$OUT/all.txt"
  grep -E "Fatal signal|FATAL EXCEPTION| F DEBUG |Check failed|FATAL:|AndroidRuntime|ANR in $PKG" "$OUT/all.txt" | head -250
  grep -B3 -A60 "FATAL EXCEPTION" "$OUT/all.txt" | head -120
  grep -E "$PKG|ActivityManager|lmkd|lowmemory" "$OUT/all.txt" | grep -iE "kill|died|start proc|lowmem" | tail -30
  exit 1
}

check() {  # $1 = étape
  adb logcat -d -b all > "$OUT/cur.txt"
  if grep -qE "Fatal signal .*\($PKG\)|FATAL EXCEPTION|Process: $PKG|ANR in $PKG" "$OUT/cur.txt"; then
    dump_and_fail "Nyx plante ($1)"
  fi
  if ! adb shell pidof $PKG >/dev/null; then
    # Processus tué par le système lui-même (retrait de tâche, mémoire de
    # l'émulateur) : pas un plantage de Nyx — on relance une fois.
    if grep -qE "am_kill.*$PKG.*(remove task|low ?mem|lmk|depends on provider|dying proc)" "$OUT/cur.txt"; then
      echo "Système : Nyx arrêté par Android ($1), relance"
      adb shell monkey -p $PKG -c android.intent.category.LAUNCHER 1 >/dev/null 2>&1
      sleep 12
      adb shell pidof $PKG >/dev/null || dump_and_fail "Nyx ne tourne plus après relance ($1)"
    else
      dump_and_fail "Nyx ne tourne plus ($1)"
    fi
  fi
}

for i in 1 2 3 4 5; do
  adb shell pm clear $PKG >/dev/null
  # Android finit de retirer l'ancienne tâche après « pm clear » : lancer
  # trop tôt fait tuer le nouveau processus (« remove task »), sans
  # rapport avec Nyx.
  sleep 4
  adb logcat -c
  adb shell monkey -p $PKG -c android.intent.category.LAUNCHER 1 >/dev/null 2>&1
  sleep 12; check "cycle $i, premier lancement"
  adb shell am force-stop $PKG
  sleep 2
  adb shell monkey -p $PKG -c android.intent.category.LAUNCHER 1 >/dev/null 2>&1
  sleep 12; check "cycle $i, relance"
  echo "Cycle $i OK"
done
echo "Démarrage OK (5 installations neuves)"
