//! Pictures inside the text itself, as `data:` addresses. Others stay empty:
//! nothing is loaded here.
use alloc::{collections::BTreeSet, string::String, vec::Vec};
use libwebview::{js::data_content, WebView};

/// Reads PNG, JPEG and similar files.
#[derive(Clone, Copy)]
pub struct Decoder {
    /// Width and height, from the start of the file alone.
    pub size: fn(content: &[u8]) -> Option<(u32, u32)>,
    /// All pixels (ARGB). Only called if that many are still allowed.
    pub pixels: fn(content: &[u8]) -> Option<Vec<u32>>,
}

/// All pictures of one page together. libwebview keeps more, so none is lost.
const MOST_PIXELS: usize = 32 << 20;

/// Decode the pictures of a page that was just loaded.
pub fn show(view: &mut WebView, decode: Decoder) {
    let mut left = MOST_PIXELS;
    let mut shown = false;
    for address in addresses(view) {
        let Some(content) = data_content(&address) else { continue };
        let Some((width, height)) = (decode.size)(&content) else { continue };
        let Some(count) = (width as usize).checked_mul(height as usize).filter(|count| (1..=left).contains(count)) else { continue };
        // A broken picture costs as much time and memory.
        left -= count;
        let Some(pixels) = (decode.pixels)(&content).filter(|pixels| pixels.len() == count) else { continue };
        view.add_image_and_get_layout_effect(&address, pixels, width, height);
        shown = true;
    }
    // The page is drawn already, and backgrounds do not ask for it again.
    if shown {
        view.relayout();
    }
}

fn addresses(view: &WebView) -> BTreeSet<String> {
    let Some(dom) = view.dom() else { return BTreeSet::new() };
    let elements = (0..dom.nodes.len()).filter_map(|id| dom.image_url(id));
    let styles = view.style_image_urls().map(|(_, address, _)| address.into());
    let generated = view.generated_image_urls().map(|(_, address)| address.into());
    elements
        .chain(styles)
        .chain(generated)
        .filter(|address: &String| address.get(..5).is_some_and(|scheme| scheme.eq_ignore_ascii_case("data:")))
        .collect()
}
