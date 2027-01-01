//! Pictures that lie on the cells of a sheet.
use crate::{chart::Corner, sheet::Kept};
use alloc::{string::String, sync::Arc};

#[derive(Clone, Debug)]
pub struct Picture {
    pub name: String,
    pub first: Corner,
    pub last: Corner,
    /// What is cut off at the left, top, right and bottom, in 1/100000 of the picture
    pub crop: [u32; 4],
    /// The file of the picture, such as PNG. Pictures of the same file share it.
    pub data: Arc<[u8]>,
    /// The original. Its data is not empty if it has more than this, such as a frame.
    pub kept: Option<Kept>,
}

/// Type and ending of a picture file. `None` if it is none of those that files hold.
pub fn kind(data: &[u8]) -> Option<(&'static str, &'static str)> {
    Some(match data {
        [0x89, b'P', b'N', b'G', ..] => ("image/png", "png"),
        [0xFF, 0xD8, 0xFF, ..] => ("image/jpeg", "jpeg"),
        [b'G', b'I', b'F', b'8', ..] => ("image/gif", "gif"),
        [b'B', b'M', ..] => ("image/bmp", "bmp"),
        [b'I', b'I', 42, 0, ..] | [b'M', b'M', 0, 42, ..] => ("image/tiff", "tiff"),
        [1, 0, 0, 0, ..] if data.get(40..44) == Some(b" EMF") => ("image/x-emf", "emf"),
        [0xD7, 0xCD, 0xC6, 0x9A, ..] => ("image/x-wmf", "wmf"),
        _ => return None,
    })
}
