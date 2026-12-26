# TOM UI 1.0 — Guide d'utilisation

## Principe
Une application TOM UI est un programme TOM 1.6.0 ordinaire : elle garde
son état, décrit son interface avec le module `ui` (fonctions qui
produisent l'arbre de widgets), et réagit aux événements que le moteur
Rust lui renvoie, un par image. Aucune syntaxe nouvelle, aucun compilateur
modifié : le lien se fait par la FFI 1.3 de TOM (`extern def`, `CString`).

## Écrire une application
```tom
unsafe module
import ui

extern def tomui_frame(spec: CString) -> CString
# (déclaré dans ui.tom ; l'appel passe par cstr_to_string, voir ui.tom)

def view(compteur: Int) -> String:
    return ui.window(480, 320, "Compteur", "white",
        ui.column(10, 16, [
            ui.text("", concat("Compteur : ", to_string(compteur)), 16, "black", false),
            ui.button("inc", "+1", "blue", "white")]))

def main() -> Int:
    let compteur = 0
    let fini = false
    while not fini:
        let ev = ""
        unsafe:
            ev = cstr_to_string(tomui_frame(str_as_cstr(view(compteur))))
        if ev == "quit":
            fini = true
        if ev == "click:inc":
            compteur = compteur + 1
    return 0
```
(Exemple simplifié ; les 4 applications complètes sont dans `examples/`.)

## Outil `tomui`
- `tomui check <app.tom>` — vérifie l'application avec tomc 1.6.0.
- `tomui run <app.tom> [--headless --script f --snapshot f]` — compile et lance.
- `tomui build <app.tom> --target linux|windows [-o nom]` — produit l'exécutable.
- `tomui test` — lance la suite de tests du dépôt.

## Mode hors écran (tests et intégration continue)
Variables d'environnement : `TOMUI_HEADLESS=1`,
`TOMUI_SCRIPT=<fichier>` (une commande par ligne : `click <id>`,
`input <id> <valeur>`, `toggle <id>`, `select <id> <valeur>`,
`slide <id> <n>`, `tab <id> <n>`, `nav <id>`, `shot <fichier.ppm>`,
`quit`), `TOMUI_SNAPSHOT=<fichier>` (arbre de layout texte après chaque
image : type, id, rectangle, texte — c'est ce que les tests vérifient).

## Limites connues de la 1.0
- Rendu texte : police bitmap ASCII (32–126) ; les lettres accentuées des
  libellés ne sont pas dessinées (les chaînes restent valides, le glyphe
  est absent). Voir ARCHITECTURE.md, décision 3.
- Défilement : `scroll` découpe (clip) sans défilement interactif en 1.0.
- Fenêtre réelle (winit + wgpu) : le chemin compile dans la machine de
  développement (sans affichage) ; il a été **exercé et validé par
  Thomas sur PC Windows réel le 21 décembre 2026** (TOM UI 1.0), puis
  durci le 26 décembre 2026 (correctifs C1–C4 de la fiche du
  23 décembre 2026). Dans la machine de construction, le mode hors
  écran (headless) reste le chemin de test automatisé.
- Windows : exécutables produits en compilation croisée, exécutés sous
  Wine dans la machine de construction, et validés sur Windows réel
  par Thomas le 21 décembre 2026.
- Accessibilité : les widgets exposent id et libellé dans le snapshot
  (base pour un lecteur d'écran) ; pas d'intégration AT-SPI en 1.0.
- Animations : non incluses en 1.0 (l'état change par événement, l'image
  est redessinée entièrement) ; thèmes : couleurs explicites par widget
  et fond de fenêtre, pas de feuille de thème séparée.
