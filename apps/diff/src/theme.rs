//! Colours of the two columns, and the colour themes.


const BG_ADDED: u32 = 0xFF1E3A1E;

const BG_DELETED: u32 = 0xFF3A1E1E;

const BG_CHANGED: u32 = 0xFF3A3A1E;

const CONN_ADDED: u32 = 0xFF2D6B2D;

const CONN_DELETED: u32 = 0xFF6B2D2D;

const CONN_CHANGED: u32 = 0xFF6B6B2D;

// Brighter versions for the currently active hunk
const BG_ADDED_CUR: u32 = 0xFF2A5A2A;

const BG_DELETED_CUR: u32 = 0xFF5A2A2A;

const BG_CHANGED_CUR: u32 = 0xFF5A5A2A;

const CONN_ADDED_CUR: u32 = 0xFF3D9B3D;

const CONN_DELETED_CUR: u32 = 0xFF9B3D3D;

const CONN_CHANGED_CUR: u32 = 0xFF9B9B3D;

const TEXT_ADDED: u32 = 0xFF90EE90;

const TEXT_DELETED: u32 = 0xFFFF9090;

const TEXT_CHANGED: u32 = 0xFFFFFF90;

const TEXT_CHANGED_HL: u32 = 0xFFFFFFFF; // bright white for differing chars within Changed lines

const LINE_NUM_COLOR: u32 = 0xFF606060;

pub(crate) const NUM_COLS: usize = 5;

#[derive(Clone, Copy)]
pub(crate) struct ColorTheme {
    pub(crate) bg_added: u32,
    pub(crate) bg_deleted: u32,
    pub(crate) bg_changed: u32,
    pub(crate) conn_added: u32,
    pub(crate) conn_deleted: u32,
    pub(crate) conn_changed: u32,
    pub(crate) bg_added_cur: u32,
    pub(crate) bg_deleted_cur: u32,
    pub(crate) bg_changed_cur: u32,
    pub(crate) conn_added_cur: u32,
    pub(crate) conn_deleted_cur: u32,
    pub(crate) conn_changed_cur: u32,
    pub(crate) text_added: u32,
    pub(crate) text_deleted: u32,
    pub(crate) text_changed: u32,
    pub(crate) text_changed_hl: u32,
    pub(crate) line_num_color: u32,
}

pub(crate) const THEME_DARK: ColorTheme = ColorTheme {
    bg_added: BG_ADDED,
    bg_deleted: BG_DELETED,
    bg_changed: BG_CHANGED,
    conn_added: CONN_ADDED,
    conn_deleted: CONN_DELETED,
    conn_changed: CONN_CHANGED,
    bg_added_cur: BG_ADDED_CUR,
    bg_deleted_cur: BG_DELETED_CUR,
    bg_changed_cur: BG_CHANGED_CUR,
    conn_added_cur: CONN_ADDED_CUR,
    conn_deleted_cur: CONN_DELETED_CUR,
    conn_changed_cur: CONN_CHANGED_CUR,
    text_added: TEXT_ADDED,
    text_deleted: TEXT_DELETED,
    text_changed: TEXT_CHANGED,
    text_changed_hl: TEXT_CHANGED_HL,
    line_num_color: LINE_NUM_COLOR,
};

pub(crate) const THEME_LIGHT: ColorTheme = ColorTheme {
    bg_added: 0xFFD4EDDA,
    bg_deleted: 0xFFF8D7DA,
    bg_changed: 0xFFFFF3CD,
    conn_added: 0xFF28A745,
    conn_deleted: 0xFFDC3545,
    conn_changed: 0xFFFFC107,
    bg_added_cur: 0xFFC3E6CB,
    bg_deleted_cur: 0xFFF5C6CB,
    bg_changed_cur: 0xFFFFEEBA,
    conn_added_cur: 0xFF1E7E34,
    conn_deleted_cur: 0xFFC82333,
    conn_changed_cur: 0xFFE0A800,
    text_added: 0xFF155724,
    text_deleted: 0xFF721C24,
    text_changed: 0xFF856404,
    text_changed_hl: 0xFF000000,
    line_num_color: 0xFF999999,
};

pub(crate) const THEME_HIGH_CONTRAST: ColorTheme = ColorTheme {
    bg_added: 0xFF003300,
    bg_deleted: 0xFF330000,
    bg_changed: 0xFF333300,
    conn_added: 0xFF00FF00,
    conn_deleted: 0xFFFF0000,
    conn_changed: 0xFFFFFF00,
    bg_added_cur: 0xFF004400,
    bg_deleted_cur: 0xFF440000,
    bg_changed_cur: 0xFF444400,
    conn_added_cur: 0xFF00FF00,
    conn_deleted_cur: 0xFFFF0000,
    conn_changed_cur: 0xFFFFFF00,
    text_added: 0xFF00FF00,
    text_deleted: 0xFFFF4444,
    text_changed: 0xFFFFFF00,
    text_changed_hl: 0xFFFFFFFF,
    line_num_color: 0xFF888888,
};
