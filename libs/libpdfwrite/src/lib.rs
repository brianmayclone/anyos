//! Drawing commands of a page, and [`Writer`], which makes a PDF file of them.
//! `libpdf` reads files into the same commands. [`layout`] has pages for printing.
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]
extern crate alloc;

pub mod layout;
mod write;
pub use write::Writer;

use alloc::vec::Vec;
use alloc::sync::Arc;

/// Left, bottom, right and top in points; y grows upwards.
pub type Rect = [f64; 4];

/// Names of the blend modes, in the order of [`Command::Blend`].
pub const BLEND: [&str; 16] = ["Normal", "Multiply", "Screen", "Overlay", "Darken", "Lighten", "ColorDodge", "ColorBurn", "SoftLight",
    "HardLight", "Difference", "Exclusion", "Hue", "Saturation", "Color", "Luminosity"];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Segment {
    Move([f64; 2]),
    Line([f64; 2]),
    /// Two control points and the end.
    Curve([[f64; 2]; 3]),
    Close,
}
pub type Path = Vec<Segment>;

/// Fills the square from (0, 0) to (1, 1), first row at the top.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub width: usize,
    pub height: usize,
    /// Red, green, blue and alpha, not multiplied.
    /// Shared, as a picture can be drawn many times.
    pub pixels: Arc<Vec<u8>>,
    /// Only alpha counts, the current fill colour shows through.
    pub stencil: bool,
}

/// Colours are red, green and blue of sRGB from 0 to 1. At the beginning both
/// are black and lines are one point wide.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Save,
    Restore,
    /// a, b, c, d, e, f as in PDF, before the current transformation.
    Transform([f64; 6]),
    LineWidth(f64),
    /// 0 butt, 1 round, 2 square.
    LineCap(u8),
    /// 0 miter, 1 round, 2 bevel.
    LineJoin(u8),
    MiterLimit(f64),
    /// Phase and lengths; without lengths the line is solid.
    Dash(f64, Vec<f64>),
    FillColour([f64; 3]),
    StrokeColour([f64; 3]),
    FillAlpha(f64),
    StrokeAlpha(f64),
    /// 0 Normal, Multiply, Screen, Overlay, Darken, Lighten, ColorDodge, ColorBurn,
    /// SoftLight, HardLight, Difference, Exclusion, Hue, Saturation, Color, Luminosity.
    Blend(u8),
    Fill { path: Path, even_odd: bool },
    Stroke(Path),
    FillStroke { path: Path, even_odd: bool },
    Clip { path: Path, even_odd: bool },
    /// Colours at equal distances from one point to the other.
    Linear { points: [[f64; 2]; 2], extend: [bool; 2], colours: Vec<[f64; 3]> },
    /// The same between two circles of x, y and radius.
    Radial { circles: [[f64; 3]; 2], extend: [bool; 2], colours: Vec<[f64; 3]> },
    Picture(Picture),
    /// What follows until `EndGroup` is drawn on its own and then as one.
    BeginGroup,
    EndGroup,
    /// What follows is seen as much as this drawing is bright, or as much as it
    /// covers. Without one everything is seen again. It ends with `Restore`.
    Mask(Option<Mask>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Mask {
    /// In the coordinates of the command.
    pub commands: Vec<Command>,
    /// Brightness counts, otherwise alpha.
    pub bright: bool,
    /// Brightness where nothing is drawn.
    pub below: f64,
}
