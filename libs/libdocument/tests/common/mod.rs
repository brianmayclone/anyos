//! A font whose letters are all half as wide as high.
use libdocument::layout::{Face, Measure};

pub struct Even;
impl Measure for Even {
    fn face(&mut self, _: &str, _: bool, _: bool) -> Face {
        0
    }
    fn height(&mut self, _: Face) -> (i32, i32) {
        (8000, 2000)
    }
    fn advance(&mut self, _: Face, _: char) -> i32 {
        5000
    }
}
