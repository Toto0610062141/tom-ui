# TOM UI — Contrat d'interface v1 (figé au lancement, 21 déc. 2026)

## Architecture
- tomc 1.6.0 GELÉ, non modifié. Applications en TOM ordinaire 1.6.0.
  Aucun usage de std.flow, aucune syntaxe chaînée supposée.
- Une application TOM UI est un programme TOM `unsafe module` qui :
  1. maintient son état dans des variables locales de `main`,
  2. construit l'arbre de widgets sous forme d'une chaîne (spec, §2)
     avec les fonctions du module TOM `ui.tom` (composition ordinaire,
     tableaux, lambdas `x => expr`),
  3. boucle : `tomui_render(spec)` puis `tomui_poll_event()` (extern,
     FFI 1.3, CString/Int) jusqu'à l'événement `quit`.
- Le moteur Rust expose une ABI C (staticlib `libtomui_engine.a`) :
    int64_t tomui_render(const char* spec);        // TOM: extern def tomui_render(s: CString) -> Int
    // événement : code retourné + tampon
    int64_t tomui_poll_event(void);                // code événement
    // l'identifiant du widget et la valeur sont lus via tomui_event_target()/tomui_event_value()
  Simplification v1 DÉCIDÉE : un seul extern suffit côté TOM —
    extern def tomui_frame(spec: CString) -> String
  Le moteur rend la spec, attend/consomme UN événement (mode fenêtre :
  événement winit réel ; mode headless : événement scripté), et retourne
  une chaîne TOM : "" (rien), "quit", "click:<id>", "toggle:<id>",
  "input:<id>:<valeur>", "select:<id>:<valeur>", "slide:<id>:<entier>",
  "tab:<id>:<index>", "nav:<id>". L'état reste 100 % côté TOM :
  l'application interprète l'événement, met à jour son état, reconstruit
  la spec. C'est la boucle réactive de la v1, documentée comme telle.
  Mode headless : variables d'env TOMUI_HEADLESS=1, TOMUI_SCRIPT=fichier
  (une commande par ligne : click <id> | input <id> <valeur> |
  toggle <id> | select <id> <valeur> | slide <id> <n> | tab <id> <n> |
  nav <id> | shot <fichier.ppm> | quit), TOMUI_SNAPSHOT=fichier
  (dump texte du layout final : une ligne par nœud, voir §3).
  Quand le script est épuisé, tomui_frame retourne "quit".

## 2. Format de spec (une ligne par nœud, indentation = 2 espaces/niveau)
window w=<int> h=<int> title="<texte>" bg=<couleur>
column gap=<int> padding=<int>            (conteneurs : column,row,stack,
row ...                                     grid cols=<int>, scroll, center,
padding p=<int>                             flex grow=<int>)
center
container bg=<couleur> border=<couleur> radius=<int> shadow=<int>
card ...
text value="<texte>" size=<int> color=<couleur> bold=1 id=<id>
button id=<id> label="<texte>" bg=<couleur> color=<couleur>
textfield id=<id> value="<texte>" placeholder="<texte>"
textarea id=<id> value="<texte>"
checkbox id=<id> checked=0|1 label="<texte>"
switch id=<id> checked=0|1 label="<texte>"
slider id=<id> value=<int> min=<int> max=<int>
dropdown id=<id> value="<texte>" options="a|b|c"
image id=<id> path="<chemin ppm/pgm ou ''>" w=<int> h=<int> bg=<couleur>
list ... (conteneur vertical simple, enfants = lignes)
tabbar id=<id> active=<int> tabs="a|b|c"
navbar title="<texte>" id=<id>
dialog title="<texte>" ... (rendu comme carte centrée par dessus : v1 = bloc)
divider
spacer h=<int>
graph id=<id> values="1,2,3" max=<int> color=<couleur>  (barres, pour Dashboard)
Couleur : #RRGGBB ou nom (white,black,red,green,blue,gray,lightgray,
darkgray,orange,purple,yellow,transparent). Échappement dans les valeurs
entre guillemets : \" et \\ et \n seulement. Attributs inconnus : ignorés.
Attribut manquant : valeur par défaut raisonnable. JAMAIS de panic sur
une spec malformée : ignorer la ligne, continuer.

## 3. Snapshot de layout (tests)
Une ligne par nœud visible, ordre de parcours :
<kind> id=<id|-> rect=<x>,<y>,<w>,<h> text="<value|label|title>"
Le moteur écrit ce fichier à chaque frame si TOMUI_SNAPSHOT est défini.

## 4. Rendu
- Rendu logiciel déterministe dans un buffer RGBA (source de vérité des
  tests) : fonds, bordures, rayon, ombre simple (décalage + gris),
  texte en police bitmap 5x7 intégrée (ASCII 32..126, échelle = size/7
  min 1), graphes en barres, cases à cocher, curseur de slider, etc.
- Présentation fenêtre : feature cargo `window` (activée par défaut) :
  winit + wgpu, la surface affiche le buffer logiciel téléversé en
  texture. Aucun affichage dans la VM de build : ce chemin COMPILE et
  est déclaré NON TESTÉ en réel tant qu'aucun lancement avec affichage
  n'a eu lieu. Le mode headless, lui, est testé.
- Export PPM (P6) du buffer pour les captures `shot`.

## 5. CLI tomui (outils, cohérente avec tomc)
tomui check <app.tom>   -> tomc check + validation de la spec produite à sec (si possible)
tomui run <app.tom> [--headless --script f --snapshot f]
tomui build <app.tom> --target linux|windows [-o nom]
tomui test              -> lance la suite de tests du dépôt
Implémentation : script Python 3 (tools/tomui) appelant tomc build
--link libtomui_engine.a (+ TOM_CC pour windows) puis l'exécutable.
