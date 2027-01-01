//! The letters of anyOS, drawn by its own library.

extern crate libfont;

use libanysky::view::letters::Pen;

pub struct Fonts([u32; 2]);

impl Fonts {
    pub fn new() -> Fonts {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../sysroot/System/fonts");
        libfont_client::init();
        libfont_client::set_subpixel(false);
        Fonts(["inter-regular.ttf", "inter-bold.ttf"].map(|name| {
            let data = std::fs::read(format!("{folder}/{name}")).unwrap_or_else(|e| panic!("{folder}/{name}: {e}"));
            libfont_client::load_data(&data).expect("the font cannot be read")
        }))
    }
}

impl Pen for Fonts {
    fn measure(&mut self, bold: bool, size: u16, text: &str) -> [i32; 2] {
        let (w, h) = libfont_client::measure(self.0[usize::from(bold)], size, text);
        [w as i32, h as i32]
    }
    fn draw(&mut self, bold: bool, size: u16, text: &str, picture: &mut [u32], width: usize, at: [i32; 2]) {
        let high = picture.len() / width;
        libfont_client::draw_string_buf(picture.as_mut_ptr(), width as u32, high as u32, at[0], at[1], 0xFFFF_FFFF, self.0[usize::from(bold)], size, text);
    }
}
