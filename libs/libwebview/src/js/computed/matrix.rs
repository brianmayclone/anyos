//! `transform` as `matrix()` (CSS Transforms 1, 9: resolved value).
use super::*;

/// Shift in pixels, shift in hundredths of a percent of the box, scale in
/// thousandths and the angle in hundredths of a degree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Parts {
    shift: [i32; 2],
    share: [i32; 2],
    scale: [i32; 2],
    angle: i32,
}

impl Parts {
    /// None without a `transform`. `translate`, `scale` and `rotate` are
    /// properties of their own.
    pub(super) fn of(style: &ComputedStyle) -> Option<Self> {
        let effects = &style.effects;
        style.has_transform().then(|| Self {
            shift: [effects.transform_tx, effects.transform_ty],
            share: [effects.transform_tx_pct, effects.transform_ty_pct],
            scale: [effects.transform_sx, effects.transform_sy],
            angle: effects.transform_rotate,
        })
    }

    fn text(&self, size: [i32; 2]) -> String {
        let (sin, cos) = crate::renderer::rotation_components(self.angle);
        let [x, y] = self.scale.map(|scale| scale as f64 / 1000.);
        let (sin, cos) = (sin as f64, cos as f64);
        let shift = |at: usize| self.shift[at] as f64 + size[at] as f64 * self.share[at] as f64 / 10000.;
        let parts = [cos * x, sin * x, -sin * y, cos * y, shift(0), shift(1)].map(number);
        format!("matrix({})", parts.join(", "))
    }
}

/// Up to five decimals, as many as the turn is exact to.
fn number(value: f64) -> String {
    let all = (value * 100_000. + if value < 0. { -0.5 } else { 0.5 }) as i64;
    let sign = if all < 0 { "-" } else { "" };
    let text = format!("{sign}{}.{:05}", all.unsigned_abs() / 100_000, all.unsigned_abs() % 100_000);
    text.trim_end_matches('0').trim_end_matches('.').into()
}

impl QueryStyle {
    /// The matrix for a box of this size, None if nothing transforms it.
    pub(in crate::js) fn matrix(&self, size: [i32; 2]) -> Option<String> {
        Some(self.more.as_ref()?.matrix.as_ref()?.text(size))
    }
}

#[cfg(all(test, feature = "host"))]
#[test]
fn transforms_are_reported_as_a_matrix() {
    for (css, wanted) in [
        ("", "none"), ("transform:none", "none"), ("translate:5px 6px", "none"), ("transform:translate(10px, 50%)", "matrix(1, 0, 0, 1, 10, 20)"),
        ("transform:scale(.5) translateX(-100%)", "matrix(0.5, 0, 0, 0.5, -50, 0)"), ("transform:rotate(90deg)", "matrix(0, 1, -1, 0, 0, 0)"),
        ("transform:translate3d(-7px,0,0)", "matrix(1, 0, 0, 1, -7, 0)"), ("transform:matrix(1, 0, 0, 1, 30, -4)", "matrix(1, 0, 0, 1, 30, -4)"),
        ("transform:matrix(0, 2, -2, 0, 3, 4)", "matrix(0, 2, -2, 0, 3, 4)"), ("transform:matrix(-1, 0, 0, 1, 0, 0)", "matrix(-1, 0, 0, 1, 0, 0)"),
    ] {
        let mut view = crate::WebView::new_headless(300, 200);
        view.set_html(&format!("<!doctype html><style>#a{{width:100px;height:40px;{css}}}</style><div id=a></div>\
            <script>console.log(getComputedStyle(a).transform)</script>"));
        assert_eq!(view.js_console().join(""), wanted, "{css}");
    }
}
