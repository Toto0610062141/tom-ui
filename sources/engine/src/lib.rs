//! TOM UI engine — moteur de rendu logiciel deterministe + presentation
//! fenetre optionnelle (feature `window`, winit + wgpu).
//!
//! Contrat : voir CONTRAT.md (fige). Point critique du pont FFI, tranche
//! par lecture du kit TOM 1.6.0 (spec/ffi.md FFI-C-01 / FFI-D-06 et test
//! tests/compiler/K140_extern_retour_string.tom) : un `extern def` TOM ne
//! peut PAS retourner `String` (TOM-TYPE-023). `tomui_frame` retourne
//! donc un `const char*` a duree de vie statique/persistante (tampon
//! global du moteur, recopie a chaque appel), que TOM ne libere jamais
//! (FFI-E-18) et convertit par `cstr_to_string`. Voir ENGINE_NOTES.md.

mod font;
#[cfg(feature = "window")]
mod window;

use std::collections::BTreeMap;
use std::ffi::{CStr, CString};
use std::os::raw::c_char;
use std::sync::Mutex;

// ---------------------------------------------------------------- parse

pub const KINDS: &[&str] = &[
    "window", "column", "row", "stack", "grid", "scroll", "center", "padding", "flex",
    "container", "card", "dialog", "list", "text", "button", "textfield", "textarea",
    "checkbox", "switch", "slider", "dropdown", "image", "tabbar", "navbar", "divider",
    "spacer", "graph",
];

#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub kind: String,
    pub attrs: BTreeMap<String, String>,
    pub children: Vec<Node>,
    pub rect: (i32, i32, i32, i32), // x, y, w, h
}

impl Node {
    pub fn s(&self, k: &str) -> &str {
        self.attrs.get(k).map(|v| v.as_str()).unwrap_or("")
    }
    pub fn s_or<'a>(&'a self, k: &str, d: &'a str) -> &'a str {
        self.attrs.get(k).map(|v| v.as_str()).unwrap_or(d)
    }
    pub fn i(&self, k: &str, d: i32) -> i32 {
        self.attrs
            .get(k)
            .and_then(|v| v.trim().parse::<i32>().ok())
            .unwrap_or(d)
    }
    pub fn id(&self) -> &str {
        self.s("id")
    }
    pub fn display_text(&self) -> String {
        for k in ["value", "label", "title", "text"] {
            let v = self.s(k);
            if !v.is_empty() {
                return v.to_string();
            }
        }
        String::new()
    }
}

/// Decoupe une ligne en (premier mot, reste).
fn tokenize_attrs(rest: &str) -> Vec<(String, String)> {
    let chars: Vec<char> = rest.chars().collect();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < chars.len() {
        while i < chars.len() && chars[i] == ' ' {
            i += 1;
        }
        if i >= chars.len() {
            break;
        }
        // cle
        let mut key = String::new();
        while i < chars.len() && chars[i] != '=' && chars[i] != ' ' {
            key.push(chars[i]);
            i += 1;
        }
        if i >= chars.len() || chars[i] != '=' {
            // attribut sans valeur : ignore
            while i < chars.len() && chars[i] != ' ' {
                i += 1;
            }
            continue;
        }
        i += 1; // '='
        let mut val = String::new();
        if i < chars.len() && chars[i] == '"' {
            i += 1;
            while i < chars.len() && chars[i] != '"' {
                if chars[i] == '\\' && i + 1 < chars.len() {
                    match chars[i + 1] {
                        'n' => val.push('\n'),
                        '"' => val.push('"'),
                        '\\' => val.push('\\'),
                        other => {
                            val.push('\\');
                            val.push(other);
                        }
                    }
                    i += 2;
                } else {
                    val.push(chars[i]);
                    i += 1;
                }
            }
            if i < chars.len() {
                i += 1; // guillemet fermant
            }
        } else {
            while i < chars.len() && chars[i] != ' ' {
                val.push(chars[i]);
                i += 1;
            }
        }
        if !key.is_empty() {
            out.push((key, val));
        }
    }
    out
}

/// Parse la spec complete. Jamais de panic : lignes malformees ou types
/// inconnus ignores.
pub fn parse_spec(spec: &str) -> Node {
    let mut lines: Vec<(usize, Node)> = Vec::new();
    for raw in spec.lines() {
        if raw.trim().is_empty() {
            continue;
        }
        let indent = (raw.len() - raw.trim_start_matches(' ').len()) / 2;
        if indent > 256 {
            continue; // profondeur bornee (fiche C3) : ligne ignoree
        }
        let content = raw.trim_start();
        let kind_end = content.find(' ').unwrap_or(content.len());
        let kind = &content[..kind_end];
        if !KINDS.contains(&kind) {
            continue; // ligne inconnue / malformee : ignoree
        }
        let mut attrs = BTreeMap::new();
        for (k, v) in tokenize_attrs(&content[kind_end..]) {
            attrs.insert(k, v);
        }
        lines.push((
            indent,
            Node {
                kind: kind.to_string(),
                attrs,
                children: Vec::new(),
                rect: (0, 0, 0, 0),
            },
        ));
    }
    let mut pos = 0usize;
    let roots = build_tree(&lines, &mut pos, 0);
    if roots.len() == 1 && roots[0].kind == "window" {
        roots.into_iter().next().unwrap()
    } else {
        // Spec sans window unique : on enveloppe dans une fenetre par defaut.
        let mut attrs = BTreeMap::new();
        attrs.insert("w".to_string(), "800".to_string());
        attrs.insert("h".to_string(), "600".to_string());
        Node {
            kind: "window".to_string(),
            attrs,
            children: roots,
            rect: (0, 0, 0, 0),
        }
    }
}

fn build_tree(lines: &[(usize, Node)], pos: &mut usize, depth: usize) -> Vec<Node> {
    let mut out: Vec<Node> = Vec::new();
    while *pos < lines.len() {
        let ind = lines[*pos].0;
        if ind < depth {
            break;
        }
        if ind > depth {
            // Orphelin (saut d'indentation) : rattache au dernier frere.
            if out.is_empty() {
                *pos += 1;
                continue;
            }
            let sub = build_tree(lines, pos, ind);
            if let Some(last) = out.last_mut() {
                last.children.extend(sub);
            }
            continue;
        }
        let mut node = lines[*pos].1.clone();
        *pos += 1;
        node.children = build_tree(lines, pos, depth + 1);
        out.push(node);
    }
    out
}

// ---------------------------------------------------------------- colors

pub type Color = [u8; 4]; // RGBA

pub fn parse_color(s: &str) -> Color {
    let s = s.trim();
    if let Some(hex) = s.strip_prefix('#') {
        if hex.len() == 6 {
            let p = |a: &str| u8::from_str_radix(a, 16).unwrap_or(0);
            return [p(&hex[0..2]), p(&hex[2..4]), p(&hex[4..6]), 255];
        }
        return [0, 0, 0, 255];
    }
    match s {
        "white" => [255, 255, 255, 255],
        "black" => [0, 0, 0, 255],
        "red" => [220, 40, 40, 255],
        "green" => [40, 170, 70, 255],
        "blue" => [50, 100, 210, 255],
        "gray" | "grey" => [128, 128, 128, 255],
        "lightgray" | "lightgrey" => [211, 211, 211, 255],
        "darkgray" | "darkgrey" => [90, 90, 90, 255],
        "orange" => [240, 140, 30, 255],
        "purple" => [140, 60, 180, 255],
        "yellow" => [240, 200, 40, 255],
        "transparent" => [0, 0, 0, 0],
        _ => [0, 0, 0, 255],
    }
}

// ---------------------------------------------------------------- layout

pub fn text_scale(size: i32) -> i32 {
    (size / 7).max(1)
}
pub fn text_width(text: &str, size: i32) -> i32 {
    text.chars().count() as i32 * 6 * text_scale(size)
}
pub fn text_height(size: i32) -> i32 {
    7 * text_scale(size)
}

fn pad_of(n: &Node) -> i32 {
    if n.attrs.contains_key("padding") {
        n.i("padding", 0)
    } else if n.attrs.contains_key("p") {
        n.i("p", 0)
    } else {
        match n.kind.as_str() {
            "card" => 12,
            "dialog" => 16,
            "container" => 8,
            _ => 0,
        }
    }
}

pub fn intrinsic_width(n: &Node) -> i32 {
    match n.kind.as_str() {
        "text" => text_width(n.s("value"), n.i("size", 14)),
        "button" => text_width(n.s("label"), 14) + 24,
        "checkbox" | "switch" => {
            let mark = if n.kind == "checkbox" { 20 } else { 44 };
            mark + if n.s("label").is_empty() {
                0
            } else {
                8 + text_width(n.s("label"), 14)
            }
        }
        "textfield" | "textarea" | "dropdown" | "slider" | "graph" => 200,
        "navbar" => 200,
        "image" => n.i("w", 100),
        "spacer" | "divider" => 0,
        "tabbar" => {
            let tabs: Vec<&str> = n.s("tabs").split('|').collect();
            tabs.iter().map(|t| text_width(t, 14) + 20).sum()
        }
        "row" => {
            let gap = n.i("gap", 0);
            let sum: i32 = n.children.iter().map(intrinsic_width).sum();
            sum + gap * (n.children.len() as i32 - 1).max(0) + 2 * pad_of(n)
        }
        "grid" => {
            let cols = n.i("cols", 2).max(1);
            let m = n.children.iter().map(intrinsic_width).max().unwrap_or(0);
            cols * m + 2 * pad_of(n)
        }
        "flex" => n.children.first().map(intrinsic_width).unwrap_or(0),
        "window" => n.i("w", 800),
        _ => {
            // column, list, scroll, center, padding, container, card, dialog, stack
            let m = n.children.iter().map(intrinsic_width).max().unwrap_or(0);
            m + 2 * pad_of(n)
        }
    }
}

fn leaf_height(n: &Node) -> i32 {
    match n.kind.as_str() {
        "text" => text_height(n.i("size", 14)),
        "button" => 36,
        "textfield" => 36,
        "textarea" => 72,
        "checkbox" | "switch" | "slider" => 24,
        "dropdown" => 36,
        "navbar" => 48,
        "tabbar" => 36,
        "divider" => 9,
        "spacer" => n.i("h", 8),
        "image" => n.i("h", 80),
        "graph" => n.i("h", 120),
        _ => 0,
    }
}

fn is_leaf(n: &Node) -> bool {
    matches!(
        n.kind.as_str(),
        "text" | "button" | "textfield" | "textarea" | "checkbox" | "switch" | "slider"
            | "dropdown" | "navbar" | "tabbar" | "divider" | "spacer" | "image" | "graph"
    ) && n.children.is_empty()
}

/// Pose l'arbre : remplit rect pour chaque noeud, retourne la hauteur.
/// Bornes anti-debordement (fiche C2) : chaque dimension dans [1, 8192]
/// et produit plafonne a ~67 M de pixels ; si le produit depasse, la
/// plus grande dimension est reduite.
fn clamp_pixels(w: i32, h: i32) -> (i32, i32) {
    let mut w = w.clamp(1, 8192);
    let mut h = h.clamp(1, 8192);
    const MAX_PIXELS: i64 = 67_000_000;
    if w as i64 * h as i64 > MAX_PIXELS {
        if w >= h {
            w = (MAX_PIXELS / h as i64) as i32;
        } else {
            h = (MAX_PIXELS / w as i64) as i32;
        }
    }
    (w, h)
}

pub fn layout(n: &mut Node, x: i32, y: i32, w: i32) -> i32 {
    if is_leaf(n) {
        let h = leaf_height(n);
        n.rect = (x, y, w, h);
        return h;
    }
    match n.kind.as_str() {
        "window" => {
            let (ww, hh) = clamp_pixels(n.i("w", 800), n.i("h", 600));
            n.rect = (0, 0, ww, hh);
            let mut cy = 0;
            for c in n.children.iter_mut() {
                cy += layout(c, 0, cy, ww);
            }
            hh
        }
        "column" | "list" => {
            let pad = pad_of(n);
            let gap = n.i("gap", 0);
            let inner = (w - 2 * pad).max(0);
            let mut cy = y + pad;
            for (idx, c) in n.children.iter_mut().enumerate() {
                if idx > 0 {
                    cy += gap;
                }
                cy += layout(c, x + pad, cy, inner);
            }
            let h = cy - y + pad;
            n.rect = (x, y, w, h);
            h
        }
        "row" => {
            let pad = pad_of(n);
            let gap = n.i("gap", 0);
            let inner = (w - 2 * pad).max(0);
            let count = n.children.len() as i32;
            let gaps = gap * (count - 1).max(0);
            let mut fixed = 0i32;
            let mut total_grow = 0i32;
            let mut widths: Vec<i32> = Vec::new();
            for c in n.children.iter() {
                if c.kind == "flex" {
                    total_grow += c.i("grow", 1).max(0);
                    widths.push(-1);
                } else {
                    let iw = intrinsic_width(c);
                    fixed += iw;
                    widths.push(iw);
                }
            }
            let remaining = (inner - fixed - gaps).max(0);
            let mut flex_seen = 0i32;
            let mut flex_given = 0i32;
            for (idx, c) in n.children.iter().enumerate() {
                if c.kind == "flex" {
                    flex_seen += 1;
                    let grow = c.i("grow", 1).max(0);
                    let fw = if flex_seen == total_flex_count(&n.children) {
                        remaining - flex_given
                    } else if total_grow > 0 {
                        remaining * grow / total_grow
                    } else {
                        0
                    };
                    flex_given += fw;
                    widths[idx] = fw.max(0);
                }
            }
            let mut cx = x + pad;
            let mut maxh = 0i32;
            for (idx, c) in n.children.iter_mut().enumerate() {
                if idx > 0 {
                    cx += gap;
                }
                let cw = widths[idx];
                let ch = layout(c, cx, y + pad, cw);
                maxh = maxh.max(ch);
                cx += cw;
            }
            let h = maxh + 2 * pad;
            n.rect = (x, y, w, h);
            h
        }
        "stack" => {
            let mut maxh = 0i32;
            for c in n.children.iter_mut() {
                let ch = layout(c, x, y, w);
                maxh = maxh.max(ch);
            }
            n.rect = (x, y, w, maxh);
            maxh
        }
        "grid" => {
            let pad = pad_of(n);
            let gap = n.i("gap", 8);
            let cols = n.i("cols", 2).max(1);
            let inner = (w - 2 * pad).max(0);
            let cell = ((inner - gap * (cols - 1)) / cols).max(0);
            let mut cy = y + pad;
            let mut idx = 0usize;
            while idx < n.children.len() {
                let mut row_h = 0i32;
                for col in 0..cols as usize {
                    if idx + col >= n.children.len() {
                        break;
                    }
                    let ch = layout(
                        &mut n.children[idx + col],
                        x + pad + col as i32 * (cell + gap),
                        cy,
                        cell,
                    );
                    row_h = row_h.max(ch);
                }
                cy += row_h + gap;
                idx += cols as usize;
            }
            let h = if n.children.is_empty() {
                2 * pad
            } else {
                cy - gap - y + pad
            };
            n.rect = (x, y, w, h);
            h
        }
        "scroll" => {
            // v1 : empile comme column ; le rendu clippe au rect du noeud.
            let pad = pad_of(n);
            let gap = n.i("gap", 0);
            let inner = (w - 2 * pad).max(0);
            let mut cy = y + pad;
            for (idx, c) in n.children.iter_mut().enumerate() {
                if idx > 0 {
                    cy += gap;
                }
                cy += layout(c, x + pad, cy, inner);
            }
            let h = cy - y + pad;
            n.rect = (x, y, w, h);
            h
        }
        "center" => {
            let mut h = 0;
            if let Some(c) = n.children.first_mut() {
                let cw = intrinsic_width(c).min(w);
                h = layout(c, x + (w - cw) / 2, y, cw);
            }
            n.rect = (x, y, w, h);
            h
        }
        "padding" => {
            let p = n.i("p", n.i("padding", 8));
            let mut h = 0;
            if let Some(c) = n.children.first_mut() {
                h = layout(c, x + p, y + p, (w - 2 * p).max(0)) + 2 * p;
            }
            n.rect = (x, y, w, h);
            h
        }
        "flex" => {
            let mut h = 0;
            if let Some(c) = n.children.first_mut() {
                h = layout(c, x, y, w);
            }
            n.rect = (x, y, w, h);
            h
        }
        "container" | "card" | "dialog" => {
            let pad = pad_of(n);
            let gap = n.i("gap", 0);
            let inner = (w - 2 * pad).max(0);
            let mut cy = y + pad;
            for (idx, c) in n.children.iter_mut().enumerate() {
                if idx > 0 {
                    cy += gap;
                }
                cy += layout(c, x + pad, cy, inner);
            }
            let h = cy - y + pad;
            n.rect = (x, y, w, h);
            h
        }
        _ => {
            // Feuille inconnue ou conteneur non prevu : hauteur feuille.
            let h = leaf_height(n);
            n.rect = (x, y, w, h);
            h
        }
    }
}

fn total_flex_count(children: &[Node]) -> i32 {
    children.iter().filter(|c| c.kind == "flex").count() as i32
}

// ---------------------------------------------------------------- render

#[derive(Debug, Clone)]
pub struct Buffer {
    pub w: i32,
    pub h: i32,
    pub data: Vec<u8>, // RGBA
}

type Clip = (i32, i32, i32, i32); // x, y, w, h

fn clip_intersect(a: Clip, b: Clip) -> Clip {
    let x = a.0.max(b.0);
    let y = a.1.max(b.1);
    let r = (a.0 + a.2).min(b.0 + b.2);
    let bot = (a.1 + a.3).min(b.1 + b.3);
    (x, y, (r - x).max(0), (bot - y).max(0))
}

impl Buffer {
    pub fn new(w: i32, h: i32) -> Self {
        let (w, h) = clamp_pixels(w, h);
        Buffer {
            w,
            h,
            data: vec![0u8; (w as i64 * h as i64 * 4) as usize],
        }
    }
    fn set(&mut self, x: i32, y: i32, c: Color, clip: Clip) {
        if x < clip.0 || y < clip.1 || x >= clip.0 + clip.2 || y >= clip.1 + clip.3 {
            return;
        }
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            return;
        }
        let i = ((y * self.w + x) * 4) as usize;
        if c[3] == 255 {
            self.data[i] = c[0];
            self.data[i + 1] = c[1];
            self.data[i + 2] = c[2];
            self.data[i + 3] = 255;
        } else if c[3] > 0 {
            let a = c[3] as u32;
            for k in 0..3 {
                self.data[i + k] =
                    ((c[k] as u32 * a + self.data[i + k] as u32 * (255 - a)) / 255) as u8;
            }
            self.data[i + 3] = 255;
        }
    }
    pub fn pixel(&self, x: i32, y: i32) -> [u8; 4] {
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            return [0, 0, 0, 0];
        }
        let i = ((y * self.w + x) * 4) as usize;
        [self.data[i], self.data[i + 1], self.data[i + 2], self.data[i + 3]]
    }
    fn fill_rect(&mut self, r: Clip, c: Color, clip: Clip) {
        let r = clip_intersect(r, clip);
        for yy in r.1..r.1 + r.3 {
            for xx in r.0..r.0 + r.2 {
                self.set(xx, yy, c, clip);
            }
        }
    }
    fn fill_rounded(&mut self, r: Clip, radius: i32, c: Color, clip: Clip) {
        if radius <= 0 {
            self.fill_rect(r, c, clip);
            return;
        }
        let rad = radius.min(r.2 / 2).min(r.3 / 2);
        for yy in r.1..r.1 + r.3 {
            for xx in r.0..r.0 + r.2 {
                // distance au coin le plus proche
                let mut ok = true;
                let corners = [
                    (r.0 + rad, r.1 + rad),
                    (r.0 + r.2 - 1 - rad, r.1 + rad),
                    (r.0 + rad, r.1 + r.3 - 1 - rad),
                    (r.0 + r.2 - 1 - rad, r.1 + r.3 - 1 - rad),
                ];
                let in_x = xx < r.0 + rad || xx > r.0 + r.2 - 1 - rad;
                let in_y = yy < r.1 + rad || yy > r.1 + r.3 - 1 - rad;
                if in_x && in_y {
                    let cx = if xx < r.0 + rad { corners[0].0 } else { corners[1].0 };
                    let cy = if yy < r.1 + rad { corners[0].1 } else { corners[2].1 };
                    let dx = xx - cx;
                    let dy = yy - cy;
                    ok = dx * dx + dy * dy <= rad * rad;
                }
                if ok {
                    self.set(xx, yy, c, clip);
                }
            }
        }
    }
    fn border_rect(&mut self, r: Clip, radius: i32, c: Color, clip: Clip) {
        // Bordure 1px : perimetre du rect (coins arrondis approximatifs si radius>0).
        for xx in r.0..r.0 + r.2 {
            self.set(xx, r.1, c, clip);
            self.set(xx, r.1 + r.3 - 1, c, clip);
        }
        for yy in r.1..r.1 + r.3 {
            self.set(r.0, yy, c, clip);
            self.set(r.0 + r.2 - 1, yy, c, clip);
        }
        let _ = radius;
    }
    fn fill_circle(&mut self, cx: i32, cy: i32, rad: i32, c: Color, clip: Clip) {
        for yy in cy - rad..=cy + rad {
            for xx in cx - rad..=cx + rad {
                if (xx - cx) * (xx - cx) + (yy - cy) * (yy - cy) <= rad * rad {
                    self.set(xx, yy, c, clip);
                }
            }
        }
    }
    fn draw_text(
        &mut self,
        x: i32,
        y: i32,
        text: &str,
        size: i32,
        color: Color,
        bold: bool,
        clip: Clip,
    ) {
        let scale = text_scale(size);
        let mut cx = x;
        let mut cy = y;
        for ch in text.chars() {
            if ch == '\n' {
                cx = x;
                cy += 8 * scale;
                continue;
            }
            let g = font::glyph(ch);
            for row in 0..7i32 {
                for col in 0..5i32 {
                    if (g[row as usize] >> (4 - col)) & 1 == 1 {
                        for dy in 0..scale {
                            for dx in 0..scale {
                                self.set(cx + col * scale + dx, cy + row * scale + dy, color, clip);
                                if bold {
                                    self.set(
                                        cx + col * scale + dx + 1,
                                        cy + row * scale + dy,
                                        color,
                                        clip,
                                    );
                                }
                            }
                        }
                    }
                }
            }
            cx += 6 * scale;
        }
    }
    pub fn to_ppm(&self) -> Vec<u8> {
        let mut out = format!("P6\n{} {}\n255\n", self.w, self.h).into_bytes();
        for i in (0..self.data.len()).step_by(4) {
            out.push(self.data[i]);
            out.push(self.data[i + 1]);
            out.push(self.data[i + 2]);
        }
        out
    }
    pub fn write_ppm(&self, path: &str) -> std::io::Result<()> {
        std::fs::write(path, self.to_ppm())
    }
}

/// Charge une image PPM (P6) ou PGM (P5) binaire simple. None si illisible.
fn load_ppm(path: &str) -> Option<(i32, i32, Vec<u8>)> {
    let bytes = std::fs::read(path).ok()?;
    // En-tete : magic, largeur, hauteur, maxval, separes par blancs/commentaires.
    let mut idx = 0usize;
    let mut tokens: Vec<String> = Vec::new();
    let magic = {
        if bytes.len() < 2 {
            return None;
        }
        let m = String::from_utf8_lossy(&bytes[0..2]).to_string();
        idx = 2;
        m
    };
    if magic != "P6" && magic != "P5" {
        return None;
    }
    while tokens.len() < 3 && idx < bytes.len() {
        let b = bytes[idx];
        if b == b'#' {
            while idx < bytes.len() && bytes[idx] != b'\n' {
                idx += 1;
            }
        } else if (b as char).is_whitespace() {
            idx += 1;
        } else {
            let start = idx;
            while idx < bytes.len() && !(bytes[idx] as char).is_whitespace() {
                idx += 1;
            }
            tokens.push(String::from_utf8_lossy(&bytes[start..idx]).to_string());
        }
    }
    if tokens.len() < 3 {
        return None;
    }
    let w: i32 = tokens[0].parse().ok()?;
    let h: i32 = tokens[1].parse().ok()?;
    let maxv: i32 = tokens[2].parse().ok()?;
    if w <= 0 || h <= 0 || maxv <= 0 || maxv > 255 {
        return None;
    }
    idx += 1; // un seul blanc apres maxval
    let channels = if magic == "P6" { 3 } else { 1 };
    let need = (w * h * channels) as usize;
    if bytes.len() < idx + need {
        return None;
    }
    let mut rgb = vec![0u8; (w * h * 3) as usize];
    for px in 0..(w * h) as usize {
        if channels == 3 {
            rgb[px * 3] = bytes[idx + px * 3];
            rgb[px * 3 + 1] = bytes[idx + px * 3 + 1];
            rgb[px * 3 + 2] = bytes[idx + px * 3 + 2];
        } else {
            let v = bytes[idx + px];
            rgb[px * 3] = v;
            rgb[px * 3 + 1] = v;
            rgb[px * 3 + 2] = v;
        }
    }
    Some((w, h, rgb))
}

pub fn render(root: &Node) -> Buffer {
    let mut buf = Buffer::new(root.rect.2, root.rect.3);
    let clip = (0, 0, buf.w, buf.h);
    render_node(root, &mut buf, clip);
    buf
}

fn render_children(n: &Node, buf: &mut Buffer, clip: Clip) {
    for c in &n.children {
        render_node(c, buf, clip);
    }
}

fn centered_text_y(rect_h: i32, size: i32) -> i32 {
    ((rect_h - text_height(size)) / 2).max(0)
}

fn render_node(n: &Node, buf: &mut Buffer, clip: Clip) {
    let (x, y, w, h) = n.rect;
    if w <= 0 || h <= 0 {
        return;
    }
    match n.kind.as_str() {
        "window" => {
            let bg = parse_color(n.s_or("bg", "white"));
            buf.fill_rect((x, y, w, h), bg, clip);
            render_children(n, buf, clip);
        }
        "container" | "card" | "dialog" => {
            let radius = n.i("radius", if n.kind == "container" { 0 } else { 8 });
            let shadow = n.i("shadow", 0);
            if shadow > 0 {
                buf.fill_rounded(
                    (x + shadow, y + shadow, w, h),
                    radius,
                    [60, 60, 60, 90],
                    clip,
                );
            }
            if n.attrs.contains_key("bg") || n.kind != "container" {
                let bg = parse_color(n.s_or("bg", "white"));
                buf.fill_rounded((x, y, w, h), radius, bg, clip);
            }
            if n.attrs.contains_key("border") {
                let bc = parse_color(n.s("border"));
                buf.border_rect((x, y, w, h), radius, bc, clip);
            }
            render_children(n, buf, clip);
        }
        "scroll" => {
            if n.attrs.contains_key("bg") {
                buf.fill_rect((x, y, w, h), parse_color(n.s("bg")), clip);
            }
            let inner_clip = clip_intersect(clip, (x, y, w, h));
            render_children(n, buf, inner_clip);
        }
        "column" | "row" | "list" | "grid" | "stack" | "center" | "padding" | "flex" => {
            if n.attrs.contains_key("bg") {
                buf.fill_rect((x, y, w, h), parse_color(n.s("bg")), clip);
            }
            render_children(n, buf, clip);
        }
        "text" => {
            let size = n.i("size", 14);
            let color = parse_color(n.s_or("color", "black"));
            buf.draw_text(x, y, n.s("value"), size, color, n.i("bold", 0) == 1, clip);
        }
        "button" => {
            let bg = parse_color(n.s_or("bg", "blue"));
            buf.fill_rounded((x, y, w, h), 6, bg, clip);
            let label = n.s("label");
            let tw = text_width(label, 14);
            let color = parse_color(n.s_or("color", "white"));
            buf.draw_text(
                x + (w - tw) / 2,
                y + centered_text_y(h, 14),
                label,
                14,
                color,
                false,
                clip,
            );
        }
        "textfield" | "textarea" => {
            buf.fill_rounded((x, y, w, h), 4, [255, 255, 255, 255], clip);
            buf.border_rect((x, y, w, h), 4, parse_color("gray"), clip);
            let value = n.s("value");
            if !value.is_empty() {
                let ty = if n.kind == "textarea" {
                    y + 6
                } else {
                    y + centered_text_y(h, 14)
                };
                buf.draw_text(x + 8, ty, value, 14, parse_color("black"), false, clip);
                if n.kind == "textfield" {
                    // Curseur apres le texte.
                    let cx = x + 8 + text_width(value, 14) + 1;
                    buf.fill_rect(
                        (cx, y + 6, 1, h - 12),
                        parse_color("black"),
                        clip,
                    );
                }
            } else {
                let ph = n.s("placeholder");
                if !ph.is_empty() {
                    let ty = if n.kind == "textarea" {
                        y + 6
                    } else {
                        y + centered_text_y(h, 14)
                    };
                    buf.draw_text(x + 8, ty, ph, 14, parse_color("gray"), false, clip);
                }
            }
        }
        "checkbox" => {
            let box_y = y + (h - 16) / 2;
            buf.fill_rect((x, box_y, 16, 16), [255, 255, 255, 255], clip);
            buf.border_rect((x, box_y, 16, 16), 0, parse_color("darkgray"), clip);
            if n.i("checked", 0) == 1 {
                let c = parse_color("blue");
                // Coche : deux traits.
                for t in 0..6 {
                    buf.set(x + 3 + t, box_y + 8 + t / 2, c, clip);
                    buf.set(x + 3 + t, box_y + 9 + t / 2, c, clip);
                }
                for t in 0..7 {
                    buf.set(x + 8 + t, box_y + 11 - t, c, clip);
                    buf.set(x + 8 + t, box_y + 12 - t, c, clip);
                }
            }
            if !n.s("label").is_empty() {
                buf.draw_text(
                    x + 24,
                    y + centered_text_y(h, 14),
                    n.s("label"),
                    14,
                    parse_color("black"),
                    false,
                    clip,
                );
            }
        }
        "switch" => {
            let checked = n.i("checked", 0) == 1;
            let track_y = y + (h - 18) / 2;
            let track_c = if checked {
                parse_color("green")
            } else {
                parse_color("gray")
            };
            buf.fill_rounded((x, track_y, 36, 18), 9, track_c, clip);
            let knob_x = if checked { x + 26 } else { x + 10 };
            buf.fill_circle(knob_x, track_y + 9, 7, [255, 255, 255, 255], clip);
            if !n.s("label").is_empty() {
                buf.draw_text(
                    x + 44,
                    y + centered_text_y(h, 14),
                    n.s("label"),
                    14,
                    parse_color("black"),
                    false,
                    clip,
                );
            }
        }
        "slider" => {
            let min = n.i("min", 0);
            let max = n.i("max", 100);
            let val = n.i("value", min).clamp(min, max.max(min + 1));
            let span = (max - min).max(1) as f32;
            let frac = (val - min) as f32 / span;
            let rail_y = y + h / 2 - 2;
            buf.fill_rect((x, rail_y, w, 4), parse_color("lightgray"), clip);
            let filled = (frac * w as f32) as i32;
            buf.fill_rect((x, rail_y, filled, 4), parse_color("blue"), clip);
            buf.fill_circle(x + filled, y + h / 2, 7, parse_color("blue"), clip);
            buf.fill_circle(x + filled, y + h / 2, 4, [255, 255, 255, 255], clip);
        }
        "dropdown" => {
            buf.fill_rounded((x, y, w, h), 4, [255, 255, 255, 255], clip);
            buf.border_rect((x, y, w, h), 4, parse_color("gray"), clip);
            buf.draw_text(
                x + 8,
                y + centered_text_y(h, 14),
                n.s("value"),
                14,
                parse_color("black"),
                false,
                clip,
            );
            // Chevron "v" a droite.
            let cx = x + w - 16;
            let cy = y + h / 2 - 3;
            let c = parse_color("darkgray");
            for t in 0..5 {
                buf.set(cx + t, cy + t, c, clip);
                buf.set(cx + 9 - t, cy + t, c, clip);
            }
        }
        "image" => {
            let path = n.s("path");
            let mut drawn = false;
            if !path.is_empty() {
                if let Some((iw, ih, rgb)) = load_ppm(path) {
                    for yy in 0..h {
                        for xx in 0..w {
                            let sx = (xx as i64 * iw as i64 / w.max(1) as i64) as usize;
                            let sy = (yy as i64 * ih as i64 / h.max(1) as i64) as usize;
                            let i = ((sy.min(ih as usize - 1)) * iw as usize
                                + sx.min(iw as usize - 1))
                                * 3;
                            buf.set(x + xx, y + yy, [rgb[i], rgb[i + 1], rgb[i + 2], 255], clip);
                        }
                    }
                    drawn = true;
                }
            }
            if !drawn {
                let bg = parse_color(n.s_or("bg", "lightgray"));
                buf.fill_rect((x, y, w, h), bg, clip);
            }
        }
        "tabbar" => {
            buf.fill_rect((x, y, w, h), parse_color("lightgray"), clip);
            let tabs: Vec<&str> = n.s("tabs").split('|').collect();
            let active = n.i("active", 0);
            if !tabs.is_empty() && tabs[0] != "" {
                let tw = w / tabs.len() as i32;
                for (idx, t) in tabs.iter().enumerate() {
                    let tx = x + idx as i32 * tw;
                    if idx as i32 == active {
                        buf.fill_rect((tx, y, tw, h), [255, 255, 255, 255], clip);
                    }
                    let label_w = text_width(t, 14);
                    buf.draw_text(
                        tx + (tw - label_w) / 2,
                        y + centered_text_y(h, 14),
                        t,
                        14,
                        parse_color("black"),
                        idx as i32 == active,
                        clip,
                    );
                }
            }
            buf.fill_rect((x, y + h - 1, w, 1), parse_color("gray"), clip);
        }
        "navbar" => {
            let bg = parse_color(n.s_or("bg", "#1F3A5F"));
            buf.fill_rect((x, y, w, h), bg, clip);
            buf.draw_text(
                x + 12,
                y + centered_text_y(h, 16),
                n.s("title"),
                16,
                [255, 255, 255, 255],
                true,
                clip,
            );
        }
        "divider" => {
            buf.fill_rect(
                (x, y + h / 2, w, 1),
                parse_color(n.s_or("color", "gray")),
                clip,
            );
        }
        "spacer" => {}
        "graph" => {
            if n.attrs.contains_key("bg") {
                buf.fill_rect((x, y, w, h), parse_color(n.s("bg")), clip);
            }
            let values: Vec<i32> = n
                .s("values")
                .split(',')
                .filter_map(|v| v.trim().parse::<i32>().ok())
                .collect();
            if !values.is_empty() {
                let maxv = n
                    .i("max", 0)
                    .max(*values.iter().max().unwrap_or(&0))
                    .max(1);
                let color = parse_color(n.s_or("color", "blue"));
                let bw = (w / values.len() as i32).max(1);
                for (idx, v) in values.iter().enumerate() {
                    let bh = (*v as f32 / maxv as f32 * h as f32) as i32;
                    let bx = x + idx as i32 * bw;
                    buf.fill_rect(
                        (bx + 1, y + h - bh, (bw - 2).max(1), bh),
                        color,
                        clip,
                    );
                }
            }
        }
        _ => {
            render_children(n, buf, clip);
        }
    }
}

// ---------------------------------------------------------------- snapshot

pub fn snapshot_text(root: &Node) -> String {
    let mut out = String::new();
    snapshot_rec(root, &mut out);
    out
}

fn snapshot_rec(n: &Node, out: &mut String) {
    let id = if n.id().is_empty() { "-" } else { n.id() };
    let text = n.display_text().replace('"', "'");
    out.push_str(&format!(
        "{} id={} rect={},{},{},{} text=\"{}\"\n",
        n.kind, id, n.rect.0, n.rect.1, n.rect.2, n.rect.3, text
    ));
    for c in &n.children {
        snapshot_rec(c, out);
    }
}

// ---------------------------------------------------------------- state / events

pub struct Engine {
    pub root: Option<Node>,
    pub buffer: Option<Buffer>,
    script: Vec<String>,
    script_pos: usize,
    script_loaded: bool,
}

impl Engine {
    fn new() -> Self {
        Engine {
            root: None,
            buffer: None,
            script: Vec::new(),
            script_pos: 0,
            script_loaded: false,
        }
    }
    fn load_script(&mut self) {
        if self.script_loaded {
            return;
        }
        self.script_loaded = true;
        if let Ok(path) = std::env::var("TOMUI_SCRIPT") {
            if let Ok(content) = std::fs::read_to_string(&path) {
                self.script = content
                    .lines()
                    .map(|l| l.trim().to_string())
                    .filter(|l| !l.is_empty())
                    .collect();
            }
        }
    }
    /// Consomme au plus un evenement du script headless.
    /// `shot <fichier>` ecrit le PPM du frame courant puis passe a la
    /// commande suivante (choix documente dans ENGINE_NOTES.md).
    fn next_script_event(&mut self) -> String {
        self.load_script();
        while self.script_pos < self.script.len() {
            let line = self.script[self.script_pos].clone();
            self.script_pos += 1;
            let mut parts = line.splitn(3, ' ');
            let cmd = parts.next().unwrap_or("");
            match cmd {
                "shot" => {
                    let path = parts.next().unwrap_or("");
                    if let (Some(buf), false) = (&self.buffer, path.is_empty()) {
                        let _ = buf.write_ppm(path);
                    }
                    continue; // ne consomme pas le tour
                }
                "click" => {
                    return format!("click:{}", parts.next().unwrap_or(""));
                }
                "toggle" => {
                    return format!("toggle:{}", parts.next().unwrap_or(""));
                }
                "nav" => {
                    return format!("nav:{}", parts.next().unwrap_or(""));
                }
                "input" => {
                    let id = parts.next().unwrap_or("");
                    let val = parts.next().unwrap_or("");
                    return format!("input:{}:{}", id, val);
                }
                "select" => {
                    let id = parts.next().unwrap_or("");
                    let val = parts.next().unwrap_or("");
                    return format!("select:{}:{}", id, val);
                }
                "slide" => {
                    let id = parts.next().unwrap_or("");
                    let val = parts.next().unwrap_or("");
                    return format!("slide:{}:{}", id, val);
                }
                "tab" => {
                    let id = parts.next().unwrap_or("");
                    let val = parts.next().unwrap_or("");
                    return format!("tab:{}:{}", id, val);
                }
                "quit" => return "quit".to_string(),
                _ => continue, // commande inconnue : ignoree
            }
        }
        "quit".to_string()
    }
}

pub static ENGINE: Mutex<Option<Engine>> = Mutex::new(None);

fn with_engine<R>(f: impl FnOnce(&mut Engine) -> R) -> R {
    let mut guard = ENGINE.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() {
        *guard = Some(Engine::new());
    }
    f(guard.as_mut().unwrap())
}

fn headless() -> bool {
    std::env::var("TOMUI_HEADLESS").map(|v| v == "1").unwrap_or(false)
        || std::env::var("TOMUI_SCRIPT").is_ok()
}

/// Rend la spec, ecrit le snapshot si demande, consomme un evenement.
/// Retourne la chaine evenement au format du contrat §1.
pub fn frame(spec: &str) -> String {
    let mut root = parse_spec(spec);
    let root_w = root.i("w", 800);
    layout(&mut root, 0, 0, root_w);
    let buf = render(&root);
    if let Ok(path) = std::env::var("TOMUI_SNAPSHOT") {
        if !path.is_empty() {
            let _ = std::fs::write(&path, snapshot_text(&root));
        }
    }
    let event = with_engine(|e| {
        e.root = Some(root);
        e.buffer = Some(buf);
        if headless() {
            e.next_script_event()
        } else {
            #[cfg(feature = "window")]
            {
                let ev = window::pump(e);
                ev
            }
            #[cfg(not(feature = "window"))]
            {
                "quit".to_string()
            }
        }
    });
    event
}

/// Hit-test : noeud interactif le plus profond contenant (px, py).
pub fn hit_test(n: &Node, px: i32, py: i32) -> Option<&Node> {
    let (x, y, w, h) = n.rect;
    if px < x || py < y || px >= x + w || py >= y + h {
        return None;
    }
    for c in n.children.iter().rev() {
        if let Some(found) = hit_test(c, px, py) {
            return Some(found);
        }
    }
    const INTERACTIVE: &[&str] = &[
        "button", "checkbox", "switch", "slider", "dropdown", "tabbar", "navbar",
        "textfield", "textarea",
    ];
    if INTERACTIVE.contains(&n.kind.as_str()) && !n.id().is_empty() {
        Some(n)
    } else {
        None
    }
}

// ---------------------------------------------------------------- ABI C
//
// Signature C : const char* tomui_frame(const char* spec);
// TOM 1.6.0 : `extern def tomui_frame(spec: CString) -> CString`
// (String en retour extern est interdit : TOM-TYPE-023, test K140).
// Duree de vie du retour : STATIQUE / PERSISTANTE. Le pointeur retourne
// designe un tampon global du moteur (protege par Mutex), recopie a
// chaque appel et valide jusqu'a l'appel suivant. Conformement a
// FFI-E-18, TOM considere un CString rendu par un extern comme emprunte
// et ne le libere JAMAIS : le moteur garde donc la propriete du tampon.
// L'appelant TOM convertit immediatement par cstr_to_string (copie).
// tomui_free_string reste exporte pour d'autres consommateurs C, mais
// le chemin TOM ne l'appelle pas, et il est sans effet dans tous les
// cas : le moteur reste proprietaire de toutes les chaines qu'il
// produit (voir son implementation).

static EVENT_BUFFER: Mutex<Option<CString>> = Mutex::new(None);

#[no_mangle]
pub extern "C" fn tomui_frame(spec: *const c_char) -> *const c_char {
    let result = std::panic::catch_unwind(|| {
        if spec.is_null() {
            return String::new();
        }
        let s = unsafe { CStr::from_ptr(spec) }.to_string_lossy().into_owned();
        frame(&s)
    });
    let ev = result.unwrap_or_else(|_| "quit".to_string());
    let cstr = CString::new(ev).unwrap_or_else(|_| CString::new("quit").unwrap());
    let mut guard = EVENT_BUFFER.lock().unwrap_or_else(|e| e.into_inner());
    *guard = Some(cstr);
    guard.as_ref().unwrap().as_ptr()
}

#[no_mangle]
pub extern "C" fn tomui_free_string(p: *mut c_char) {
    // Sans effet, volontairement : le seul producteur de chaines du
    // moteur est tomui_frame, dont le tampon statique appartient au
    // moteur et ne doit jamais etre libere par l'appelant (FFI-E-18).
    // Liberer un pointeur etranger via CString::from_raw serait un UB ;
    // un no-op est le seul comportement sur pour tout pointeur recu.
    let _ = p;
}

// ---------------------------------------------------------------- tests

#[cfg(test)]
mod tests {
    use super::*;

    const SPEC: &str = "window w=200 h=120 title=\"T\" bg=white\n  column gap=4 padding=8\n    text value=\"Hi\" size=14\n    row gap=4\n      button id=b1 label=\"OK\"\n      button id=b2 label=\"Annuler\"\n";

    #[test]
    fn parse_basic() {
        let root = parse_spec(SPEC);
        assert_eq!(root.kind, "window");
        assert_eq!(root.i("w", 0), 200);
        assert_eq!(root.children.len(), 1);
        let col = &root.children[0];
        assert_eq!(col.kind, "column");
        assert_eq!(col.children.len(), 2);
        assert_eq!(col.children[1].children[1].id(), "b2");
    }

    #[test]
    fn parse_escapes_and_unknown() {
        let root = parse_spec(
            "window w=100 h=50\n  text value=\"a\\\"b\\\\c\\nd\" size=7\n  boguskind x=1\n  text value=\"ok\"\n",
        );
        assert_eq!(root.children.len(), 2);
        assert_eq!(root.children[0].s("value"), "a\"b\\c\nd");
    }

    #[test]
    fn parse_malformed_never_panics() {
        for s in ["", "\n\n", "window", "  text", "window w=\n text value=\"unterminated", "row\n        text value=\"deep\""] {
            let _ = parse_spec(s);
        }
    }

    #[test]
    fn huge_window_is_capped() {
        // Fiche C2 : window w=50000 h=50000 — aucune panique, aucun
        // abort, frame produite aux dimensions plafonnees.
        let mut root = parse_spec("window w=50000 h=50000\n  text value=\"x\"");
        layout(&mut root, 0, 0, 800);
        assert!(root.rect.2 >= 1 && root.rect.2 <= 8192, "w={}", root.rect.2);
        assert!(root.rect.3 >= 1 && root.rect.3 <= 8192, "h={}", root.rect.3);
        assert!((root.rect.2 as i64) * (root.rect.3 as i64) <= 67_000_000);
        let buf = render(&root);
        assert_eq!((buf.w, buf.h), (root.rect.2, root.rect.3));
        // Buffer direct aux memes dimensions absurdes : plafonne aussi.
        let b2 = Buffer::new(50000, 50000);
        assert!((b2.w as i64) * (b2.h as i64) <= 67_000_000);
    }

    #[test]
    fn deep_nesting_never_crashes() {
        // Fiche C3 : chaine de 2 000 niveaux, puis 100 000 lignes tres
        // indentees — les lignes au-dela de 256 niveaux sont ignorees,
        // aucune panique.
        let mut s = String::from("window w=100 h=100\n");
        for i in 1..=2_000usize {
            s.push_str(&"  ".repeat(i));
            s.push_str("column\n");
        }
        for _ in 0..100_000 {
            s.push_str(&" ".repeat(600));
            s.push_str("column\n");
        }
        let root = parse_spec(&s);
        assert_eq!(root.kind, "window");
    }

    #[test]
    fn layout_exact_positions() {
        let mut root = parse_spec(SPEC);
        layout(&mut root, 0, 0, 200);
        // window 200x120 ; column padding 8 -> enfants a x=8, largeur 184
        let col = &root.children[0];
        assert_eq!(col.rect, (0, 0, 200, 8 + 14 + 4 + 36 + 8));
        let text = &col.children[0];
        assert_eq!(text.rect, (8, 8, 184, 14));
        let row = &col.children[1];
        assert_eq!(row.rect, (8, 26, 184, 36));
        // button OK : largeur texte 2*12+24=48 ; Annuler : 7*12+24=108 ; gap 4
        assert_eq!(row.children[0].rect, (8, 26, 48, 36));
        assert_eq!(row.children[1].rect, (60, 26, 108, 36));
    }

    #[test]
    fn layout_flex_row() {
        let mut root = parse_spec(
            "window w=300 h=100\n  row gap=0 padding=0\n    button id=a label=\"A\"\n    flex grow=1\n      text value=\"X\" size=14\n    button id=b label=\"B\"\n",
        );
        layout(&mut root, 0, 0, 300);
        let row = &root.children[0];
        // boutons : 1*12+24 = 36 chacun ; flex prend 300-72=228
        assert_eq!(row.children[0].rect.2, 36);
        assert_eq!(row.children[1].rect, (36, 0, 228, 14));
        assert_eq!(row.children[2].rect.0, 264);
    }

    #[test]
    fn render_pixels() {
        let mut root = parse_spec(
            "window w=120 h=140 bg=red\n  column padding=10 gap=6\n    text value=\"ABC\" size=14 color=black\n    graph id=g values=\"1,3,2\" max=3 color=blue\n",
        );
        layout(&mut root, 0, 0, 120);
        let buf = render(&root);
        // Fond rouge dans le coin.
        assert_eq!(buf.pixel(0, 0), [220, 40, 40, 255]);
        // Le texte a dessine des pixels noirs dans sa zone (10..~46, 10..24).
        let mut black = 0;
        for yy in 10..24 {
            for xx in 10..50 {
                if buf.pixel(xx, yy) == [0, 0, 0, 255] {
                    black += 1;
                }
            }
        }
        assert!(black > 20, "texte non vide attendu, noir={}", black);
        // Graph : barre du milieu (valeur 3 = max) monte jusqu'en haut de
        // la zone du graph. Zone graph : y = 10+14+6 = 30, h=120 -> bas 150
        // clippe a 140. La barre centrale (x ~ 50) doit etre bleue pres du haut.
        assert_eq!(buf.pixel(50, 35), [50, 100, 210, 255]);
    }

    #[test]
    fn snapshot_format() {
        let mut root = parse_spec(SPEC);
        layout(&mut root, 0, 0, 200);
        let snap = snapshot_text(&root);
        assert!(snap.contains("window id=- rect=0,0,200,120"));
        assert!(snap.contains("button id=b1 rect=8,26,48,36 text=\"OK\""));
    }

    #[test]
    fn ppm_export() {
        let buf = Buffer::new(4, 3);
        let ppm = buf.to_ppm();
        assert!(ppm.starts_with(b"P6\n4 3\n255\n"));
        assert_eq!(ppm.len(), "P6\n4 3\n255\n".len() + 4 * 3 * 3);
    }

    #[test]
    fn colors() {
        assert_eq!(parse_color("#FF8000"), [255, 128, 0, 255]);
        assert_eq!(parse_color("lightgray"), [211, 211, 211, 255]);
        assert_eq!(parse_color("transparent")[3], 0);
    }
}
