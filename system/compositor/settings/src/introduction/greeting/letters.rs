//! Original pen paths for the greetings in the installer languages.
//! Each letter is positioned by hand. The baseline is near 78, with space
//! underneath for the returning stroke of the j.

use Command::{Curve as C, Move as M};

pub(super) enum Command {
    Move(i16, i16),
    Curve(i16, i16, i16, i16, i16, i16),
}

type Letter = &'static [Command];
pub(super) struct Word {
    pub width: u32,
    pub marks: &'static [(i16, Letter)],
    pub letters: &'static [(i16, Letter)],
}

pub(super) fn word(text: &str) -> Option<Word> {
    let (width, letters): (_, &[_]) = match text {
        "Hallo" => (204, &[(6, H), (68, A), (104, L), (132, L2), (158, O)]),
        "Hello" => (200, &[(6, H), (68, E), (100, L), (128, L2), (154, O)]),
        "Hoi" => (148, &[(6, H), (68, O), (106, I)]),
        "Ciao" => (176, &[(6, CAP_C), (58, I), (94, A), (130, O)]),
        "Hola" => (178, &[(6, H), (68, O), (104, L), (128, A)]),
        "Cześć" => (210, &[(6, CAP_C), (58, Z), (94, E), (129, S_ACUTE), (166, C_ACUTE)]),
        "Bonjour" => (284, &[(6, B), (57, O), (95, N), (137, J), (166, O), (204, U), (246, R)]),
        _ => return None,
    };
    // Finish the word before lifting the pencil for dots and accents.
    let marks: &[_] = match text {
        "Hoi" => &[(106, DOT)],
        "Ciao" => &[(58, DOT)],
        "Bonjour" => &[(138, DOT)],
        "Cześć" => &[(129, ACUTE), (166, ACUTE)],
        _ => &[],
    };
    Some(Word { width, letters, marks })
}

const H: Letter = &[
    M(0, 29), C(8, 24, 21, 12, 21, 20), C(21, 31, 8, 67, 7, 79),
    M(59, 14), C(52, 29, 42, 63, 43, 73), C(44, 84, 55, 74, 64, 64),
    M(1, 56), C(16, 51, 41, 46, 61, 43),
];
const A: Letter = &[
    M(28, 51), C(22, 39, 3, 53, 1, 70), C(-1, 89, 20, 72, 30, 48),
    C(26, 61, 19, 77, 26, 78), C(31, 79, 38, 71, 44, 63),
];
const L: Letter = &[
    M(0, 67), C(15, 54, 35, 18, 24, 15), C(13, 12, -1, 67, 6, 76),
    C(11, 83, 23, 72, 30, 64),
];
const L2: Letter = &[
    M(0, 66), C(16, 49, 33, 13, 22, 13), C(12, 13, -2, 67, 5, 75),
    C(10, 81, 19, 74, 28, 63),
];
const O: Letter = &[
    M(21, 46), C(11, 46, 0, 60, 2, 72), C(5, 87, 29, 76, 30, 55),
    C(31, 37, 10, 46, 22, 55), C(27, 59, 35, 57, 40, 53),
];
const E: Letter = &[
    M(1, 65), C(23, 63, 32, 45, 20, 45), C(9, 45, -5, 73, 9, 78),
    C(16, 81, 26, 73, 34, 64),
];
const I: Letter = &[
    M(0, 65), C(5, 60, 10, 53, 13, 47), C(8, 63, 2, 77, 11, 78),
    C(17, 79, 27, 70, 38, 62),
];
const CAP_C: Letter = &[
    M(44, 39), C(71, 3, 26, 8, 7, 50), C(-8, 85, 23, 89, 53, 64),
];
const B: Letter = &[
    M(24, 24), C(22, 39, 11, 65, 9, 77),
    M(1, 32), C(28, 7, 69, 13, 48, 36), C(40, 44, 24, 48, 20, 49),
    C(63, 41, 49, 79, 14, 79), C(4, 79, 1, 76, 0, 73),
];
const N: Letter = &[
    M(0, 65), C(7, 55, 11, 48, 12, 47), C(12, 51, 6, 69, 3, 78),
    C(13, 58, 38, 30, 30, 57), C(21, 86, 33, 81, 44, 64),
];
const J: Letter = &[
    M(0, 66), C(8, 55, 14, 46, 15, 46), C(11, 64, 3, 104, -10, 104),
    C(-28, 104, 7, 85, 31, 64),
];
const U: Letter = &[
    M(9, 47), C(-10, 91, 13, 86, 32, 47), C(17, 88, 31, 82, 44, 64),
];
const R: Letter = &[
    M(0, 66), C(15, 45, 12, 39, 9, 42), C(3, 51, 20, 51, 25, 48),
    C(12, 67, 13, 87, 32, 73),
];
const Z: Letter = &[
    M(0, 54), C(6, 43, 21, 54, 29, 47), C(19, 58, 8, 67, 0, 78),
    C(13, 69, 19, 85, 32, 73), C(34, 71, 36, 68, 38, 65),
];
const S_ACUTE: Letter = &[
    M(26, 51), C(27, 38, -1, 49, 11, 59), C(17, 64, 27, 66, 19, 75),
    C(12, 81, -2, 78, 1, 72),
];
const C_ACUTE: Letter = &[
    M(24, 54), C(29, 38, 4, 45, 1, 68), C(-1, 84, 19, 80, 35, 64),
];
const DOT: Letter = &[M(17, 33), C(16, 31, 17, 29, 19, 28)];
const ACUTE: Letter = &[M(17, 36), C(21, 32, 25, 28, 30, 24)];
