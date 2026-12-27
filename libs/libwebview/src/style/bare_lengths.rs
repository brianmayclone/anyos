//! Numbers where a property wants a length, https://www.w3.org/TR/css-values-4/#lengths
//! Only zero needs no unit. A declaration without one does not count, except
//! on pages in quirks mode (https://quirks.spec.whatwg.org/#the-unitless-length-quirk).

use crate::css::{CssValue, Property};

thread_slot!(static QUIRKS: bool);

pub(super) fn set_quirks(quirks: bool) {
    QUIRKS.replace(Some(quirks));
}

pub(super) fn is_ignored(property: &Property, value: &CssValue) -> bool {
    if !matches!(value, CssValue::Number(number) if *number != 0) {
        return false;
    }
    use Property::*;
    match property {
        FontSize | Width | Height | InlineSize | BlockSize | MinWidth | MaxWidth | MinHeight | MaxHeight | Top | Right
        | Bottom | Left | MarginTop | MarginRight | MarginBottom | MarginLeft | PaddingTop | PaddingRight | PaddingBottom
        | PaddingLeft | TextIndent | LetterSpacing | WordSpacing | BorderTopWidth | BorderRightWidth | BorderBottomWidth
        | BorderLeftWidth => QUIRKS.with_borrow(|quirks| !quirks.unwrap_or(false)),
        FlexBasis | RowGap | ColumnGap | OutlineWidth | OutlineOffset | BorderTopLeftRadius | BorderTopRightRadius
        | BorderBottomRightRadius | BorderBottomLeftRadius => true,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_length_without_a_unit_counts_only_in_quirks_mode() {
        const BODY: &str = "<style>div { font-size: 20px; width: 300px } p { font-size: 12; width: 90; margin: 7 0 0; padding-left: 0 }
            p { gap: 4px; gap: 9 } #calc { width: calc(2 * 45px) }</style><div><p>a</p><p id=calc>b</p></div>";
        const READ: &str = "[...document.querySelectorAll('p')].map(p => { const s = getComputedStyle(p); \
            return [s.fontSize, s.width, s.marginTop, s.rowGap].join() }).join(' ')";
        for (doctype, expected) in [
            ("<!DOCTYPE html>", "< 20px,300px,20px,4px 20px,90px,20px,4px"),
            ("", "< 12px,90px,7px,4px 12px,90px,7px,4px"),
        ] {
            let mut page = crate::WebView::new_headless(800, 600);
            page.set_html_no_js(&alloc::format!("{doctype}{BODY}"));
            page.eval_js_for_devtools(READ);
            assert_eq!(page.js_console().last().unwrap(), expected);
        }
    }
}
