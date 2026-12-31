//! Pictures inside the text itself, as `data:` addresses. Others stay empty:
//! nothing is loaded here.
use alloc::{collections::BTreeSet, string::String, vec::Vec};
use libwebview::{js::data_content, WebView};

/// Turns the content of a PNG, JPEG or similar file into its pixels (ARGB) and
/// size. It is only called for at most this many pixels.
pub type Decoder = fn(content: &[u8], most: usize) -> Option<(Vec<u32>, u32, u32)>;

/// All pictures of one page together. libwebview keeps more, so none is lost.
const MOST_PIXELS: usize = 32 << 20;

/// Decode the pictures of a page that was just loaded.
pub fn show(view: &mut WebView, decode: Decoder) {
    let mut left = MOST_PIXELS;
    let mut layout = false;
    for address in addresses(view) {
        let Some((pixels, width, height)) = data_content(&address).and_then(|content| decode(&content, left)) else { continue };
        left = left.saturating_sub(pixels.len());
        layout |= view.add_image_and_get_layout_effect(&address, pixels, width, height);
    }
    if layout {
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
