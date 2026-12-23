#!/bin/sh
# Tests fonctionnels hors écran : les 4 applis, événements scriptés,
# vérification du snapshot de layout final. Échoue bruyamment.
set -e
cd "$(dirname "$0")/.."
mkdir -p tests/runs
run() { # app script attentes...
  app=$1; script=$2; shift 2
  printf '%s\n' "$script" | tr ';' '\n' > tests/runs/$app.script
  TOMUI_HEADLESS=1 TOMUI_SCRIPT=tests/runs/$app.script TOMUI_SNAPSHOT=tests/runs/$app.snapshot ./dist/linux/$app
  for attendu in "$@"; do
    grep -q "$attendu" tests/runs/$app.snapshot || { echo "ECHEC $app : '$attendu' absent du snapshot"; cat tests/runs/$app.snapshot; exit 1; }
  done
  echo "OK $app"
}
run hello 'click ok;shot tests/runs/hello.ppm;quit' 'Bravo, evenement recu' 'Clics : 1'
run counter 'click inc;click inc;click inc;click dec;quit' 'Compteur : 2'
run calculator 'input a 12;input b 5;click add;quit' 'Resultat : 17'
run calculator 'input a 7;input b 0;click div;quit' 'Erreur : division par zero'
run dashboard 'shot tests/runs/dashboard.ppm;quit' 'graph id=courbe' 'Visites'
run dashboard 'tab tabs 2;slide niveau 42;quit' 'Niveau : 42'
echo "test_headless : tous verts"
