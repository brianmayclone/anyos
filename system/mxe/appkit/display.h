// The connection to the desktop. `bin/mxe/src/desktop.rs` is the other side.
// Coordinates here begin at the upper left corner, in points.
#pragma once
#include <CoreFoundation/CoreFoundation.h>
#include <stdbool.h>
#include <stdint.h>

enum { EVENT_HELLO = 1, EVENT_MOUSE, EVENT_SCROLL, EVENT_KEY, EVENT_RESIZED, EVENT_CLOSE, EVENT_FOCUS, EVENT_MENU, EVENT_SHOWN, EVENT_CLIPBOARD, EVENT_CONTROL, EVENT_PICKED, EVENT_LAYOUT, EVENT_ELSEWHERE, EVENT_DRAG, EVENT_PRINTED, EVENT_OPEN };
enum { MESSAGE_CREATE = 1, MESSAGE_DESTROY, MESSAGE_TITLE, MESSAGE_BUFFER, MESSAGE_FRAME, MESSAGE_SIZE, MESSAGE_MOVE, MESSAGE_VISIBLE, MESSAGE_MENU, MESSAGE_CLIPBOARD, MESSAGE_LIMITS, MESSAGE_ADD, MESSAGE_REMOVE, MESSAGE_PLACE, MESSAGE_SET, MESSAGE_TEXT, MESSAGE_MODAL, MESSAGE_PICTURE, MESSAGE_PICK, MESSAGE_OPEN, MESSAGE_NOTE };
enum { MESSAGE_DRAW = 23, MESSAGE_DROPS, MESSAGE_ACCEPT, MESSAGE_DRAG, MESSAGE_PRINT, MESSAGE_SPOOL, MESSAGE_RECORD, MESSAGE_SECRET, MESSAGE_APPEARANCE };
enum { LOOK_PRESSED = 1, LOOK_DISABLED = 2, LOOK_FOCUSED = 4, LOOK_HOVERED = 8 };
enum { OPEN_PAGE = 1, OPEN_FILE, OPEN_FOLDER };
enum { PICK_FILES = 1, PICK_FOLDERS = 2, PICK_MANY = 4, PICK_SAVE = 8, PICK_HIDDEN = 16, PICK_PACKAGES = 32 };
enum { PANE_BORDERLESS = 1, PANE_FIXED = 2, PANE_ON_TOP = 4, PANE_NO_CLOSE = 8, PANE_NO_MINIMIZE = 0x10, PANE_NO_MAXIMIZE = 0x20, PANE_SHADOW = 0x40, PANE_CLEAR = 0x800, PANE_NO_ACTIVATE = 0x1000, PANE_NO_FOCUS = 0x4000, PANE_HELPER = 0x8000 };
// Controls of libanyui, their numbers there.
enum { KIND_VIEW = 1, KIND_LABEL, KIND_BUTTON, KIND_TEXTFIELD, KIND_TOGGLE, KIND_CHECKBOX, KIND_SLIDER, KIND_RADIO, KIND_PROGRESS, KIND_STEPPER, KIND_SEGMENTED, KIND_SCROLL = 13, KIND_TABS = 16, KIND_GROUP = 19, KIND_DIVIDER = 21, KIND_COLOR = 27, KIND_SEARCH, KIND_TEXTAREA, KIND_CANVAS = 36, KIND_GRID = 38, KIND_DROPDOWN = 42, KIND_DATE = 46, KIND_SPINNER = 44, KIND_COMBO = 48, KIND_ICON_BUTTON = 30 };
enum { SET_STATE = 1, SET_ENABLED, SET_VISIBLE, SET_COLOR, SET_TEXT_COLOR, SET_FONT_SIZE, SET_FOCUS, SET_READ_ONLY, SET_PASSWORD, SET_ALIGNMENT, SET_FRONT, SET_SELECTION, SET_FONT, SET_ROW_HEIGHT, SET_HEADER_HEIGHT, SET_MULTIPLE, SET_EDITABLE, SET_SHOW_ROW, SET_FLAT, SET_SCROLL_X, SET_SCROLL_Y, SET_EDIT_CELL };
enum { TEXT_TEXT = 1, TEXT_PLACEHOLDER, TEXT_ITEMS, TEXT_TOOLTIP, TEXT_COLUMNS, TEXT_TREE, TEXT_ROWS, TEXT_SELECTED };
enum { ACTION_CLICK = 1, ACTION_CHANGE, ACTION_SUBMIT, ACTION_FOCUS, ACTION_BLUR, ACTION_CONTEXT };
typedef struct { int32_t kind; uint32_t window; int32_t v[6]; } Event; // the last value is the length of a text that follows
// The keyboard layout: characters by the key numbers of macOS, plain, with Shift,
// with Option and with both. HIToolbox shows them to programs.
typedef struct { uint32_t number; uint16_t layer[4][128]; } Keys;
extern Keys MXEKeys;
typedef struct { bool online, dark, microphone; int scale, width, height, x, y, w, h; } Screen; // scale in percent, x to h: the part for windows
typedef struct { uint32_t *pixels; int width, height; size_t size; } Surface;

// Connects once. Without a desktop, windows exist only in memory.
extern Screen display;
void display_look(int wish); // 0 like the desktop, 1 dark, 2 light
bool display_open(void (*handler)(const Event *, const char *text));
int display_descriptor(void);
// Handles what has arrived. False after the desktop has gone.
bool display_read(void);
void display_send(uint32_t kind, uint32_t window, const void *data, size_t n);
void display_words(uint32_t kind, uint32_t window, int count, ...);
void display_create(uint32_t window, int x, int y, int w, int h, uint32_t flags, const char *title);
void display_add(uint32_t control, uint32_t parent, int kind, int x, int y, int w, int h, const char *text);
void display_text(uint32_t control, int what, const char *text);
// Memory that a canvas shows, in pixels. Replaces the former one.
bool surface_resize(Surface *s, uint32_t window, int width, int height);
void surface_free(Surface *s);
// Hands a PDF file to the printer.
bool display_print(const void *data, size_t n, int copies);
// A picture of a control of libanyui, colours multiplied by alpha. The caller frees it.
uint32_t *display_picture(int kind, int value, int look, uint32_t color, int w, int h, int width, int height, const char *text);
