//! Exercise the display list and tile rasterizer without GUI, network or scripts.
use super::{DisplayList, ImageCache, LayoutBox};
use crate::layout::{compute_subtree_bottom, BoxType};
use crate::style::{ClipLength, ClipPathVal};

const COLOR: u32 = 0xffeb7120;

fn block(x: i32, y: i32, width: i32, height: i32, degrees: i32) -> LayoutBox {
    let mut node = LayoutBox::new(None, BoxType::Block);
    node.x = x;
    node.y = y;
    node.width = width;
    node.height = height;
    node.effects.transform_origin_x = 0;
    node.effects.transform_origin_y = 0;
    node.effects.transform_rotate = degrees * 100;
    node
}

fn tile(root: &mut LayoutBox, y: i32, partial: bool) -> Vec<u32> {
    compute_subtree_bottom(root, None);
    let mut list = DisplayList::new();
    list.rebuild(root, partial.then_some((y, y + 256)));
    let mut pixels = vec![0; 64 * 256];
    list.rasterize_tile(&ImageCache::new(), pixels.as_mut_ptr(), 64, 256, y, y + 256);
    pixels
}

fn check_pixels(pixels: &[u32], inside: impl Fn(i32, i32) -> bool) {
    for (i, &color) in pixels.iter().enumerate() {
        let (x, y) = (i as i32 % 64, i as i32 / 64);
        assert_eq!(color, if inside(x, y) { COLOR } else { 0 }, "pixel {x},{y}");
    }
}

#[test]
fn sides_of_a_round_border_meet_on_the_diagonals() {
    let mut root = block(0, 0, 40, 40, 0);
    root.border_top_left_radius = 20;
    root.border_top_right_radius = 20;
    root.border_bottom_right_radius = 20;
    root.border_bottom_left_radius = 20;
    (root.border_top_width, root.border_right_width, root.border_bottom_width, root.border_left_width) = (6, 6, 6, 6);
    (root.border_top_color, root.border_left_color) = (COLOR, 0xff0000ff);
    (root.border_right_color, root.border_bottom_color) = (0xff00ff00, 0);
    let pixels = tile(&mut root, 0, false);
    let at = |x: usize, y: usize| pixels[y * 64 + x];
    assert_eq!([at(20, 2), at(37, 20), at(20, 37), at(2, 20), at(20, 20), at(1, 1)], [COLOR, 0xff00ff00, 0, 0xff0000ff, 0, 0]);
}

#[test]
fn nested_opposite_rotations_about_distinct_origins_translate_the_child() {
    let mut parent = block(20, 20, 24, 24, 90);
    let mut child = block(12, 4, 10, 4, -90);
    child.bg_color = COLOR;
    parent.children.push(child);
    check_pixels(&tile(&mut parent, 0, true), |x, y| {
        (16..26).contains(&x) && (32..36).contains(&y)
    });
}

#[test]
fn overflow_clip_moves_with_its_parent_but_not_with_the_child() {
    let mut parent = block(40, 20, 20, 8, 90);
    parent.overflow_hidden = true;
    let mut child = block(8, 2, 20, 18, -90);
    child.bg_color = COLOR;
    parent.children.push(child);
    check_pixels(&tile(&mut parent, 0, true), |x, y| {
        (38..40).contains(&x) && (28..40).contains(&y)
    });
}

#[test]
fn diagonal_clip_is_more_than_its_bounding_box() {
    let mut parent = block(30, 20, 20, 8, 45);
    parent.overflow_hidden = true;
    let mut child = block(-30, -30, 80, 80, 0);
    child.bg_color = COLOR;
    parent.children.push(child);
    check_pixels(&tile(&mut parent, 0, false), |x, y| {
        let u = (x + y - 49) as f64 * core::f64::consts::FRAC_1_SQRT_2;
        let v = (y - x + 10) as f64 * core::f64::consts::FRAC_1_SQRT_2;
        (0.0..20.0).contains(&u) && (0.0..8.0).contains(&v)
    });
}

#[test]
fn inset_is_applied_in_local_space_inside_an_unrotated_window() {
    let mut parent = block(24, 20, 16, 10, 0);
    parent.overflow_hidden = true;
    let mut child = block(12, -6, 40, 8, 90);
    child.bg_color = COLOR;
    child.effects.clip_path = ClipPathVal::Inset {
        edges: [ClipLength::Px(2); 4],
        radius: ClipLength::Px(0),
    };
    parent.children.push(child);
    check_pixels(&tile(&mut parent, 0, true), |x, y| {
        (30..34).contains(&x) && (20..30).contains(&y)
    });
}

#[test]
fn partial_index_keeps_content_rotated_into_a_different_tile() {
    let mut root = block(0, 0, 64, 10, 0);
    let mut parent = block(24, 0, 320, 10, 90);
    let mut child = block(0, 0, 320, 10, 0);
    child.bg_color = COLOR;
    parent.children.push(child);
    root.children.push(parent);
    let full = tile(&mut root, 256, false);
    check_pixels(&full, |x, y| (14..24).contains(&x) && y < 64);
    assert!(tile(&mut root, 256, true) == full);
}

#[test]
fn css_rotates_replaced_images_and_svg_in_block_and_inline_layout() {
    use crate::{css, dom::Tag, html, layout, style};
    for tag in [Tag::Svg, Tag::Img] {
        let markup = if tag == Tag::Svg {
            "<svg width='12' height='4'></svg>"
        } else {
            "<img src='icon' width='12' height='4'>"
        };
        let dom = html::parse(&format!("<html><body>{markup}</body></html>"));
        let id = (0..dom.nodes.len())
            .find(|&id| dom.tag(id) == Some(tag))
            .unwrap();
        let key = if tag == Tag::Svg {
            layout::svg_inline_key(id)
        } else {
            "icon".into()
        };
        let mut images = ImageCache::new();
        images.add(key, vec![COLOR; 12 * 4], 12, 4);
        for display in ["inline", "block"] {
            let sheet = css::parse_stylesheet(&format!(
                "html,body {{padding:0; margin:0}}
                 svg,img {{display:{display}; width:12px; height:4px; vertical-align:top;
                 transform-origin: 4px 4px; transform:rotate(0.25turn)}}"
            ));
            let sheets = style::PreparedStylesheets::prepare(&[&sheet], 64, 256);
            let (resolved, mut pseudo) =
                style::resolve_styles_prepared(&dom, &sheets, 64, 256, &mut Vec::new());
            let root = layout::layout(&dom, &resolved, &mut pseudo, 64, 256, &images);
            let mut list = DisplayList::new();
            list.rebuild(&root, Some((0, 256)));
            let mut pixels = vec![0; 64 * 256];
            list.rasterize_tile(&images, pixels.as_mut_ptr(), 64, 256, 0, 256);
            for (i, &color) in pixels.iter().enumerate() {
                let (x, y) = (i % 64, i / 64);
                assert_eq!(
                    color == COLOR,
                    (4..8).contains(&x) && y < 12,
                    "{markup} display={display} pixel {x},{y}"
                );
            }
        }
    }
}

#[test]
fn odd_size_rotates_around_its_fractional_center() {
    let mut node = block(3, 5, 9, 3, 90);
    node.bg_color = COLOR;
    node.effects.transform_origin_x = 5000;
    node.effects.transform_origin_y = 5000;
    check_pixels(&tile(&mut node, 0, true), |x, y| {
        (6..9).contains(&x) && (2..11).contains(&y)
    });
}

#[test]
fn narrow_window_clips_an_oblique_indicator_with_an_external_pivot() {
    // The thin source lies completely to the right of the viewport, and its
    // pivot lies below the window. Only the rotated middle intersects the tile.
    let mut window = block(8, 260, 52, 22, 0);
    window.overflow_hidden = true;
    let mut indicator = block(130, -137, 4, 192, 0);
    indicator.effects.transform_rotate = -6920;
    indicator.effects.transform_origin_x = 5000;
    indicator.effects.transform_origin_y = 10000;
    indicator.bg_color = 0x80e67020;
    window.children.push(indicator);
    let pixels = tile(&mut window, 256, true);
    let mut visible = 0;
    let (sin, cos) = (-69.2f64).to_radians().sin_cos();
    for (i, &color) in pixels.iter().enumerate() {
        let x = (i % 64) as f64 + 0.5;
        let y = (i / 64) as f64 + 256.5;
        let dx = x - 140.0;
        let dy = y - 315.0;
        let u = cos * dx + sin * dy;
        let v = cos * dy - sin * dx;
        let window = (8.0..60.0).contains(&x) && (260.0..282.0).contains(&y);
        // The edge is smooth across one pixel.
        let depth = (2.0 - u.abs()).min(-v).min(v + 192.0);
        visible += usize::from(window && depth > 0.0);
        if !window || depth < -0.75 {
            assert_eq!(color, 0, "pixel {x},{y}");
        } else if depth > 0.75 {
            assert_eq!(color, 0x80733810, "pixel {x},{y}");
        }
    }
    assert!(visible > 100);
}

#[test]
fn scaled_border_chevrons_match_their_final_size() {
    fn arrow(size: i32, thickness: i32, scale: i32, degrees: i32) -> LayoutBox {
        let mut node = block(25, 30, size, size, degrees);
        node.effects.transform_sx = scale;
        node.effects.transform_sy = scale;
        node.border_left_color = COLOR;
        node.border_bottom_color = COLOR;
        node.border_left_width = thickness;
        node.border_bottom_width = thickness;
        node
    }
    for degrees in [0, 45, -45] {
        let expected = tile(&mut arrow(10, 2, 1000, degrees), 0, false);
        assert!(expected.iter().any(|&pixel| pixel != 0));
        let scaled = tile(&mut arrow(40, 6, 250, degrees), 0, false);
        let far = scaled.iter().zip(&expected)
            .map(|(a, b)| (0..4).map(|i| (a >> (8 * i) & 255).abs_diff(b >> (8 * i) & 255)).max().unwrap())
            .max().unwrap();
        assert!(far <= 18, "border scale at {degrees} degrees: {far}");
    }
}

/// Pixels of a page, 200 wide and 120 high.
fn painted(html: &str) -> Vec<u32> {
    let mut view = crate::WebView::new_headless(200, 120);
    view.set_html_no_js(&alloc::format!("<style>body{{margin:0;background:#fff}}div{{position:absolute}}</style>{html}"));
    view.render_viewport_at(0);
    let mut pixels = vec![0; 200 * 120];
    view.snapshot_viewport_pixels(&mut pixels, 200, 120, 0);
    pixels
}

#[test]
fn enlarged_boxes_look_like_large_ones() {
    for (scaled, large) in [
        // The box itself, around its centre and around a corner.
        ("<div style='left:40px;top:30px;width:30px;height:20px;background:red;transform:scale(2)'></div>",
            "<div style='left:25px;top:20px;width:60px;height:40px;background:red'></div>"),
        ("<div style='left:10px;top:10px;width:30px;height:20px;background:red;transform:scale(3,2);transform-origin:0 0'></div>",
            "<div style='left:10px;top:10px;width:90px;height:40px;background:red'></div>"),
        // What it contains, with borders, corners and clipping.
        ("<div style='left:10px;top:10px;width:50px;height:30px;transform:scale(2);transform-origin:0 0'>\
            <div style='left:5px;top:5px;width:20px;height:10px;background:blue;border:1px solid red;border-radius:4px'></div></div>",
            "<div style='left:20px;top:20px;width:40px;height:20px;background:blue;border:2px solid red;border-radius:8px'></div>"),
        ("<div style='left:10px;top:10px;width:20px;height:20px;overflow:hidden;transform:scale(2);transform-origin:0 0'>\
            <div style='left:10px;top:-5px;width:50px;height:50px;background:blue'></div></div>",
            "<div style='left:30px;top:10px;width:20px;height:40px;background:blue'></div>"),
        // Scales multiply, and shrinking works alike.
        ("<div style='left:10px;top:10px;transform:scale(4);transform-origin:0 0'>\
            <div style='width:20px;height:20px;background:red;transform:scale(.5);transform-origin:0 0'></div></div>",
            "<div style='left:10px;top:10px;width:40px;height:40px;background:red'></div>"),
        // A mirror image.
        ("<div style='left:10px;top:10px;width:40px;height:20px;transform:scaleX(-1)'><div style='width:10px;height:20px;background:red'></div></div>",
            "<div style='left:40px;top:10px;width:10px;height:20px;background:red'></div>"),
        // Turned as well.
        ("<div style='left:50px;top:50px;width:20px;height:10px;background:red;transform:rotate(90deg) scale(2)'></div>",
            "<div style='left:50px;top:35px;width:20px;height:40px;background:red'></div>"),
    ] {
        let (got, want) = (painted(scaled), painted(large));
        let wrong = got.iter().zip(&want).filter(|(a, b)| a != b).count();
        assert_eq!(wrong, 0, "{scaled}");
    }
}
