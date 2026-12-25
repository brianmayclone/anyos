//! Fonts of the platform are the same for all pages of a program. Child
//! frames are made away from their page and take them from here.
use crate::WebFonts;
use alloc::sync::Arc;
#[cfg(not(feature = "host"))]
use libstd::sync::Mutex;
#[cfg(feature = "host")]
use std::sync::Mutex;

static KNOWN: Mutex<Option<Arc<WebFonts>>> = Mutex::new(None);

/// `family` is in lower case.
pub(crate) fn remember(family: &str, weight: u32, italic: bool, id: u32) {
    let Ok(mut known) = KNOWN.lock() else { return };
    let fonts = known.get_or_insert_with(Default::default);
    match fonts.iter().position(|font| font.0 == family && font.1 == weight && font.2 == italic) {
        Some(at) if fonts[at].3 == id => {}
        Some(at) => Arc::make_mut(fonts)[at].3 = id,
        None => Arc::make_mut(fonts).push((family.into(), weight, italic, id)),
    }
}

pub(crate) fn all() -> Arc<WebFonts> {
    KNOWN.lock().ok().and_then(|known| known.clone()).unwrap_or_default()
}
