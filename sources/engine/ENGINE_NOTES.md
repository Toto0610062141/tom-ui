# TOM UI engine — notes d'implémentation

Crate `tomui-engine` 1.0.0, Rust edition 2021, compilé avec rustc/cargo
1.100.1 (VM de build). Contrat : `../../CONTRAT.md` (figé, non modifié).

## Le point critique du pont TOM ↔ moteur : le retour de chaîne

Tranché par lecture des sources du kit TOM 1.6.0, pas par supposition :

- `spec/ffi.md` §3.1 (FFI-C-01) : les retours `extern` admis sont
  scalaires, `Byte`, opaque, `CString`, `Option[opaque]`, `Unit` —
  **jamais `String`**. §4.6 (FFI-D-06) confirme : `String` en retour
  est interdit.
- Preuve par le compilateur : `tests/compiler/K140_extern_retour_string.tom`
  attend l'erreur `TOM-TYPE-023` (« type String non admis dans une
  signature extern ») pour `extern def c_nom() -> String`.
- La représentation interne `tom_str` du runtime
  (`runtime/tom_runtime.h` : `struct tom_str_hdr { size_t ref; int64_t
  len; char data[]; }`, compteur à 1 pour les chaînes produites) ne
  concerne donc **pas** ce pont : elle ne sert qu'à l'intérieur du code
  généré par tomc et aux `export def` (via `tom_ffi_str_from`), pas aux
  retours `extern`.

Conséquence : la simplification du contrat
(`extern def tomui_frame(spec: CString) -> String`) n'est pas
compilable telle quelle par tomc 1.6.0. Le pont réel, implémenté ici :

```c
const char* tomui_frame(const char* spec);
void        tomui_free_string(char* s);   /* exporte, voir plus bas */
```

Durée de vie du retour — **statique / persistante** : conformément à
FFI-E-18, un `CString` rendu par un `extern` est *emprunté* à la
bibliothèque C et TOM **ne le libère jamais**. `tomui_frame` retourne
donc un pointeur sur un **tampon global du moteur** (`static
EVENT_BUFFER: Mutex<Option<CString>>`), recopié à chaque appel et
valide jusqu'à l'appel suivant. Aucune fuite, aucune libération à la
charge de l'appelant. Le paramètre `spec` arrive de la même façon en
`const char*` NUL-terminé (emprunté, lu sans être conservé).

Côté TOM, le module `ui.tom` déclare :

```tom
extern def tomui_frame(spec: CString) -> CString
```

et, dans un bloc `unsafe:`, convertit **immédiatement** le résultat
par `cstr_to_string` (prélude FFI, FFI-E-17 : copie jusqu'au premier
NUL — complète ici, le moteur n'émet aucun NUL interne dans les
événements). La copie doit précéder tout nouvel appel à `tomui_frame`,
puisque l'appel suivant recopie le tampon.

`tomui_free_string` reste exporté pour d'autres consommateurs C
éventuels, mais le chemin TOM **ne l'appelle pas** et le moteur ne
compte pas dessus. Il est d'ailleurs implémenté comme un **no-op dans
tous les cas** : le moteur reste propriétaire de toutes les chaînes
qu'il produit, et libérer un pointeur étranger serait un comportement
indéfini — le no-op est le seul comportement sûr.

## Choix headless

- `shot <fichier.ppm>` : traité comme événement **interne** — il écrit
  le PPM du frame courant (buffer du frame en cours, déjà rendu) puis
  l'appel à `tomui_frame` continue de consommer le script jusqu'au
  prochain événement réel, qu'il retourne. Un `shot` ne consomme donc
  jamais le tour de l'application.
- Chaque autre commande consomme exactement un tour et retourne la
  chaîne au format du contrat §1 (`click:<id>`, `input:<id>:<valeur>`,
  etc.). Commande inconnue : ignorée. Script épuisé : `"quit"`, de
  façon permanente.
- Le headless est actif si `TOMUI_HEADLESS=1` **ou** si `TOMUI_SCRIPT`
  est défini. Le script est lu une seule fois (premier frame), depuis
  le fichier désigné par `TOMUI_SCRIPT`.
- `TOMUI_SNAPSHOT=<fichier>` : le snapshot texte du layout (§3 du
  contrat) est réécrit à **chaque** frame.
- Sans headless et sans feature `window` (build `--no-default-features`),
  `tomui_frame` retourne `"quit"` : il n'y a aucun canal d'événements.

## Mode fenêtre (feature `window`, activée par défaut)

- winit 0.30.13 + wgpu 24.0.5 (+ pollster 0.4). La boucle d'événements
  est **pompée** à chaque appel à `tomui_frame`
  (`EventLoopExtPumpEvents::pump_app_events`, ~10 ms), ce qui permet au
  programme TOM de garder sa boucle `render → poll_event` en un seul
  extern sans céder le fil principal à winit.
- Présentation : le buffer logiciel RGBA est téléversé dans une texture
  `Rgba8Unorm` (recréée si la taille change) et dessiné en triangle
  plein écran par un pipeline WGSL minimal. Le rendu logiciel reste la
  source de vérité.
- Souris : `CursorMoved` + clic gauche → hit-test sur le dernier
  layout (coordonnées mises à l'échelle fenêtre → buffer). Selon le
  widget : button → `click:`, checkbox/switch → `toggle:`, navbar →
  `nav:`, slider → `slide:` (valeur calculée de la position x),
  tabbar → `tab:` (index), dropdown → `select:` (option suivante,
  cyclique), textfield/textarea → focus (pas d'événement).
- Clavier : pour le champ focalisé, tampon de saisie par champ
  (initialisé avec la `value` de la spec) ; chaque caractère ajouté
  retourne `input:<id>:<valeur>` au frame suivant, `Backspace` efface
  sans événement, `Entrée` retourne `input:<id>:<valeur>`.
- Fermeture de la fenêtre → `quit`.
- Échec d'initialisation (pas d'affichage, pas de GPU) : intercepté
  (`catch_unwind` + résultats), le mode fenêtre se désactive et
  `tomui_frame` retourne `quit` plutôt que de planter le programme TOM.

**État réel** : aucun affichage n'existe dans la VM de build
(pas de serveur X/Wayland) ; ce chemin y est vérifié par compilation
uniquement, et le mode headless y est testé de bout en bout. Le chemin
fenêtre a été **exercé et validé par Thomas sur PC Windows réel le
21 décembre 2026** (TOM UI 1.0), puis durci le 26 décembre 2026
(correctifs C1–C4 de la fiche du 23 décembre 2026).

## Layout et rendu — choix v1

- Texte : police bitmap 5×7 intégrée (ASCII 32–126), échelle
  `max(1, size/7)`, largeur de caractère `6 × échelle`, hauteur de
  texte `7 × échelle`. `bold=1` dessine chaque pixel décalé de 1 px.
- Hauteurs par défaut : button 36, textfield 36, textarea 72,
  checkbox/switch/slider 24, dropdown 36, navbar 48, tabbar 36,
  divider 9 (ligne au milieu), spacer `h` (défaut 8), image `h`
  (défaut 80), graph `h` (défaut 120), texte `7 × échelle`.
- Largeurs intrinsèques : texte/bouton/checkbox/switch/tabbar calculées
  du texte ; textfield/textarea/dropdown/slider/graph 200 ; image `w`
  (défaut 100). En `column`, les enfants prennent la largeur intérieure
  ; en `row`, les enfants non-`flex` prennent leur largeur intrinsèque
  et les `flex` se partagent le reste au prorata de `grow` (le dernier
  flex absorbe l'arrondi).
- `scroll` v1 : empile comme `column`, le rendu clippe les enfants au
  rectangle du nœud ; pas de défilement réel (conforme au contrat).
- `dialog` v1 : bloc (carte) dans le flux, pas de superposition modale.
- `center` : premier enfant seulement, largeur intrinsèque, centré.
- Ombre : rectangle arrondi décalé de `shadow` px, gris semi-transparent
  (alpha 90) mélangé au buffer. Coins arrondis : test de distance aux
  centres des coins. Bordure : périmètre 1 px.
- `image` : si `path` non vide, chargement PPM P6 / PGM P5 binaire
  (en-tête à jetons, commentaires `#` acceptés, maxval ≤ 255) et
  mise à l'échelle au plus proche voisin ; en cas d'échec, rectangle
  `bg` (défaut lightgray).
- `graph` : barres verticales, hauteur proportionnelle à
  `value / max` (`max` = attribut `max` ou maximum des valeurs).
- Parsing : jamais de panic — ligne de type inconnu ignorée, attribut
  sans valeur ignoré, indentation orpheline rattachée au dernier
  frère, spec sans `window` unique enveloppée dans une fenêtre
  800×600 par défaut. Échappements reconnus dans les valeurs entre
  guillemets : `\"`, `\\`, `\n` uniquement (contrat §2).
- État global : dernier arbre/layout et dernier buffer conservés dans
  un `Mutex` (`ENGINE`), file d'événements du script ; le code est sûr
  sauf l'ABI C elle-même. `tomui_frame` attrape tout panic
  (`catch_unwind`) et retourne `"quit"` dans ce cas.

## Tests

- Unitaires (dans `src/lib.rs`) : parsing (structure, échappements,
  lignes inconnues, specs malformées sans panic), positions exactes de
  layout (cas column+row chiffré à la main), flex en row, pixels de
  rendu (fond, texte non vide, barre de graph), format du snapshot,
  export PPM, couleurs.
- Intégration (`tests/abi.rs`) : bout en bout via l'ABI C en headless
  scripté — séquence complète d'événements (click, shot + PPM vérifié,
  input, toggle, select, slide, tab, nav, quit permanent), snapshot
  écrit, pointeur NULL toléré, et sémantique du tampon statique
  vérifiée (contenu copié avant l'appel suivant, `tomui_free_string`
  no-op sans effet sur la suite).
- Non testé : le chemin fenêtre/wgpu en réel (pas d'affichage, voir
  ci-dessus) ; le chargement d'image PPM n'est couvert que par le code
  de repli (pas de fixture binaire dans la suite).
