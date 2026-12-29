//! From mouse and keys to commands: tools, windows and the camera. The program
//! around it only hands in what the player does and how much time has passed.

pub mod act;
pub mod panels;
pub mod session;

pub use session::Session;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Key {
    Char(char),
    Left, Right, Up, Down, Escape, Tab, Space, Delete,
    /// Shows how many pictures a second there are.
    Rate,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Button {
    Left, Right, Middle,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Input {
    /// Pixels from the left upper corner.
    Move(f32, f32),
    Press(Button),
    Release(Button),
    /// Positive is away from the player.
    Wheel(f32),
    Key(Key, bool),
    Size(f32, f32),
}
