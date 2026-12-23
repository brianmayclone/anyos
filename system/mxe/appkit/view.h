// What the files of AppKit know of each other's objects.
#pragma once
#import "kit.h"

@interface NSEvent () {
@public
  NSEventType _type; NSEventModifierFlags _flags; NSTimeInterval _time; NSWindow *_window; NSInteger _number, _clicks, _button, _one, _two; NSPoint _at; CGFloat _dx, _dy; NSString *_text, *_plain; BOOL _again; unsigned short _code; short _subtype; NSView *_view;
}
@end
@interface NSResponder () { @public NSResponder *_next; }
@end
@interface NSView () {
@public
  NSRect _frame, _bounds; NSView *_superview; NSWindow *_window; NSMutableArray *_subviews; NSString *_toolTip, *_identifier; NSInteger _tag; NSAutoresizingMaskOptions _mask; NSView *_nextKey;
  BOOL _hidden, _autoresizes, _dirty, _needsLayout, _wantsLayer, _translates, _posts, _customBounds; uint32_t _number, _canvas; Surface _surface; NSMutableArray *_rules; float _hug[2], _resist[2]; int _index; BOOL _unsettled, _outdated; // `_number` is the control of the desktop, `_canvas` what the view draws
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
- (void)_remake; // another control for the same view
- (void)_place;
- (void)_moveTo:(NSWindow *)w;
- (void)_draw;
- (BOOL)_draws;
- (BOOL)_scrollsItself; // a control that needs no scroll view around it
- (CGFloat)_heightFor:(CGFloat)width; // of the contents, -1 without
- (CGFloat)_baseline:(BOOL)first share:(CGFloat *)k; // the distance from the top is share * height + the result
- (void)_changed; // what decides the places of the views around it
- (void)_settle; // gives all views in this tree their places
- (void)_leave; // rules above it do not know this view any more
@end
@interface NSLayoutConstraint () { @public id _a, _b; NSLayoutAttribute _p, _q; NSLayoutRelation _r; CGFloat _m, _k; NSLayoutPriority _priority; NSString *_name; BOOL _on, _space, _two; NSView *_holder; }
- (void)_between:(id)a and:(id)b;
@end
@interface NSWindow () {
@public
  NSRect _frame; NSWindowStyleMask _style; NSString *_title; NSView *_content; id _delegate; NSResponder *_first; NSView *_initial, *_tracked; NSInteger _level, _number; NSSize _least, _most; NSColor *_background; CGFloat _alpha;
  BOOL _releases, _visible, _shadow, _moved, _edited, _hides, _opaque, _exists, _resizing, _closing, _laying;
  // Above the content: height of all, the view with it, toolbar and accessories.
  NSSize _fitting; CGFloat _top; NSView *_strip; NSToolbar *_toolbar; NSMutableArray *_accessories; NSInteger _barStyle, _titleHidden; NSString *_subtitle, *_saveName; NSUInteger _behavior;
  NSWindow *_sheet, *_parent, *_over; void (^_answer)(NSModalResponse); NSMutableArray *_sheets, *_children, *_inside; NSViewController *_controller;
}
- (void)_event:(const Event *)e;
- (void)_key:(BOOL)on;
- (void)_size:(NSSize)s;
- (void)_bars; // places what is above the content
@end
@interface NSSavePanel ()
- (void)_picked:(NSString *)paths; // separated by 0x1E, empty after "Cancel"
@end
PRIVATE NSMutableDictionary *parts(void); // number -> view, not retained
PRIVATE NSMutableArray *open_windows(void); // all windows, not retained
PRIVATE void redraw_later(void);
PRIVATE BOOL own(NSView *v, SEL s, Class base); // whether a subclass has its own method
PRIVATE void menu_changed(void);
PRIVATE NSEventModifierFlags modifiers(int m);
PRIVATE void control_set(NSView *v, int what, int64_t value);
PRIVATE void control_text(NSView *v, int what, NSString *t);
// A picture for the desktop: its size, then pixels. At most as large as `most`;
// a template takes the colour. For a control, or a segment or cell of it.
PRIVATE NSData *picture_data(NSImage *i, NSSize most, NSColor *tint);
PRIVATE void control_picture(NSView *v, NSInteger column, NSInteger row, BOOL symbol, NSData *picture);
@interface NSMenu (Nib)
- (BOOL)_isMain;
@end
@interface NSControl () { @public id _target, _value; SEL _action; BOOL _disabled, _continuous; NSFont *_font; NSTextAlignment _alignment; }
- (int)_part; // the control, unless the subclass draws by itself
- (void)_type;
- (void)_show;
- (void)_adopt:(NSCell *)c;
@end
@interface NSClipView ()
- (void)_fit;
@end
@interface NSControl (MXEBindings)
- (void)_store; // to the values it is bound to
@end
@interface NSTableView () {
@public
  NSMutableArray *_columns, *_shown; id _source, _watcher; NSMutableIndexSet *_chosen; NSMutableDictionary *_nibs; NSArray *_sorts; NSTableHeaderView *_header; NSView *_corner; NSColor *_back, *_grid; NSString *_saved; SEL _double; CGFloat _height; NSSize _spacing;
  NSMutableDictionary *_pictures; NSImage *_picture; NSColor *_pictureTint; NSSize _pictureSize; // sent ones by row * 256 + column; what the cell just asked for shows
  NSInteger _count, _clickedRow, _clickedColumn, _light, _sizes, _look; NSTableViewColumnAutoresizingStyle _style; NSUInteger _lines; int _order;
  BOOL _stale, _newColumns, _header_used, _many, _emptyAllowed, _reorders, _resizes, _columnsChosen, _types, _stripes, _floats, _saves;
}
- (void)_columnsChanged;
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
