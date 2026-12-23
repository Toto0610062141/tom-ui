# TOM UI — Notes côté TOM (écarts et mécanismes prouvés)

Kit de référence : TOM 1.6.0, `build/tomc --version` = « tomc 1.6.0 ».
Aucun usage de `std.flow`, aucune syntaxe chaînée.

## 1. Forme exacte de l'extern `tomui_frame`

Le contrat (§1) décrit `extern def tomui_frame(spec: CString) -> String`.
Cette forme est **refusée par tomc 1.6.0** : la FFI 1.3 interdit un
retour `String` d'un `extern` (spec/ffi.md FFI-C-01 et FFI-D-06 ;
test du kit K140 : `TOM-TYPE-023`, « type String non admis dans une
signature extern »).

Forme retenue dans les 4 applications, prouvée par `tomc check` :

```tom
extern def tomui_frame(spec: CString) -> CString
```

et conversion immédiate du retour par `cstr_to_string(...)`, avec
`str_as_cstr(spec)` pour l'argument, **à l'intérieur d'un bloc
`unsafe:`** (test du kit K144 : TOM-TYPE-021 hors bloc unsafe).
Conséquence pour le moteur Rust : `tomui_frame` doit rendre un
`const char*` terminé par NUL (chaîne statique ou tampon persistant
côté moteur — TOM ne le libère jamais, FFI-E-18), pas une `String`.

## 2. Mécanisme d'import local retenu : copie de `ui.tom`

Prouvé par expériences avec tomc 1.6.0 :

- `import util` dans `examples/modules` du kit résout le fichier
  `util.tom` situé **dans le même dossier** que le fichier important,
  quel que soit le répertoire courant.
- Un import pointé (`import lib.ui`) résout un sous-dossier relatif
  vers le bas ; la remontée vers un dossier parent (`import ..lib.ui`)
  est refusée (TOM-PARSE-001).

Donc `examples/<app>/main.tom` ne peut pas importer directement
`sources/ui/ui.tom`. Mécanisme retenu : **une copie de `ui.tom` dans
chaque dossier d'application**, `import ui`. Le test
`tests/test_check_apps.sh` vérifie par `cmp` que chaque copie est
identique à la source canonique `sources/ui/ui.tom`.

## 3. `tomc check` sur un module seul

`tomc check sources/ui/ui.tom` rend exactement un diagnostic :
`TOM-NAME-004` (« point d'entrée main absent »). C'est le comportement
de tomc 1.6.0 pour **tout** module sans `main`, y compris ceux du kit
(`examples/modules/util.tom`, `stdlib/text.tom` donnent le même
diagnostic). La vérification complète de `ui.tom` se fait donc via
les 4 applications qui l'importent : `tomc check` y rend le code 0
sans aucun diagnostic. Le script de test encode cette règle.

## 4. Conflit de nom évité

Une première version de `ui.tom` importait `std.text` pour son
`slice` : refus `TOM-NAME-009` (l'alias « text » est pris par la
fonction widget `text`). `ui.tom` implémente donc son propre
découpage octet (`slice_octets`, prélude `string_bytes` /
`string_from_bytes`) et n'importe rien.
