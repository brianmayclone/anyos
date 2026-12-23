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
  BOOL _hidden, _autoresizes, _dirty, _needsLayout, _wantsLayer, _translates, _posts, _customBounds; uint32_t _number, _canvas; Surface _surface; // `_number` is the control of the desktop, `_canvas` what the view draws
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
- (void)_place;
- (void)_moveTo:(NSWindow *)w;
- (void)_draw;
- (BOOL)_draws;
@end
@interface NSWindow () {
@public
  NSRect _frame; NSWindowStyleMask _style; NSString *_title; NSView *_content; id _delegate; NSResponder *_first; NSView *_initial, *_tracked; NSInteger _level, _number; NSSize _least, _most; NSColor *_background; CGFloat _alpha;
  BOOL _releases, _visible, _shadow, _moved, _edited, _hides, _opaque, _exists, _resizing, _closing;
}
- (void)_event:(const Event *)e;
- (void)_key:(BOOL)on;
@end
PRIVATE NSMutableDictionary *parts(void); // number -> view, not retained
PRIVATE NSMutableArray *open_windows(void); // all windows, not retained
PRIVATE void redraw_later(void);
PRIVATE void menu_changed(void);
PRIVATE NSEventModifierFlags modifiers(int m);
PRIVATE void control_set(NSView *v, int what, int64_t value);
PRIVATE void control_text(NSView *v, int what, NSString *t);
@interface NSMenu (Nib)
- (BOOL)_isMain;
@end
@interface NSControl () { @public id _target, _value; SEL _action; BOOL _disabled, _continuous; NSFont *_font; NSTextAlignment _alignment; }
- (int)_part; // the control, unless the subclass draws by itself
- (void)_type;
- (void)_show;
- (void)_adopt:(NSCell *)c;
@end
@interface NSControl (MXEBindings)
- (void)_store; // to the values it is bound to
@end
