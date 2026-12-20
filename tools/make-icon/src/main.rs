//! Usage: make-icon <icon.svg> <out.iconset | out.png>. Renders the macOS icon sizes (16 to 512, 1x and 2x), or one 512 px PNG.
//!
//! The source squircle fills 92% of the canvas. Apple's grid wants about 80% (824 of 1024) and a
//! soft drop shadow, so the art is wrapped in a scaled group with a shadow filter. Nothing else changes.

use std::{fs, path::Path};

use resvg::{tiny_skia, usvg};

const SCALE: f32 = 0.875;

fn wrap_for_macos(svg: &str) -> String {
    let open_end = svg.find('>').expect("svg tag") + 1;
    let close = svg.rfind("</svg>").expect("svg end");
    let filter = r##"<defs><filter id="shadow" x="-20%" y="-20%" width="140%" height="150%"><feDropShadow dx="0" dy="1.6" stdDeviation="1.8" flood-color="#000" flood-opacity=".28"/></filter></defs>"##;
    format!(
        "{}{}<g filter=\"url(#shadow)\"><g transform=\"translate(50 50) scale({SCALE}) translate(-50 -50)\">{}</g></g>{}",
        &svg[..open_end],
        filter,
        &svg[open_end..close],
        &svg[close..]
    )
}

fn render(tree: &usvg::Tree, px: u32) -> Vec<u8> {
    let mut pixmap = tiny_skia::Pixmap::new(px, px).expect("pixmap");
    let scale = px as f32 / tree.size().width();
    resvg::render(
        tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    pixmap.encode_png().expect("png")
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let [_, svg_path, out] = args.as_slice() else {
        panic!("usage: make-icon <icon.svg> <out>")
    };
    let svg = wrap_for_macos(&fs::read_to_string(svg_path).expect("read svg"));
    let tree = usvg::Tree::from_str(&svg, &usvg::Options::default()).expect("parse svg");
    // An `.png` output is one 512 px render (the Linux icon).
    if out.ends_with(".png") {
        fs::write(out, render(&tree, 512)).expect("write");
        return;
    }
    fs::create_dir_all(out).expect("mkdir");
    for size in [16u32, 32, 128, 256, 512] {
        for (suffix, px) in [("", size), ("@2x", size * 2)] {
            let name = format!("icon_{size}x{size}{suffix}.png");
            fs::write(Path::new(out).join(name), render(&tree, px)).expect("write");
        }
    }
}
