//! Test de bout en bout via l'ABI C, en mode headless scripte.
//! Un seul test : les variables d'environnement et l'etat global du
//! moteur sont partages entre threads de test.
//!
//! Contrat de duree de vie (FFI-E-18) : le pointeur retourne par
//! tomui_frame designe le tampon statique du moteur ; l'appelant ne le
//! libere JAMAIS. On copie la chaine, sans appeler tomui_free_string.

use std::ffi::{CStr, CString};

fn call_frame(spec: &str) -> String {
    let c = CString::new(spec).unwrap();
    let out = unsafe { tomui_engine::tomui_frame(c.as_ptr()) };
    assert!(!out.is_null());
    // Copie immediate (equivalent de cstr_to_string cote TOM), pas de free.
    unsafe { CStr::from_ptr(out) }.to_string_lossy().into_owned()
}

#[test]
fn headless_script_end_to_end() {
    let dir = std::env::temp_dir().join("tomui_engine_abi_test");
    let _ = std::fs::create_dir_all(&dir);
    let script_path = dir.join("script.txt");
    let shot_path = dir.join("frame.ppm");
    let snap_path = dir.join("snapshot.txt");
    std::fs::write(
        &script_path,
        format!(
            "click inc\nshot {}\ninput name Bob\ntoggle opt\nselect color vert\nslide vol 42\ntab tabs 2\nnav home\n",
            shot_path.display()
        ),
    )
    .unwrap();

    std::env::set_var("TOMUI_HEADLESS", "1");
    std::env::set_var("TOMUI_SCRIPT", script_path.to_str().unwrap());
    std::env::set_var("TOMUI_SNAPSHOT", snap_path.to_str().unwrap());

    let spec = "window w=320 h=200 title=\"Counter\" bg=white\n  column gap=6 padding=10\n    text value=\"Compteur\" size=21\n    button id=inc label=\"+1\"\n    textfield id=name value=\"\"\n    checkbox id=opt checked=0 label=\"Option\"\n    slider id=vol value=10 min=0 max=100\n";

    // Frame 1 : consomme "click inc".
    assert_eq!(call_frame(spec), "click:inc");
    // Frame 2 : "shot" ecrit le PPM puis retourne l'evenement suivant.
    assert_eq!(call_frame(spec), "input:name:Bob");
    let ppm = std::fs::read(&shot_path).expect("le shot doit avoir ecrit le PPM");
    assert!(ppm.starts_with(b"P6\n320 200\n255\n"));
    // Frames suivantes.
    assert_eq!(call_frame(spec), "toggle:opt");
    assert_eq!(call_frame(spec), "select:color:vert");
    assert_eq!(call_frame(spec), "slide:vol:42");
    assert_eq!(call_frame(spec), "tab:tabs:2");
    assert_eq!(call_frame(spec), "nav:home");
    // Script epuise -> quit, et reste quit.
    assert_eq!(call_frame(spec), "quit");
    assert_eq!(call_frame(spec), "quit");

    // Snapshot du layout ecrit a chaque frame.
    let snap = std::fs::read_to_string(&snap_path).unwrap();
    assert!(snap.contains("window id=- rect=0,0,320,200"));
    assert!(snap.contains("button id=inc"));
    assert!(snap.contains("slider id=vol"));

    // Spec nulle / malformee : jamais de crash, reponse chaine valide.
    let out = unsafe { tomui_engine::tomui_frame(std::ptr::null()) };
    assert!(!out.is_null());

    // Tampon statique persistant : le contenu est copie par l'appelant
    // avant l'appel suivant (le pointeur n'est garanti que jusqu'a
    // l'appel suivant), et tomui_free_string — sur ce pointeur ou NULL —
    // est un no-op sans effet : le frame suivant fonctionne toujours.
    let spec2 = CString::new("window w=80 h=60\n").unwrap();
    let p1 = unsafe { tomui_engine::tomui_frame(spec2.as_ptr()) };
    assert!(!p1.is_null());
    let copie = unsafe { CStr::from_ptr(p1) }.to_string_lossy().into_owned();
    assert_eq!(copie, "quit"); // script deja epuise
    unsafe { tomui_engine::tomui_free_string(p1 as *mut std::os::raw::c_char) };
    unsafe { tomui_engine::tomui_free_string(std::ptr::null_mut()) };
    assert_eq!(call_frame(spec), "quit");
}
