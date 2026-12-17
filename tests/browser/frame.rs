//! Static frame replay with the same libfont and layout engine used by Surf.
//! The parent runs each document in a fresh process with a timeout.
extern crate libfont;
use std::io::{self, Write};
use std::time::Instant;

fn main() -> io::Result<()> {
    let args: Vec<_> = std::env::args().collect();
    let html = std::fs::read_to_string(&args[1])?;
    let width: u32 = args[2].parse().unwrap();
    let height: u32 = args[3].parse().unwrap();
    let mut view = libwebview::WebView::new_headless(width, height);

    let start = Instant::now();
    view.set_html_dom_only(&html);
    let parse = start.elapsed().as_micros();
    view.relayout();
    let total = start.elapsed().as_micros();
    let [style, layout, paint] = view.full_render_us();
    assert!(
        view.viewport_has_pixels(0),
        "initial viewport tiles incomplete"
    );
    let dom = view.dom().unwrap();
    let mut out = io::BufWriter::new(io::stdout().lock());
    writeln!(
        out,
        "frame {} {} {parse} {style} {layout} {paint} {total}",
        dom.nodes.len(),
        view.total_height()
    )?;
    for n in 0..dom.nodes.len() {
        let Some(id) = dom
            .attr(n, "id")
            .filter(|id| !id.is_empty() && id.len() <= 256)
        else {
            continue;
        };
        let Some((x, y, w, h)) = view.node_bounds(n) else {
            continue;
        };
        write!(out, "box {x} {y} {w} {h} ")?;
        // Hex keeps line breaks and spaces in IDs unambiguous in the local pipe.
        for byte in id.bytes() {
            write!(out, "{byte:02x}")?;
        }
        writeln!(out)?;
    }
    let mut pixels = vec![0; width as usize * height as usize];
    view.snapshot_viewport_pixels(&mut pixels, width as usize, height as usize, 0);
    let bgra: Vec<u8> = pixels.into_iter().flat_map(u32::to_le_bytes).collect();
    std::fs::write(&args[4], bgra)
}
