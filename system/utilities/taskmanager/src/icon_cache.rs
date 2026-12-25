use crate::types::ICON_SIZE;
use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use anyos_std::fs;
use anyos_std::icons;

/// Look up installed bundles once. The previous per-thread directory walk
/// prevented the first process table frame from appearing promptly.
#[derive(Default)]
pub struct Icons {
    bundles: Option<Vec<String>>,
    paths: BTreeMap<String, String>,
    cache: BTreeMap<String, Vec<u32>>,
}

impl Icons {
    pub fn get(&mut self, name: &str) -> &[u32] {
        // Avoid filesystem lookups when rows change order. Bound both
        // maps for long-running sessions with many short-lived clients.
        if !self.paths.contains_key(name) {
            if self.paths.len() >= 512 {
                self.paths.clear();
                self.cache.clear();
            }
            let bundles = self.bundles.get_or_insert_with(icons::collect_app_bundles);
            let path = bundles.iter().find(|p| {
                p.rsplit('/')
                    .next()
                    .and_then(|f| f.strip_suffix(".app"))
                    .is_some_and(|stem| stem.eq_ignore_ascii_case(name))
            });
            let file = icons::app_icon_path(path.map(String::as_str).unwrap_or(name));
            self.paths.insert(name.into(), file);
        }
        let file = &self.paths[name];
        if !self.cache.contains_key(file) {
            let pixels = load_app_icon(file);
            self.cache.insert(file.clone(), pixels);
        }
        &self.cache[file]
    }
}
fn load_app_icon(icon_path: &str) -> Vec<u32> {
    let fd = fs::open(icon_path, 0);
    if fd == u32::MAX {
        return Vec::new();
    }

    let mut data = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        let n = fs::read(fd, &mut buf);
        if n == 0 || n == u32::MAX {
            break;
        }
        if data.len() + n as usize > 4 * 1024 * 1024 {
            data.clear();
            break;
        }
        data.extend_from_slice(&buf[..n as usize]);
    }
    fs::close(fd);

    if data.is_empty() {
        return Vec::new();
    }

    // The table draws icons in pixels of the screen.
    let size = libanyui_client::dpi::scale_size(ICON_SIZE, libanyui_client::theme::get_scale_factor());
    let info = match libimage_client::probe_ico_size(&data, size) {
        Some(i) => i,
        None => match libimage_client::probe(&data) {
            Some(i) => i,
            None => return Vec::new(),
        },
    };

    let src_w = info.width;
    let src_h = info.height;
    if src_w == 0
        || src_h == 0
        || src_w > 1024
        || src_h > 1024
        || info.scratch_needed > 16 * 1024 * 1024
    {
        return Vec::new();
    }
    let mut pixels = vec![0u32; (src_w * src_h) as usize];
    let mut scratch = vec![0u8; info.scratch_needed as usize];

    let ok = if info.format == libimage_client::FMT_ICO {
        libimage_client::decode_ico_size(&data, size, &mut pixels, &mut scratch).is_ok()
    } else {
        libimage_client::decode(&data, &mut pixels, &mut scratch).is_ok()
    };
    if !ok {
        return Vec::new();
    }

    if src_w == size && src_h == size {
        return pixels;
    }

    let mut dst = vec![0u32; (size * size) as usize];
    libimage_client::scale_image(
        &pixels,
        src_w,
        src_h,
        &mut dst,
        size,
        size,
        libimage_client::MODE_SCALE,
    );
    dst
}
