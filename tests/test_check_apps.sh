#!/usr/bin/env bash
# Verifie par tomc check : le module ui.tom et les 4 applications.
#
# ui.tom est un MODULE (pas de main) : tomc check sur un module seul
# rend toujours TOM-NAME-004 « point d'entree main absent » — c'est
# aussi le cas des modules du kit 1.6.0 (examples/modules/util.tom,
# stdlib/text.tom). On exige donc pour ui.tom que ce soit le SEUL
# diagnostic ; la verification complete de ui.tom se fait via les
# applications, qui l'importent et passent tomc check a code 0.
# Echec bruyant (message + code non nul) des qu'un fichier echoue.
set -u

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
TOMC="${TOMC:-}"
if [ -z "$TOMC" ]; then
    VOISIN="$(cd "$ROOT/.." && pwd)/tom-1.6.0/build/tomc"
    if [ -x "$VOISIN" ]; then
        TOMC="$VOISIN"
    else
        TOMC="tomc"
    fi
fi

echo "tomc : $TOMC"
"$TOMC" --version || { echo "ECHEC : tomc introuvable ou non executable" >&2; exit 1; }

fail=0

# 1) ui.tom : seul diagnostic tolere = TOM-NAME-004 (main absent).
out="$("$TOMC" check "$ROOT/sources/ui/ui.tom" 2>&1)"
if [ -n "$out" ] && ! printf '%s' "$out" | grep -q "TOM-NAME-004"; then
    echo "ECHEC : sources/ui/ui.tom :" >&2
    printf '%s\n' "$out" >&2
    fail=1
elif printf '%s' "$out" | grep -q "erreur" && ! printf '%s' "$out" | grep -c "erreur" | grep -q "^1$"; then
    echo "ECHEC : sources/ui/ui.tom : plus d'un diagnostic :" >&2
    printf '%s\n' "$out" >&2
    fail=1
else
    echo "OK : sources/ui/ui.tom (module, seul diagnostic tolere : main absent)"
fi

# 2) Les 4 applications : tomc check doit rendre 0, ui.tom inclus.
for app in hello counter calculator dashboard; do
    f="$ROOT/examples/$app/main.tom"
    if "$TOMC" check "$f"; then
        echo "OK : examples/$app/main.tom"
    else
        echo "ECHEC : examples/$app/main.tom" >&2
        fail=1
    fi
    # La copie de ui.tom livree avec l'application doit etre identique
    # a la source canonique.
    if ! cmp -s "$ROOT/sources/ui/ui.tom" "$ROOT/examples/$app/ui.tom"; then
        echo "ECHEC : examples/$app/ui.tom difere de sources/ui/ui.tom" >&2
        fail=1
    fi
done

if [ "$fail" -ne 0 ]; then
    echo "test_check_apps : ECHEC" >&2
    exit 1
fi
echo "test_check_apps : tout est vert"
