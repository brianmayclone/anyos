//! Borders made of an image, https://www.w3.org/TR/css-backgrounds-3/#border-images

use super::BackgroundImageVal;
use crate::css::Property;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Extent {
    /// Times the width of the border, or pixels of the image for slices.
    Number(f32),
    Pixels(i32),
    /// Of the image or the area it covers.
    Percent(f32),
    /// The size of the slice.
    Auto,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filling {
    Stretch,
    Repeat,
    Round,
    Space,
}

/// All sides in the order top, right, bottom, left.
#[derive(Clone, Debug, PartialEq)]
pub struct BorderImage {
    pub source: BackgroundImageVal,
    pub slice: [Extent; 4],
    /// Paint the middle of the image too.
    pub fill: bool,
    pub width: [Extent; 4],
    pub outset: [Extent; 4],
    pub repeat: [Filling; 2],
}

impl Default for BorderImage {
    fn default() -> Self {
        Self {
            source: BackgroundImageVal::None,
            slice: [Extent::Percent(100.0); 4],
            fill: false,
            width: [Extent::Number(1.0); 4],
            outset: [Extent::Number(0.0); 4],
            repeat: [Filling::Stretch; 2],
        }
    }
}

impl BorderImage {
    pub(crate) fn copy(&mut self, from: Option<&Self>, property: &Property) {
        let from = from.cloned().unwrap_or_default();
        match property {
            Property::BorderImageSource => self.source = from.source,
            Property::BorderImageSlice => (self.slice, self.fill) = (from.slice, from.fill),
            Property::BorderImageWidth => self.width = from.width,
            Property::BorderImageOutset => self.outset = from.outset,
            Property::BorderImageRepeat => self.repeat = from.repeat,
            _ => {}
        }
    }

    /// How far the image reaches beyond the border.
    pub(crate) fn outsets(&self, borders: [i32; 4]) -> [i32; 4] {
        core::array::from_fn(|side| match self.outset[side] {
            Extent::Number(times) => (times * borders[side] as f32 + 0.5) as i32,
            Extent::Pixels(px) => px,
            _ => 0,
        })
    }

    /// The slices in pixels of an image of this size.
    pub(crate) fn slices(&self, (w, h): (i32, i32)) -> [i32; 4] {
        core::array::from_fn(|side| {
            let whole = if side % 2 == 0 { h } else { w };
            let px = match self.slice[side] {
                Extent::Percent(share) => whole as f32 * share / 100.0,
                Extent::Number(px) => px,
                _ => 0.0,
            };
            ((px + 0.5) as i32).clamp(0, whole)
        })
    }

    /// The painted widths in an area of this size.
    pub(crate) fn widths(&self, (w, h): (i32, i32), borders: [i32; 4], slices: [i32; 4]) -> [i32; 4] {
        let wanted: [f32; 4] = core::array::from_fn(|side| match self.width[side] {
            Extent::Number(times) => times * borders[side] as f32,
            Extent::Pixels(px) => px as f32,
            Extent::Percent(share) => (if side % 2 == 0 { h } else { w }) as f32 * share / 100.0,
            Extent::Auto => slices[side] as f32,
        });
        // Opposite sides that would overlap shrink all of them alike.
        let fit = |space: i32, sum: f32| if sum > space as f32 { space as f32 / sum } else { 1.0 };
        let factor = fit(w, wanted[1] + wanted[3]).min(fit(h, wanted[0] + wanted[2]));
        wanted.map(|px| (px * factor + 0.5) as i32)
    }
}

/// One to four values for the four sides.
pub(crate) fn four<T: Copy>(values: &[T]) -> Option<[T; 4]> {
    Some(match *values {
        [all] => [all; 4],
        [vertical, horizontal] => [vertical, horizontal, vertical, horizontal],
        [top, horizontal, bottom] => [top, horizontal, bottom, horizontal],
        [top, right, bottom, left] => [top, right, bottom, left],
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::WebView;
    use alloc::format;

    fn image(rule: &str) -> Option<BorderImage> {
        let mut page = WebView::new_headless(400, 300);
        page.set_html_no_js(&format!("<style>#a{{{rule}}}</style><div id=a>x</div>"));
        let dom = page.dom().unwrap();
        let node = (0..dom.nodes.len()).find(|&node| dom.attr(node, "id") == Some("a")).unwrap();
        page.resolved_style_ref(node).unwrap().effects.border_image.as_deref().cloned()
            .filter(|image| image.source != BackgroundImageVal::None)
    }

    #[test]
    fn the_shorthand_sets_every_part() {
        use Extent::*;
        let all = image("border-image: url(A.png) 30 20% fill / 2 10px auto / 5px round space").unwrap();
        assert_eq!(all.source.url(), Some("A.png"));
        assert_eq!((all.slice, all.fill), ([Number(30.0), Percent(20.0), Number(30.0), Percent(20.0)], true));
        assert_eq!(all.width, [Number(2.0), Pixels(10), Auto, Pixels(10)]);
        assert_eq!((all.outset, all.repeat), ([Pixels(5); 4], [Filling::Round, Filling::Space]));
        let some = image("--c: red; border-image: linear-gradient(90deg, var(--c), blue) 1").unwrap();
        assert_eq!((some.slice, some.width), ([Number(1.0); 4], [Number(1.0); 4]));
        assert_eq!(image("border-image-slice: 5; border-image-source: url(b.png)").unwrap().slice, [Number(5.0); 4]);
        assert_eq!(image("border-image: url(a.png) 1; border-image: url(b.png) 1 nonsense").unwrap().source.url(), Some("a.png"));
        assert_eq!(image("border-image: url(a.png) 1; border: 1px solid"), None);
        assert_eq!(image("border-image: url(a.png) 1; border-image: none"), None);
        assert_eq!(image("border-image: url(a.png) 1; border-image: initial"), None);
    }

    #[test]
    fn wide_borders_shrink_to_the_area() {
        let image = BorderImage { width: [Extent::Pixels(60); 4], ..BorderImage::default() };
        assert_eq!(image.widths((80, 200), [0; 4], [0; 4]), [40; 4]);
        assert_eq!(image.slices((30, 20)), [20, 30, 20, 30]);
    }
}
