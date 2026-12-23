# Erratum au CONTRAT.md §1 (constaté à l'intégration, 21 déc. 2026)

Le contrat prévoyait `extern def tomui_frame(spec: CString) -> String`.
tomc 1.6.0 refuse tout retour `String` d'un extern (FFI 1.3, FFI-D-06,
diagnostic TOM-TYPE-023, test K140 du kit). Forme réelle, prouvée par
les 4 applications : `extern def tomui_frame(spec: CString) -> CString`,
retour converti aussitôt par `cstr_to_string`, tampon statique côté
moteur jamais libéré par TOM (FFI-E-18). Le reste du contrat est
inchangé. Détail : sources/engine/ENGINE_NOTES.md et TOM_NOTES.md.
