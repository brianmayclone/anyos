//! Lists of corners that change with every picture. Cards keep the memory of
//! a buffer as long as its size stays, so the size only moves in steps.
use alloc::vec::Vec;
use libgl_client as gl;

/// Numbers that a list of this length gets room for, at most an eighth more.
pub(super) fn room(len: usize) -> usize {
    let len = len.max(1024);
    len.next_multiple_of(len.next_power_of_two() / 16)
}

/// Fill the bound buffer. The list is as long as before afterwards.
pub(super) fn pour(list: &mut Vec<f32>) {
    let len = list.len();
    list.resize(room(len), 0.0);
    gl::buffer_data_f32(gl::GL_ARRAY_BUFFER, list, gl::GL_STATIC_DRAW);
    list.truncate(len);
}
