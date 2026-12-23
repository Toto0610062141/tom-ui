# TOM UI 1.0

Bibliothèque d'interface graphique pour le langage **TOM** : un moteur de
rendu écrit en Rust (wgpu) qui dessine ses propres pixels, et une couche
interface écrite en TOM. 26 widgets, 4 applications d'exemple.

Validée de bout en bout le 21 décembre 2026 (fenêtre réelle et calcul
confirmés sur PC Windows).

## Contenu

- `sources/engine/` — le moteur Rust (fenêtre, rendu wgpu, police bitmap).
- `sources/ui/ui.tom` — la bibliothèque d'interface en TOM (les widgets).
- `examples/` — les 4 applications en TOM : `hello`, `counter`,
  `calculator`, `dashboard` (chacune : `main.tom` + `ui.tom`).
- `documentation/` — architecture, guide et erratum du contrat.
- `tests/` — scénarios de test et instantanés de référence.
- `tools/` — les outils de construction (`tomui`, chaîne Windows mingw).
- `CONTRAT.md`, `TOM_NOTES.md` — le contrat d'interface et les notes.

## Limite connue

Le texte dessiné par le moteur est en ASCII : pas d'accents affichés.

Les exécutables Windows des applications d'exemple sont publiés dans les
*Releases* du dépôt `tom-ui-test`.
