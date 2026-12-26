# TOM UI 1.0 — Architecture (décisions du lancement, 21 décembre 2026)

## Base vérifiée
- tomc 1.6.0 « TOM Flow » reconstruit depuis l'archive officielle
  TOM-Developer-Kit-1.6.zip : `tomc 1.6.0 (TOM 1.6, backends C11 et LLVM)`.
  Compilateur GELÉ : aucune source du kit n'est modifiée par ce chantier.
- Aucun usage de std.flow ni de style chaîné (arbitrages des 16–17 déc. 2026) :
  TOM UI s'écrit en TOM ordinaire 1.6.0.
- SENTINEL GPX : abandonné le 16 déc. 2026, hors périmètre, non démarré.

## Décisions techniques
1. **Pont TOM ↔ Rust par la FFI 1.3 officielle** (spec/ffi.md du kit, OD-097) :
   modules `unsafe module`, `extern def`, types CString/String, liaison par
   `tomc build --link`. Le préparatoire du 10 déc. craignait un socle FFI
   limité aux scalaires (état 1.1.1) ; la 1.3 livrée dans la 1.6.0 lève ce
   risque n° 1 sans aucune extension du langage.
2. **État 100 % côté TOM, moteur sans état métier** : l'application garde
   son état, reconstruit l'arbre de widgets (chaîne spec, voir CONTRAT.md)
   à chaque tour et reçoit UN événement par appel `tomui_frame`. Boucle
   réactive simple, déterministe, testable hors écran.
3. **Moteur Rust à rendu logiciel d'abord** : layout et dessin dans un
   buffer RGBA (source de vérité des tests, captures PPM), présenté à
   l'écran par winit + wgpu (le buffer est téléversé en texture). Choix
   justifié : le rendu est identique partout et vérifiable sans affichage ;
   wgpu sert de couche de présentation, pas de moteur de dessin.
   cosmic-text écarté pour la v1 : police bitmap 5x7 intégrée, zéro
   dépendance de polices système, métriques exactes pour les tests.
   Limite assumée : ASCII 32–126 seulement en v1 (accents non rendus dans
   le buffer ; les chaînes TOM restent UTF-8, seuls les glyphes manquent).
4. **Async porté par la boucle d'événements du moteur** (risque n° 4 du
   préparatoire) : TOM 1.6.0 n'a pas de modèle async ; TOM UI ne promet
   pas d'async dans le langage.
5. **Windows** : cross-compilation (mingw + cible Rust windows-gnu) ;
   exécution sous Wine dans cette VM pour les contrôles automatisés,
   et **validation sur PC Windows réel par Thomas le 21 décembre 2026**
   (TOM UI 1.0).
