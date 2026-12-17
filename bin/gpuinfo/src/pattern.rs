//! Identical input for the native encoder test and the optional AMD harness.
//! No framebuffer access. The white marker moves over four color bars.
pub fn fill(pixels: &mut [u32], width: usize, height: usize, frame: usize) {
    let colors = [0xffe02010, 0xff20dc10, 0xff1020e0, 0xff404040];
    let marker = frame % (width / 64);
    for (y, row) in pixels.chunks_exact_mut(width).enumerate() {
        for (x, pixel) in row.iter_mut().enumerate() {
            *pixel = if x / 64 == marker && y < height / 4 {
                0xffffffff
            } else {
                colors[4 * x / width]
            };
        }
    }
}
