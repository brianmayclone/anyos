//! Sizes, colours and the colour themes of the terminal.


const DEFAULT_CELL_W: u16 = 8;

pub(crate) const DEFAULT_CELL_H: u16 = 16;

pub(crate) const TEXT_PAD: u16 = 4;

// Colors (ARGB)
pub(crate) const COLOR_BG: u32 = 0xFF1E1E28;

pub(crate) const COLOR_PROMPT: u32 = 0xFF64FF64;

pub(crate) const COLOR_TITLE: u32 = 0xFF00C8FF;

pub(crate) const COLOR_DIM: u32 = 0xFF969696;

// Selection highlight colors
pub(crate) const COLOR_SELECT_BG: u32 = 0xFF3A5070;

pub(crate) const COLOR_SELECT_FG: u32 = 0xFFFFFFFF;

// Search highlight color
pub(crate) const COLOR_SEARCH_BG: u32 = 0xFFAA6600;

pub(crate) const COLOR_SEARCH_CURRENT_BG: u32 = 0xFFFF9900;

// Scrollbar
pub(crate) const SCROLLBAR_WIDTH: u32 = 10;

pub(crate) const SCROLLBAR_THUMB_COLOR: u32 = 0xFF606060;

const SCROLLBAR_THUMB_HOVER_COLOR: u32 = 0xFF808080;

pub(crate) const SCROLLBAR_MIN_THUMB_H: u32 = 20;

pub(crate) const MAX_SCRIPT_DEPTH: u32 = 8;

pub(crate) const DEFAULT_FONT_SIZE: u16 = 13;

pub(crate) const FONT_ID_MONO: u32 = 4; // SYSTEM_FONT_MONO in libfont = JetBrains Mono

pub(crate) const MIN_FONT_SIZE: u16 = 8;

pub(crate) const MAX_FONT_SIZE: u16 = 32;

pub(crate) struct Theme {
    pub(crate) name: &'static str,
    pub(crate) bg: u32,
    pub(crate) fg: u32,
    pub(crate) prompt: u32,
    pub(crate) title: u32,
    pub(crate) dim: u32,
    pub(crate) select_bg: u32,
    pub(crate) select_fg: u32,
    // ANSI 8-color palette
    pub(crate) ansi_colors: [u32; 8],
    pub(crate) ansi_bright: [u32; 8],
}

pub(crate) const THEMES: &[Theme] = &[
    Theme {
        name: "Default",
        bg: 0xFF1E1E28,
        fg: 0xFFCCCCCC,
        prompt: 0xFF64FF64,
        title: 0xFF00C8FF,
        dim: 0xFF969696,
        select_bg: 0xFF3A5070,
        select_fg: 0xFFFFFFFF,
        ansi_colors: [
            0xFF505050, 0xFFFF5555, 0xFF50FA7B, 0xFFF1FA8C, 0xFF6272A4, 0xFFFF79C6, 0xFF8BE9FD,
            0xFFCCCCCC,
        ],
        ansi_bright: [
            0xFF6A6A6A, 0xFFFF6E6E, 0xFF69FF94, 0xFFFFFFA5, 0xFF7B8ABD, 0xFFFF92DF, 0xFFA4F0FF,
            0xFFFFFFFF,
        ],
    },
    Theme {
        name: "Dracula",
        bg: 0xFF282A36,
        fg: 0xFFF8F8F2,
        prompt: 0xFF50FA7B,
        title: 0xFF8BE9FD,
        dim: 0xFF6272A4,
        select_bg: 0xFF44475A,
        select_fg: 0xFFF8F8F2,
        ansi_colors: [
            0xFF21222C, 0xFFFF5555, 0xFF50FA7B, 0xFFF1FA8C, 0xFFBD93F9, 0xFFFF79C6, 0xFF8BE9FD,
            0xFFF8F8F2,
        ],
        ansi_bright: [
            0xFF6272A4, 0xFFFF6E6E, 0xFF69FF94, 0xFFFFFFA5, 0xFFD6ACFF, 0xFFFF92DF, 0xFFA4F0FF,
            0xFFFFFFFF,
        ],
    },
    Theme {
        name: "Solarized Dark",
        bg: 0xFF002B36,
        fg: 0xFF839496,
        prompt: 0xFF859900,
        title: 0xFF268BD2,
        dim: 0xFF586E75,
        select_bg: 0xFF073642,
        select_fg: 0xFF93A1A1,
        ansi_colors: [
            0xFF073642, 0xFFDC322F, 0xFF859900, 0xFFB58900, 0xFF268BD2, 0xFFD33682, 0xFF2AA198,
            0xFFEEE8D5,
        ],
        ansi_bright: [
            0xFF586E75, 0xFFCB4B16, 0xFF859900, 0xFFB58900, 0xFF268BD2, 0xFF6C71C4, 0xFF2AA198,
            0xFFFDF6E3,
        ],
    },
    Theme {
        name: "Solarized Light",
        bg: 0xFFFDF6E3,
        fg: 0xFF657B83,
        prompt: 0xFF859900,
        title: 0xFF268BD2,
        dim: 0xFF93A1A1,
        select_bg: 0xFFEEE8D5,
        select_fg: 0xFF073642,
        ansi_colors: [
            0xFF073642, 0xFFDC322F, 0xFF859900, 0xFFB58900, 0xFF268BD2, 0xFFD33682, 0xFF2AA198,
            0xFFEEE8D5,
        ],
        ansi_bright: [
            0xFF586E75, 0xFFCB4B16, 0xFF859900, 0xFFB58900, 0xFF268BD2, 0xFF6C71C4, 0xFF2AA198,
            0xFFFDF6E3,
        ],
    },
    Theme {
        name: "Monokai",
        bg: 0xFF272822,
        fg: 0xFFF8F8F2,
        prompt: 0xFFA6E22E,
        title: 0xFF66D9EF,
        dim: 0xFF75715E,
        select_bg: 0xFF49483E,
        select_fg: 0xFFF8F8F2,
        ansi_colors: [
            0xFF272822, 0xFFF92672, 0xFFA6E22E, 0xFFF4BF75, 0xFF66D9EF, 0xFFAE81FF, 0xFFA1EFE4,
            0xFFF8F8F2,
        ],
        ansi_bright: [
            0xFF75715E, 0xFFF92672, 0xFFA6E22E, 0xFFF4BF75, 0xFF66D9EF, 0xFFAE81FF, 0xFFA1EFE4,
            0xFFF9F8F5,
        ],
    },
    Theme {
        name: "Nord",
        bg: 0xFF2E3440,
        fg: 0xFFD8DEE9,
        prompt: 0xFFA3BE8C,
        title: 0xFF88C0D0,
        dim: 0xFF4C566A,
        select_bg: 0xFF434C5E,
        select_fg: 0xFFECEFF4,
        ansi_colors: [
            0xFF3B4252, 0xFFBF616A, 0xFFA3BE8C, 0xFFEBCB8B, 0xFF81A1C1, 0xFFB48EAD, 0xFF88C0D0,
            0xFFE5E9F0,
        ],
        ansi_bright: [
            0xFF4C566A, 0xFFBF616A, 0xFFA3BE8C, 0xFFEBCB8B, 0xFF81A1C1, 0xFFB48EAD, 0xFF8FBCBB,
            0xFFECEFF4,
        ],
    },
    Theme {
        name: "Gruvbox",
        bg: 0xFF282828,
        fg: 0xFFEBDBB2,
        prompt: 0xFFB8BB26,
        title: 0xFF83A598,
        dim: 0xFF928374,
        select_bg: 0xFF3C3836,
        select_fg: 0xFFFBF1C7,
        ansi_colors: [
            0xFF282828, 0xFFCC241D, 0xFF98971A, 0xFFD79921, 0xFF458588, 0xFFB16286, 0xFF689D6A,
            0xFFA89984,
        ],
        ansi_bright: [
            0xFF928374, 0xFFFB4934, 0xFFB8BB26, 0xFFFABD2F, 0xFF83A598, 0xFFD3869B, 0xFF8EC07C,
            0xFFEBDBB2,
        ],
    },
    Theme {
        name: "One Dark",
        bg: 0xFF282C34,
        fg: 0xFFABB2BF,
        prompt: 0xFF98C379,
        title: 0xFF61AFEF,
        dim: 0xFF5C6370,
        select_bg: 0xFF3E4451,
        select_fg: 0xFFFFFFFF,
        ansi_colors: [
            0xFF282C34, 0xFFE06C75, 0xFF98C379, 0xFFE5C07B, 0xFF61AFEF, 0xFFC678DD, 0xFF56B6C2,
            0xFFABB2BF,
        ],
        ansi_bright: [
            0xFF5C6370, 0xFFE06C75, 0xFF98C379, 0xFFE5C07B, 0xFF61AFEF, 0xFFC678DD, 0xFF56B6C2,
            0xFFFFFFFF,
        ],
    },
];
