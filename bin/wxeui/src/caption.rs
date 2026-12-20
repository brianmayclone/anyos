use libwxeui::WS_MAXIMIZEBOX;
use libanyui_client::dpi;
// Draw only system commands in an application-painted caption. Keep the
// application's background and match the compositor's three 32-DIP slots.
pub(super) fn caption_buttons(
    pixels: &mut [u32],
    stride: u32,
    origin: (i32, i32),
    width: u32,
    height: u32,
    scale: u32,
    style: u32,
    zoomed: bool,
) {
    let slot = dpi::scale_size(32, scale);
    if !(12..=256).contains(&height) || width < 3 * slot || stride == 0 {
        return;
    }
    let cy = (height / 2) as i32 - origin.1;
    let edge = (dpi::scale_size(9, scale) / 2) as i32;
    for i in 0..3 {
        if (i == 1 && style & WS_MAXIMIZEBOX == 0) || (i == 2 && style & 0x20000 == 0) {
            continue;
        }
        let cx = (width - slot / 2 - i * slot) as i32 - origin.0;
        let index = |x: i32, y: i32| {
            if x < 0 || y < 0 || x as u32 >= stride {
                return None;
            }
            Some(y as usize * stride as usize + x as usize)
        };
        let Some(&bg) = index(cx, cy).and_then(|i| pixels.get(i)) else {
            continue;
        };
        let light = ((bg >> 16) & 255) * 3 + ((bg >> 8) & 255) * 6 + (bg & 255) > 1400;
        let color = if light { 0xff202020 } else { 0xffffffff };
        let mut point = |x: i32, y: i32| {
            if let Some(pixel) = index(cx + x, cy + y) {
                if let Some(p) = pixels.get_mut(pixel) {
                    *p = color;
                }
            }
        };
        for j in -edge..=edge {
            match i {
                0 => {
                    point(j, j);
                    point(j, -j);
                }
                1 if zoomed => {
                    if j <= edge - 2 {
                        point(j, -edge + 2);
                        point(j, edge);
                        point(-j - 2, -edge);
                    }
                    if j >= -edge + 2 {
                        point(-edge, j);
                        point(edge - 2, j);
                        point(edge, -j);
                    }
                    point(-edge + 2, -edge + 1);
                    point(edge - 1, edge - 2);
                }
                1 => {
                    point(j, -edge);
                    point(j, edge);
                    point(-edge, j);
                    point(edge, j);
                }
                _ => point(j, 0),
            }
        }
    }
}
