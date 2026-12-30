// What the files of AppKit know of each other's objects.
#pragma once
#import "kit.h"
#import "../quartz/layer.h"

@interface NSEvent () {
@public
  NSEventType _type; NSEventModifierFlags _flags; NSTimeInterval _time; NSWindow *_window; NSInteger _number, _clicks, _button, _one, _two; NSTrackingArea *_area; NSPoint _at; CGFloat _dx, _dy; NSString *_text, *_plain; BOOL _again; unsigned short _code; short _subtype; NSView *_view;
}
- (void)_control;
// Nothing once they are gone.
- (NSView *)_view; - (void)_setWindow:(NSWindow *)w view:(NSView *)v;
+ (NSEvent *)_watched:(NSEvent *)e;
@end
@interface NSResponder () { @public NSResponder *_next; }
@end
@interface NSView () {
@public
  NSRect _frame, _bounds; NSView *_superview; NSWindow *_window; NSMutableArray *_subviews; NSString *_toolTip, *_identifier; NSInteger _tag; NSAutoresizingMaskOptions _mask; NSView *_nextKey;
  BOOL _hidden, _empty, _autoresizes, _dirty, _needsLayout, _wantsLayer, _translates, _posts, _customBounds; uint32_t _number, _canvas; NSRect _strip; Surface _surface; id _drawable; NSMutableArray *_rules; float _hug[2], _resist[2]; int _index; BOOL _unsettled, _outdated, _island; NSMenu *_context; CALayer *_layer; NSViewController *_controller; // `_number` is the control of the desktop, `_canvas` what the view draws, in `_strip` of its frame, counted from the upper left corner
}
// The control of libanyui that shows this view, and the text to begin with.
- (int)_kind;
- (void)_nib:(NSCoder *)c;
- (NSString *)_startText;
// The control exists now: hand over its properties.
- (void)_describe;
- (void)_used:(const Event *)e text:(NSString *)t;
- (void)_realize;
- (void)_forget;
- (void)_gone; // the controls on the desktop are no longer there
- (void)_remake; // another control for the same view
- (void)_place;
- (void)_moveTo:(NSWindow *)w;
// The responder after this view, or after its controller.
- (void)_follow:(NSResponder *)r;
- (void)_draw;
- (void)_needCanvas; // for one that draws with OpenGL
- (void)_drawGL;
- (BOOL)_draws;
- (BOOL)_fillsLayer; // it gives its layer the contents itself
- (BOOL)_scrollsItself; // a control that needs no scroll view around it
- (CGFloat)_heightFor:(CGFloat)width; // of the contents, -1 without
- (CGFloat)_baseline:(BOOL)first share:(CGFloat *)k; // the distance from the top is share * height + the result
- (void)_changed; // what decides the places of the views around it
- (void)_settle; // gives all views in this tree their places
- (void)_offer:(NSArray *)a as:(NSString *)what; // items of a menu button
- (NSRect)_seen; // the frame without the empty edge that some controls have
- (void)_pad:(BOOL)y;
- (BOOL)_slides:(NSRect *)all; // the desktop moves the views inside, which lie in this rectangle
- (void)_scrolled; // another part of a document is visible
- (void)_drawUnseen; // its marked layers, while the window is not on the screen
- (void)_layerSize; // its layer follows the view
- (void)_leave; // rules above it do not know this view any more
@end
@interface NSLayoutConstraint () { @public id _a, _b; NSLayoutAttribute _p, _q; NSLayoutRelation _r; CGFloat _m, _k; NSLayoutPriority _priority; NSString *_name; BOOL _on, _space, _two; NSView *_holder; }
- (void)_between:(id)a and:(id)b;
@end
@interface NSApplication (MainWindow)
- (void)_setMainWindow:(NSWindow *)window;
@end
@interface NSWindow () {
@public
  NSRect _frame, _before; NSWindowStyleMask _style; NSString *_title; NSView *_content; __weak id _delegate; NSResponder *_first; NSView *_initial, *_tracked; BOOL _asked; NSInteger _level, _number; NSSize _least, _most; NSColor *_background; CGFloat _alpha;
  BOOL _releases, _visible, _shadow, _moved, _edited, _hides, _opaque, _exists, _resizing, _closing, _laying, _canHide, _hiddenByApp;
  // Above the content: height of all, the view with it, toolbar and accessories.
  NSSize _tileMin, _tileMax;
  BOOL _hasTileMin, _hasTileMax;
  NSSize _fitting; CGFloat _top; NSView *_strip; NSToolbar *_toolbar; NSMutableArray *_accessories; NSInteger _barStyle, _titleHidden; NSString *_subtitle, *_saveName; NSUInteger _behavior;
  NSWindow *_sheet, *_parent, *_over; void (^_answer)(NSModalResponse); NSMutableArray *_sheets, *_children, *_inside; NSViewController *_controller;
}
- (void)_event:(const Event *)e;
- (void)_key:(BOOL)on makeMain:(BOOL)makeMain;
- (void)_key:(BOOL)on; - (void)_passKey;
- (void)_setHiddenByApp:(BOOL)hidden;
- (void)_size:(NSSize)s;
- (void)_bars; // places what is above the content
@end
@interface MXEPrintDialog : NSPanel // like a file dialog, a window that only the desktop has
- (void)_printed:(NSString *)paper event:(const Event *)e;
- (id)initWithInfo:(NSPrintInfo *)i setup:(BOOL)y title:(NSString *)t; - (BOOL)_run; - (void)_runFor:(NSWindow *)w then:(void (^)(BOOL))f;
@end
@interface NSPrintInfo ()
- (void)_paper:(NSSize)s wide:(BOOL)w;
@end
@interface NSSavePanel ()
- (void)_picked:(NSString *)paths; // separated by 0x1E, empty after "Cancel"
@end
PRIVATE NSMutableDictionary *parts(void); // number -> view, not retained
PRIVATE NSMutableArray *open_windows(void); // all windows, not retained
PRIVATE void redraw_later(void);
PRIVATE void cell_follows(NSControl *o, id value);
PRIVATE void control_paint(NSRect r, int kind, int value, int look, uint32_t color, BOOL upright); // into the current context
PRIVATE NSAttributedString *with_defaults(NSAttributedString *s, NSDictionary *style);
@interface NSButton (Titled) - (NSAttributedString *)_ownTitle; @end // nil without a look of its own
PRIVATE NSColor *colour_of(id text); // nil for the usual one
@interface NSCell (Parts)
- (nullable NSControl *)_owner; - (int)_look; - (int)_sort; - (BOOL)_edged; - (nullable NSButton *)_button;
@end
@interface NSButton (Parts)
- (BOOL)_stays;
@end
PRIVATE BOOL own(NSView *v, SEL s, Class base); // whether a subclass has its own method
PRIVATE void menu_changed(void);
PRIVATE extern int nibs_loading;  // interface files that are being read
PRIVATE void popups_follow(void); // after changes of their menus
PRIVATE NSEventModifierFlags modifiers(int m);
PRIVATE void control_set(NSView *v, int what, int64_t value);
PRIVATE void control_text(NSView *v, int what, NSString *t);
// A picture for the desktop: its size, then pixels. At most as large as `most`;
// a template takes the colour. For a control, or a segment or cell of it.
PRIVATE void row_mark(NSTableRowView *v, int how); // where a drop goes: 1 on it, 2 above, 3 below, 0 not here
PRIVATE NSData *picture_data(NSImage *i, NSSize most, NSColor *tint);
PRIVATE void control_picture(NSView *v, NSInteger column, NSInteger row, BOOL symbol, NSData *picture);
@interface NSMenu (Nib)
- (BOOL)_isMain;
@end
@interface NSControl () { @public __weak id _target; id _value; SEL _action; BOOL _disabled, _continuous, _refuses; NSFont *_font; NSFormatter *_formatter; NSTextAlignment _alignment; NSUInteger _size; }
- (CGFloat)_tall; // the height for the size of the control
- (int)_part; // the control, unless the subclass draws by itself
- (void)_type;
- (void)_show;
- (void)_adopt:(NSCell *)c;
@end
@interface NSButton () { @public BOOL _padded; NSString *_title, *_other, *_key; NSEventModifierFlags _keyMask; NSControlStateValue _state; NSButtonType _type; BOOL _mixed, _plain; NSUInteger _bezel; NSImage *_image, *_second; NSCellImagePosition _position; NSColor *_tint; int _made; }
@end
@interface NSClipView ()
- (void)_fit;
@end
@interface NSControl (MXEBindings)
- (void)_store; // to the values it is bound to
@end
@interface NSTableView () {
@public
  NSMutableArray *_columns, *_shown; __weak id _source, _watcher; NSMutableIndexSet *_chosen; NSMutableDictionary *_nibs; NSArray *_sorts; NSTableHeaderView *_header; NSView *_corner; NSColor *_back, *_grid; NSString *_saved; SEL _double; CGFloat _height; NSSize _spacing;
  NSMutableDictionary *_pictures; NSImage *_picture; NSColor *_pictureTint; NSSize _pictureSize; // sent ones by row * 256 + column; what the cell just asked for shows
  NSInteger _count, _clickedRow, _clickedColumn, _light, _sizes, _look; NSTableViewColumnAutoresizingStyle _style; NSUInteger _lines; int _order;
  BOOL _own; NSMutableDictionary *_rowViews, *_spare; NSMutableData *_tops; NSInteger _anchor, _pressed; NSPoint _press; BOOL _late; // rows made of views, see rows.m
  BOOL _stale, _newColumns, _header_used, _many, _emptyAllowed, _reorders, _resizes, _columnsChosen, _types, _stripes, _floats, _saves, _typing, _fresh;
}
- (void)_columnsChanged;
- (BOOL)_gives; // rows can be dragged
- (BOOL)_drag:(NSInteger)r;
- (NSArray *)_visible;
- (id)_valueOf:(NSTableColumn *)c row:(NSInteger)r;
- (NSView *)_viewOf:(NSTableColumn *)c row:(NSInteger)r;
- (void)_choose:(NSIndexSet *)s;
- (BOOL)_may:(NSInteger)r;
- (void)_mark:(NSView *)v column:(NSInteger)c row:(NSInteger)r;
- (int)_pitch;
- (NSInteger)_rows;
- (void)_send;
- (void)_sendTree;
- (void)_sendChosen;
- (void)_told;
- (void)_sorted:(NSArray *)old;
- (void)_toggle:(NSInteger)r;
- (BOOL)_edits:(NSTableColumn *)c;
@end
void popup_menu(NSMenu *m, int skip, NSWindow *w, int x, int y); // from the upper left corner of the window without its title, negative: at the pointer
void popup_below(NSMenu *m, int skip, NSWindow *w, NSPoint p); // in coordinates of the window
void popup_wait(NSMenu *m, NSWindow *w, NSPoint p); // the same, and returns when the menu is gone
@interface NSTableView (Rows)
- (void)_decide; // grid or views
- (void)_fill;
- (void)_dropRows;
- (NSView *)_spareView:(NSString *)i;
- (CGFloat)_edge:(NSInteger)r; // where a row begins
- (NSInteger)_rowAt:(CGFloat)y;
- (void)_showChosen;
- (CGFloat)_heightOf:(NSInteger)r;
- (BOOL)_grouped:(NSInteger)r;
- (CGFloat)_indent:(NSInteger)r;
- (int)_triangleOf:(NSInteger)r; // 0 none, 1 closed, 2 open
- (NSTableRowView *)_rowViewFor:(NSInteger)r;
- (NSView *)_cell:(NSInteger)c row:(NSInteger)r;
@end

// Before and after the views of a tree come into sight or leave it (viewcontroller.m).
void controllers_will_show(NSView *v, BOOL y);
void controllers_did_show(NSView *v, BOOL y);
void tell_desktop_look(void);
NSData *asset_catalog(NSBundle *b); // `Assets.car`, empty if there is none
void draw_view(NSView *view, NSRect rect);
NSView *used_title_bar(NSWindow *w); // nil and hidden unless a program put a view into it
NSView *frame_of_content(NSView *v); // what lies around the content of a window, nil for other views
@interface NSWindow (MXEGestures) - (void)_gestures:(NSEvent *)e; @end
