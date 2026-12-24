//! Parts of a box that few boxes need.
//!
//! A page consists mostly of words, and every word is a box. What only form
//! controls or decorated elements have is therefore kept apart, and exists
//! only where it differs from the usual values.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use core::ops::{Deref, DerefMut};

use crate::style::{
    BackgroundClipVal, BackgroundImageVal, BackgroundRepeatVal, BackgroundSizeVal, BorderStyleVal, ClipPathVal,
    FilterVal, ImageLayer, ObjectFit,
};

/// The usual values of a part.
pub trait Usual: Sized + 'static {
    const USUAL: Self;
    fn usual() -> &'static Self;
}

/// A part that reads like its usual values until something is written to it.
/// Assign with `set_rare!` if the value may well be the usual one.
#[derive(Clone)]
pub struct Rare<T: Usual>(Option<Box<T>>);

impl<T: Usual> Default for Rare<T> {
    fn default() -> Self {
        Self(None)
    }
}

impl<T: Usual> Deref for Rare<T> {
    type Target = T;
    #[inline]
    fn deref(&self) -> &T {
        match &self.0 {
            Some(part) => part,
            None => T::usual(),
        }
    }
}

impl<T: Usual> DerefMut for Rare<T> {
    fn deref_mut(&mut self) -> &mut T {
        self.0.get_or_insert_with(|| Box::new(T::USUAL))
    }
}

impl<T: Usual + PartialEq> PartialEq for Rare<T> {
    fn eq(&self, other: &Self) -> bool {
        (self.0.is_none() && other.0.is_none()) || **self == **other
    }
}

/// Write to a rare part only if that changes something.
macro_rules! set_rare {
    ($bx:expr, $part:ident, $field:ident, $value:expr) => {{
        let value = $value;
        if $bx.$part.$field != value {
            $bx.$part.$field = value;
        }
    }};
}
pub(crate) use set_rare;

macro_rules! usual {
    ($type:ident { $($field:ident: $value:expr,)* }) => {
        impl Usual for $type {
            const USUAL: Self = Self { $($field: $value,)* };
            fn usual() -> &'static Self {
                static USUAL: $type = <$type as Usual>::USUAL;
                &USUAL
            }
        }
    };
}

/// What a form control shows besides its kind.
#[derive(Clone, PartialEq)]
pub struct FormParts {
    pub text_indent: i32,
    /// Placeholder text for form text inputs.
    pub placeholder: Option<String>,
    /// True when this text-like input originated from `<input type="search">`.
    pub is_search: bool,
    /// Default value for form text inputs.
    pub value: Option<String>,
    /// Pipe-separated option labels for `<select>` (used by native DropDown).
    pub options: Option<String>,
    /// Index of the initially selected `<option>` (0-based).
    pub selected_index: i32,
    /// Pipe-separated option values for `<select>` (parallel to `options`).
    pub option_values: Option<String>,
    /// Whether `<select>` has `multiple` attribute.
    pub multiple: bool,
    /// `size` attribute for `<select>` (number of visible rows, 0 = default dropdown).
    pub size: u32,
    pub disabled: bool,
    /// State of a checkbox or radio button.
    pub checked: bool,
    pub readonly: bool,
    pub required: bool,
    /// `min`, `max` and `step` (for number/range/date/time).
    pub min: Option<String>,
    pub max: Option<String>,
    pub step: Option<String>,
    /// `pattern` attribute (regex constraint).
    pub pattern: Option<String>,
    /// `maxlength` attribute (-1 = unset).
    pub maxlength: i32,
    /// `minlength` attribute (-1 = unset).
    pub minlength: i32,
    /// Pipe-separated suggestions of the `<datalist>` named by `list`.
    pub datalist: Option<String>,
}

usual!(FormParts {
    text_indent: 0,
    placeholder: None,
    is_search: false,
    value: None,
    options: None,
    selected_index: -1,
    option_values: None,
    multiple: false,
    size: 0,
    disabled: false,
    checked: false,
    readonly: false,
    required: false,
    min: None,
    max: None,
    step: None,
    pattern: None,
    maxlength: -1,
    minlength: -1,
    datalist: None,
});

/// The mask of a box.
#[derive(Clone, PartialEq)]
pub struct MaskParts {
    pub image: BackgroundImageVal,
    pub size: BackgroundSizeVal,
    pub repeat: BackgroundRepeatVal,
    pub clip: BackgroundClipVal,
    pub origin: BackgroundClipVal,
    pub position_x: i32,
    pub position_x_is_percent: bool,
    pub position_y: i32,
    pub position_y_is_percent: bool,
    pub offset: [i32; 2],
}

usual!(MaskParts {
    image: BackgroundImageVal::None,
    size: BackgroundSizeVal::Auto,
    repeat: BackgroundRepeatVal::Repeat,
    clip: BackgroundClipVal::BorderBox,
    origin: BackgroundClipVal::BorderBox,
    position_x: 0,
    position_x_is_percent: true,
    position_y: 0,
    position_y_is_percent: true,
    offset: [0; 2],
});

/// The images of a background and where they go.
#[derive(Clone, PartialEq)]
pub struct BackgroundParts {
    pub image: BackgroundImageVal,
    pub size: BackgroundSizeVal,
    pub repeat: BackgroundRepeatVal,
    pub clip: BackgroundClipVal,
    pub origin: BackgroundClipVal,
    pub position_x: i32,
    pub position_x_is_percent: bool,
    pub position_y: i32,
    pub position_y_is_percent: bool,
    pub offset: [i32; 2],
    /// Images below the first one, top to bottom.
    pub rest: Vec<ImageLayer>,
    /// Inline-run bounds for `background-clip:text` gradients.
    ///
    /// Text layout splits inline text into fragments (usually words).  CSS paints
    /// a text-clipped background over the inline box/line run, not independently
    /// over every emitted word fragment, so the renderer needs these sibling-run
    /// coordinates to sample gradients continuously.
    pub text_origin_x: i32,
    pub text_width: i32,
}

usual!(BackgroundParts {
    image: BackgroundImageVal::None,
    size: BackgroundSizeVal::Auto,
    repeat: BackgroundRepeatVal::Repeat,
    clip: BackgroundClipVal::BorderBox,
    origin: BackgroundClipVal::PaddingBox,
    position_x: 0,
    position_x_is_percent: true,
    position_y: 0,
    position_y_is_percent: true,
    offset: [0; 2],
    rest: Vec::new(),
    text_origin_x: 0,
    text_width: 0,
});

/// Outline, transform, filters and clipping.
#[derive(Clone, PartialEq)]
pub struct EffectParts {
    pub outline_width: i32,
    pub outline_style: BorderStyleVal,
    pub outline_color: u32,
    pub outline_offset: i32,
    /// CSS filter effects.
    pub filter: FilterVal,
    /// Blur radius (px) of `backdrop-filter`.  0 = no effect.
    pub backdrop_filter_blur: i32,
    pub clip_path: ClipPathVal,
    /// CSS `clip: rect(top, right, bottom, left)` for absolute elements.
    /// Values are in px relative to the element's own top-left corner.
    pub clip_rect: Option<[i32; 4]>,
    /// The legend on the top border of a fieldset. The border is not painted
    /// behind it, and moves down to the middle of a higher legend.
    pub legend: Option<[i32; 4]>,
    /// Object-fit for `<img>` elements.
    pub object_fit: ObjectFit,
    pub object_position_x: i32,
    pub object_position_x_is_percent: bool,
    pub object_position_y: i32,
    pub object_position_y_is_percent: bool,
    /// CSS transform translation in percent of the box size (pct * 100).
    pub transform_tx_pct: i32,
    pub transform_ty_pct: i32,
    /// CSS transform scale (×1000 fixed-point, 1000 = 1.0).
    pub transform_sx: i32,
    pub transform_sy: i32,
    /// CSS transform origin (px or pct*100 of the box size).
    pub transform_origin_x: i32,
    pub transform_origin_x_is_percent: bool,
    pub transform_origin_y: i32,
    pub transform_origin_y_is_percent: bool,
    /// CSS transform rotation in degrees (×100 fixed-point).
    pub transform_rotate: i32,
}

usual!(EffectParts {
    outline_width: 0,
    outline_style: BorderStyleVal::None,
    outline_color: 0,
    outline_offset: 0,
    filter: FilterVal::none(),
    backdrop_filter_blur: 0,
    clip_path: ClipPathVal::None,
    clip_rect: None,
    legend: None,
    object_fit: ObjectFit::Fill,
    object_position_x: 5000,
    object_position_x_is_percent: true,
    object_position_y: 5000,
    object_position_y_is_percent: true,
    transform_tx_pct: 0,
    transform_ty_pct: 0,
    transform_sx: 1000,
    transform_sy: 1000,
    transform_origin_x: 5000,
    transform_origin_x_is_percent: true,
    transform_origin_y: 5000,
    transform_origin_y_is_percent: true,
    transform_rotate: 0,
});

impl super::LayoutBox {
    /// Take over the outline of a style. Without a width nothing else counts.
    pub(super) fn set_outline(&mut self, style: &crate::style::ComputedStyle) {
        if style.outline_width == 0 && self.effects.outline_width == 0 {
            return;
        }
        self.effects.outline_width = style.outline_width;
        self.effects.outline_style = style.outline_style;
        self.effects.outline_color = style.outline_color;
        self.effects.outline_offset = style.outline_offset;
    }
}

#[cfg(test)]
mod tests {
    use super::super::{BoxType, LayoutBox};

    #[test]
    fn a_plain_box_stays_small() {
        assert!(core::mem::size_of::<LayoutBox>() <= 560, "{}", core::mem::size_of::<LayoutBox>());
        let mut bx = LayoutBox::new(None, BoxType::Inline);
        set_rare!(bx, effects, transform_sx, 1000);
        set_rare!(bx, form, selected_index, -1);
        assert!(bx.effects.0.is_none() && bx.form.0.is_none());
        let plain = bx.clone();
        set_rare!(bx, effects, transform_sx, 500);
        assert!(bx != plain);
        assert_eq!((bx.effects.transform_sx, bx.effects.transform_sy), (500, 1000));
        bx.effects.transform_sx = 1000;
        assert!(bx == plain);
    }
}
