// Cells, and controls that mostly come from interface files.
#import "view.h"
#define KEEP(type, get, set, field) - (type)get { return field; } - (void)set:(type)v { [field autorelease]; field = [v retain]; [self _pass:@#get]; }
#define PLAIN(type, get, set, field) - (type)get { return field; } - (void)set:(type)v { field = v; }

@implementation NSCell { @public NSView *_view; id _value, _object, _formatter; __weak id _target; NSFont *_font; NSMenu *_menu; NSControlStateValue _state; NSTextAlignment _alignment; NSInteger _tag; SEL _action; NSLineBreakMode _break; NSUInteger _size; BOOL _disabled, _editable, _selectable, _bordered, _bezeled, _lit, _text; }
- (id)init { if ((self = [super init])) _alignment = NSTextAlignmentNatural; return self; } - (id)initTextCell:(NSString *)s { if ((self = [self init])) { _value = [s copy]; _text = YES; } return self; } - (id)initImageCell:(id)i { return [self init]; }
- (void)dealloc { [_value release]; [_object release]; [_formatter release]; [_font release]; [_menu release]; [super dealloc]; }
- (id)copyWithZone:(NSZone *)z { NSCell *c = [[[self class] alloc] init]; c->_value = [_value retain]; c->_object = [_object retain]; c->_formatter = [_formatter retain]; c->_font = [_font retain]; c->_menu = [_menu retain]; c->_target = _target; c->_action = _action; c->_state = _state; c->_alignment = _alignment; c->_tag = _tag; c->_disabled = _disabled; c->_editable = _editable; c->_selectable = _selectable; c->_bordered = _bordered; c->_bezeled = _bezeled; c->_break = _break; c->_size = _size; return c; }
- (void)encodeWithCoder:(NSCoder *)c { [c encodeObject:_value forKey:@"NSContents"]; [c encodeObject:_font forKey:@"NSSupport"]; }
- (id)initWithCoder:(NSCoder *)c {
  if (!(self = [super init])) return nil; uint32_t a = (uint32_t)[c decodeIntForKey:@"NSCellFlags"], b = (uint32_t)[c decodeIntForKey:@"NSCellFlags2"]; _state = a >> 31; _disabled = a >> 29 & 1; _editable = a >> 28 & 1; _bordered = a >> 23 & 1; _bezeled = a >> 22 & 1; _selectable = a >> 21 & 1; _alignment = NSTextAlignmentFromCTTextAlignment((CTTextAlignment)(b >> 26 & 7)); _size = [c containsValueForKey:@"NSControlSize"] ? (NSUInteger)[c decodeIntegerForKey:@"NSControlSize"] : b >> 17 & 3;
  _value = [[c decodeObjectForKey:@"NSContents"] retain]; _font = [[c decodeObjectForKey:@"NSSupport"] retain]; if (![_font isKindOfClass:[NSFont class]]) { [_font release]; _font = nil; } _formatter = [[c decodeObjectForKey:@"NSFormatter"] retain]; _object = [[c decodeObjectForKey:@"NSRepresentedObject"] retain]; _menu = [[c decodeObjectForKey:@"NSMenu"] retain]; _tag = [c decodeIntegerForKey:@"NSTag"]; _target = [c decodeObjectForKey:@"NSTarget"]; NSString *s = [c decodeObjectForKey:@"NSAction"]; if (s) _action = NSSelectorFromString(s); return self;
}
// What a program changes in the cell of a control is for the control.
- (void)_pass:(NSString *)k { if ([_view isKindOfClass:[NSControl class]] && [(NSControl *)_view cell] == self) @try { [_view setValue:[self valueForKey:k] forKey:k]; } @catch (NSException *x) { } }
PLAIN(NSView *, controlView, setControlView, _view) KEEP(id, representedObject, setRepresentedObject, _object) KEEP(id, formatter, setFormatter, _formatter) KEEP(NSFont *, font, setFont, _font) KEEP(NSMenu *, menu, setMenu, _menu) PLAIN(NSInteger, tag, setTag, _tag) PLAIN(BOOL, isHighlighted, setHighlighted, _lit)
- (NSAttributedString *)attributedStringValue { return [_value isKindOfClass:[NSAttributedString class]] ? _value : [[[NSAttributedString alloc] initWithString:[self stringValue] attributes:_font ? [NSDictionary dictionaryWithObject:_font forKey:NSFontAttributeName] : nil] autorelease]; } - (void)setAttributedStringValue:(NSAttributedString *)s { [self setObjectValue:s]; }
- (double)doubleValue { id v = [self objectValue]; return [v respondsToSelector:@selector(doubleValue)] ? [v doubleValue] : [[self stringValue] doubleValue]; } - (void)setDoubleValue:(double)d { [self setObjectValue:[NSNumber numberWithDouble:d]]; }
- (float)floatValue { return (float)[self doubleValue]; } - (void)setFloatValue:(float)f { [self setDoubleValue:f]; } - (NSInteger)integerValue { return (NSInteger)[self doubleValue]; } - (void)setIntegerValue:(NSInteger)n { [self setObjectValue:[NSNumber numberWithInteger:n]]; } - (int)intValue { return (int)[self integerValue]; } - (void)setIntValue:(int)n { [self setIntegerValue:n]; }
- (id)objectValue { return _value; } - (void)setObjectValue:(id)v { [_value autorelease]; _value = [v retain]; [self _pass:@"objectValue"]; } - (NSString *)stringValue { return !_value ? @"" : [_value isKindOfClass:[NSString class]] ? _value : [_value description]; } - (void)setStringValue:(NSString *)s { [self setObjectValue:s]; } - (NSString *)title { return [self stringValue]; } - (void)setTitle:(NSString *)s { [_value autorelease]; _value = [s copy]; [self _pass:@"title"]; }
#define PASSED(type, get, set, field, key) - (type)get { return field; } - (void)set:(type)v { field = v; [self _pass:@key]; }
PASSED(NSControlStateValue, state, setState, _state, "state") PASSED(NSTextAlignment, alignment, setAlignment, _alignment, "alignment") PASSED(BOOL, isEditable, setEditable, _editable, "editable") PASSED(BOOL, isSelectable, setSelectable, _selectable, "selectable") PASSED(BOOL, isBordered, setBordered, _bordered, "bordered") PASSED(BOOL, isBezeled, setBezeled, _bezeled, "bezeled")
- (BOOL)isEnabled { return !_disabled; } - (void)setEnabled:(BOOL)y { _disabled = !y; [self _pass:@"enabled"]; } - (id)target { return _target; } - (void)setTarget:(id)t { _target = t; if ([_view isKindOfClass:[NSControl class]]) [(NSControl *)_view setTarget:t]; } - (SEL)action { return _action; } - (void)setAction:(SEL)a { _action = a; if ([_view isKindOfClass:[NSControl class]]) [(NSControl *)_view setAction:a]; }
@end
@implementation NSActionCell
@end
// Whatever else a cell is told, its control knows.
@implementation NSCell (NSLines)
- (NSLineBreakMode)lineBreakMode { return _break; } - (void)setLineBreakMode:(NSLineBreakMode)m { _break = m; [self _pass:@"lineBreakMode"]; }
- (BOOL)wraps { return _break <= NSLineBreakByCharWrapping; } - (void)setWraps:(BOOL)y { [self setLineBreakMode:y ? NSLineBreakByWordWrapping : NSLineBreakByClipping]; }
- (BOOL)isScrollable { return ![self wraps]; } - (void)setScrollable:(BOOL)y { if (y) [self setWraps:NO]; }
- (BOOL)usesSingleLineMode { return NO; } - (void)setUsesSingleLineMode:(BOOL)y { } - (BOOL)truncatesLastVisibleLine { return YES; } - (void)setTruncatesLastVisibleLine:(BOOL)y { }
@end
@implementation NSCell (Forwarding)
- (NSInteger)backgroundStyle { return 0; } - (void)setBackgroundStyle:(NSInteger)b { } - (NSUInteger)controlSize { return _size; } - (void)setControlSize:(NSUInteger)z { _size = z; [self _pass:@"controlSize"]; }
- (id)forwardingTargetForSelector:(SEL)s { return [_view respondsToSelector:s] ? _view : [super forwardingTargetForSelector:s]; }
@end
@implementation NSTextFieldCell { @public NSColor *_colour, *_back; NSString *_hint; BOOL _draws; }
- (id)initWithCoder:(NSCoder *)c { if ((self = [super initWithCoder:c])) { _colour = [[c decodeObjectForKey:@"NSTextColor"] retain]; _back = [[c decodeObjectForKey:@"NSBackgroundColor"] retain]; _hint = [[c decodeObjectForKey:@"NSPlaceholderString"] copy]; _draws = [c decodeBoolForKey:@"NSDrawsBackground"]; } return self; }
- (void)dealloc { [_colour release]; [_back release]; [_hint release]; [super dealloc]; } KEEP(NSColor *, textColor, setTextColor, _colour) KEEP(NSColor *, backgroundColor, setBackgroundColor, _back) KEEP(NSString *, placeholderString, setPlaceholderString, _hint) PLAIN(BOOL, drawsBackground, setDrawsBackground, _draws)
@end
@interface NSSecureTextFieldCell : NSTextFieldCell
@end
@implementation NSSecureTextFieldCell
@end
// The desktop draws the lens on the left and the cross on the right.
@interface NSSearchFieldCell : NSTextFieldCell { NSButtonCell *_lens, *_cross; BOOL _asked; }
@end
@implementation NSSearchFieldCell
- (void)dealloc { [_lens release]; [_cross release]; [super dealloc]; }
- (void)_buttons { if (_asked) return; _asked = YES; _lens = [[NSButtonCell alloc] init]; _cross = [[NSButtonCell alloc] init]; }
- (NSButtonCell *)searchButtonCell { [self _buttons]; return _lens; } - (NSButtonCell *)cancelButtonCell { [self _buttons]; return _cross; }
- (void)setSearchButtonCell:(NSButtonCell *)c { [self _buttons]; [_lens autorelease]; _lens = [c retain]; } - (void)setCancelButtonCell:(NSButtonCell *)c { [self _buttons]; [_cross autorelease]; _cross = [c retain]; }
- (NSRect)searchButtonRectForBounds:(NSRect)r { [self _buttons]; r.size.width = _lens ? 24 : 0; return r; }
- (NSRect)cancelButtonRectForBounds:(NSRect)r { [self _buttons]; CGFloat w = _cross ? 24 : 0; return NSMakeRect(NSMaxX(r) - w, r.origin.y, w, r.size.height); }
- (NSRect)searchTextRectForBounds:(NSRect)r { CGFloat a = [self searchButtonRectForBounds:r].size.width, b = [self cancelButtonRectForBounds:r].size.width; return NSMakeRect(r.origin.x + a, r.origin.y, fmax(0, r.size.width - a - b), r.size.height); }
- (NSArray *)recentSearches { id v = [self controlView]; return [v respondsToSelector:_cmd] ? [v performSelector:_cmd] : [NSArray array]; }
@end
@implementation NSTableHeaderCell
@end
@implementation NSButtonCell { @public NSUInteger _lights, _shows; NSString *_key; int _kind; NSUInteger _bezel; NSImage *_image, *_second; NSCellImagePosition _position; }
- (int)_sort { return _kind; }
static NSImage *image_in(NSCoder *c, NSString *k) { id i = [c decodeObjectForKey:k]; return [i isKindOfClass:[NSImage class]] ? i : nil; }
- (id)initWithCoder:(NSCoder *)c { if ((self = [super initWithCoder:c])) { _key = [[c decodeObjectForKey:@"NSKeyEquivalent"] copy]; _kind = [c decodeIntForKey:@"NSAuxButtonType"]; _bezel = (NSUInteger)[c decodeIntegerForKey:@"NSBezelStyle"]; uint32_t f = (uint32_t)[c decodeIntForKey:@"NSButtonFlags"]; _bordered = f >> 23 & 1; _image = [image_in(c, @"NSNormalImage") retain]; _second = [image_in(c, @"NSAlternateImage") retain];
  BOOL start = f >> 20 & 1; _position = !(f >> 19 & 1) ? _image ? NSImageOnly : NSNoImage : f >> 22 & 1 ? NSImageOverlaps : f >> 21 & 1 ? start ? NSImageLeft : NSImageRight : start ? NSImageBelow : NSImageAbove; } return self; } - (void)dealloc { [_key release]; [_image release]; [_second release]; [super dealloc]; } KEEP(NSString *, keyEquivalent, setKeyEquivalent, _key)
- (NSImage *)image { return _image; } - (void)setImage:(NSImage *)i { [_image autorelease]; _image = [i retain]; }
- (NSImage *)alternateImage { return _second; } - (void)setAlternateImage:(NSImage *)i { [_second autorelease]; _second = [i retain]; }
- (NSUInteger)highlightsBy { return _lights; } - (void)setHighlightsBy:(NSUInteger)m { _lights = m; }
- (NSUInteger)showsStateBy { return _shows; } - (void)setShowsStateBy:(NSUInteger)m { _shows = m; }
// A cell may belong to a button or draw in a table without one.
- (void)setButtonType:(NSButtonType)t { _kind = (int)t; [[self _button] setButtonType:t]; }
- (NSUInteger)bezelStyle { return _bezel; } - (void)setBezelStyle:(NSUInteger)b { _bezel = b; [[self _button] setBezelStyle:b]; }
- (NSCellImagePosition)imagePosition { return _position; } - (void)setImagePosition:(NSCellImagePosition)p { _position = p; [[self _button] setImagePosition:p]; }
@end
@interface NSPopUpButton (Shown)
- (void)_showItem:(NSMenuItem *)i;
@end
@implementation NSPopUpButtonCell { @public NSMenuItem *_chosen, *_shown; BOOL _down, _fixed; NSUInteger _edge; }
// Zero-initialized cells, including those from a nib, open below the button.
- (NSRectEdge)preferredEdge { return _edge ? (NSRectEdge)(_edge - 1) : NSMinYEdge; }
- (void)setPreferredEdge:(NSRectEdge)e { if (e <= NSMaxYEdge) _edge = e + 1; }
- (id)copyWithZone:(NSZone *)zone {
  NSPopUpButtonCell *copy = [super copyWithZone:zone];
  copy.preferredEdge = self.preferredEdge;
  return copy;
}
// A pull-down can show an item that is not in its menu.
- (NSMenuItem *)menuItem { return _shown; } - (void)setMenuItem:(NSMenuItem *)i { [i retain]; [_shown release]; _shown = i; if ([_view isKindOfClass:[NSPopUpButton class]]) [(NSPopUpButton *)_view _showItem:i]; }
- (BOOL)usesItemFromMenu { return !_fixed; } - (void)setUsesItemFromMenu:(BOOL)y { _fixed = !y; } - (void)dealloc { [_shown release]; [super dealloc]; }
- (id)initTextCell:(NSString *)t pullsDown:(BOOL)y { if ((self = [super initTextCell:t])) _down = y; return self; }
- (id)initTextCell:(NSString *)t { return [self initTextCell:t pullsDown:NO]; }
- (BOOL)pullsDown { return _down; } - (void)setPullsDown:(BOOL)y { _down = y; }
- (NSMenuItem *)_pick { return _chosen; } - (void)_setPick:(NSMenuItem *)i { _chosen = i; }
- (id)initWithCoder:(NSCoder *)c { if ((self = [super initWithCoder:c])) _chosen = [c decodeObjectForKey:@"NSMenuItem"], _down = [c decodeBoolForKey:@"NSPullDown"]; return self; }
@end
@interface NSImageCell : NSCell { @public NSInteger _scale, _place, _look; }
@end
@implementation NSImageCell
- (id)initWithCoder:(NSCoder *)c { if ((self = [super initWithCoder:c])) { _scale = [c decodeIntegerForKey:@"NSScale"]; _place = [c decodeIntegerForKey:@"NSAlign"]; _look = [c decodeIntegerForKey:@"NSStyle"]; } return self; }
@end
@implementation NSImageView (NSCells)
+ (Class)cellClass { return [NSImageCell class]; }
- (void)_adopt:(NSCell *)c { [super _adopt:c]; if (![c isKindOfClass:[NSImageCell class]]) return; NSImageCell *i = (NSImageCell *)c; [self setImageScaling:(NSImageScaling)i->_scale]; [self setImageAlignment:(NSImageAlignment)i->_place]; [self setImageFrameStyle:(NSImageFrameStyle)i->_look]; }
@end
@interface NSStepperCell : NSActionCell { @public double _now, _least, _most, _step; }
@end
@implementation NSStepperCell
- (id)initWithCoder:(NSCoder *)c { if ((self = [super initWithCoder:c])) { _now = [c decodeDoubleForKey:@"NSValue"]; _least = [c decodeDoubleForKey:@"NSMinValue"]; _most = [c decodeDoubleForKey:@"NSMaxValue"]; _step = [c decodeDoubleForKey:@"NSIncrement"]; } return self; }
@end
@interface NSSegmentItem : NSObject { @public NSString *_label; NSImage *_image; double _width; NSInteger _tag; BOOL _disabled, _on; }
@end
@implementation NSSegmentItem
- (id)initWithCoder:(NSCoder *)c { if ((self = [super init])) { _label = [[c decodeObjectForKey:@"NSSegmentItemLabel"] copy]; _image = [image_in(c, @"NSSegmentItemImage") retain]; _width = [c decodeDoubleForKey:@"NSSegmentItemWidth"]; _tag = [c decodeIntegerForKey:@"NSSegmentItemTag"]; _disabled = [c decodeBoolForKey:@"NSSegmentItemDisabled"]; _on = [c decodeBoolForKey:@"NSSegmentItemSelected"]; } return self; } - (void)dealloc { [_label release]; [_image release]; [super dealloc]; }
@end
@interface NSSegmentedCell : NSActionCell { @public NSMutableArray *_parts; NSInteger _chosen; }
@end
@implementation NSSegmentedCell
- (void)setToolTip:(NSString *)t forSegment:(NSInteger)i { id v = [self controlView]; if ([v isKindOfClass:[NSSegmentedControl class]]) [v setToolTip:t forSegment:i]; }
- (id)initWithCoder:(NSCoder *)c { if ((self = [super initWithCoder:c])) { _parts = [[c decodeObjectForKey:@"NSSegmentImages"] retain]; _chosen = [c containsValueForKey:@"NSSelectedSegment"] ? [c decodeIntegerForKey:@"NSSelectedSegment"] : -1; } return self; } - (void)dealloc { [_parts release]; [super dealloc]; }
@end

// ---- From a cell to its control

static char cell_key;
// On macOS the value is kept in the cell. Here a cell that was asked for has a copy.
void cell_follows(NSControl *o, id v) {
  NSCell *c = objc_getAssociatedObject(o, &cell_key);
  if (c && c->_value != v) { [c->_value autorelease]; c->_value = [v retain]; }
}
@implementation NSControl (NSCells)
+ (Class)cellClass { return [NSActionCell class]; }
// Holds for this class and those below it that have none of their own.
+ (void)setCellClass:(Class)c { class_replaceMethod(object_getClass(self), @selector(cellClass), imp_implementationWithBlock(^Class(id me) { return c; }), "#@:"); }
- (NSCell *)cell { NSCell *c = objc_getAssociatedObject(self, &cell_key); if (!c) { c = [[[[self class] cellClass] alloc] init]; c->_value = [[self objectValue] retain]; [self setCell:c]; [c release]; } return c; }
- (void)setCell:(NSCell *)c { [c setControlView:self]; objc_setAssociatedObject(self, &cell_key, c, OBJC_ASSOCIATION_RETAIN); }
- (void)_adopt:(NSCell *)c { if (c->_font) [self setFont:c->_font]; [self setAlignment:c->_alignment]; if (c->_disabled) [self setEnabled:NO]; if (c->_action) [self setAction:c->_action]; if (c->_target) [self setTarget:c->_target]; if (c->_value && ![self isKindOfClass:[NSButton class]]) [self setObjectValue:c->_value]; }
- (id)initWithCoder:(NSCoder *)c { if (!(self = [super initWithCoder:c])) return nil; if (![c containsValueForKey:@"NSTag"]) [self setTag:0]; NSCell *k = [c decodeObjectForKey:@"NSCell"]; if ([k isKindOfClass:[NSCell class]]) { [self setControlSize:k->_size]; [self _adopt:k]; [self setCell:k]; } if ([c containsValueForKey:@"NSEnabled"] && ![c decodeBoolForKey:@"NSEnabled"]) [self setEnabled:NO]; NSString *s = [c decodeObjectForKey:@"NSControlAction"]; if ([s isKindOfClass:[NSString class]]) { [self setAction:NSSelectorFromString(s)]; [self setTarget:[c decodeObjectForKey:@"NSControlTarget"]]; } return self; }
@end
@implementation NSTextField (NSCells)
+ (Class)cellClass { return [NSTextFieldCell class]; }
- (void)_adopt:(NSCell *)c { [super _adopt:c]; [self setBordered:c->_bezeled || c->_bordered]; [self setEditable:c->_editable]; [self setSelectable:c->_selectable]; if (![c isKindOfClass:[NSTextFieldCell class]]) return; NSTextFieldCell *t = (NSTextFieldCell *)c; if (t->_hint) [self setPlaceholderString:t->_hint]; [self setDrawsBackground:t->_draws]; if (t->_colour && ![t->_colour isEqual:[NSColor controlTextColor]]) [self setTextColor:t->_colour]; }
@end
@implementation NSButton (NSCells)
+ (Class)cellClass { return [NSButtonCell class]; }
- (void)_adopt:(NSCell *)c { [super _adopt:c]; if (![c isKindOfClass:[NSButtonCell class]]) return; NSButtonCell *b = (NSButtonCell *)c; if (b->_kind >= 0) [self setButtonType:(NSButtonType)b->_kind]; [self setBordered:c->_bordered]; [self setBezelStyle:b->_bezel]; [self _pad:c->_bordered && _frame.size.height == 32 && !b->_image && _frame.size.width > 40]; [self setTitle:[c stringValue]]; if (b->_image) { [self setImagePosition:b->_position]; [self setAlternateImage:b->_second]; [self setImage:b->_image]; } [self setState:c->_state]; if (b->_key) [self setKeyEquivalent:b->_key]; }
@end
@implementation NSPopUpButton (NSCells)
+ (Class)cellClass { return [NSPopUpButtonCell class]; }
- (void)_adopt:(NSCell *)c { if (c->_font) [self setFont:c->_font]; if (c->_disabled) [self setEnabled:NO]; if (c->_action) [self setAction:c->_action]; if (c->_target) [self setTarget:c->_target]; if ([c isKindOfClass:[NSPopUpButtonCell class]]) { [self setPullsDown:((NSPopUpButtonCell *)c)->_down]; [self setBordered:c->_bordered]; [self setBezelStyle:((NSButtonCell *)c)->_bezel]; } if (c->_menu) [self setMenu:c->_menu]; if ([c isKindOfClass:[NSPopUpButtonCell class]] && ((NSPopUpButtonCell *)c)->_chosen) [self selectItem:((NSPopUpButtonCell *)c)->_chosen]; }
@end
@implementation NSSlider (NSCells)
+ (Class)cellClass { return [NSSliderCell class]; }
- (id)initWithCoder:(NSCoder *)c {
  // The cell answers with its own numbers until it belongs to the slider.
  NSSliderCell *k = [c decodeObjectForKey:@"NSCell"]; double a = 0, b = 0, v = 0; if ([k isKindOfClass:[NSSliderCell class]]) { a = [k minValue]; b = [k maxValue]; v = [k doubleValue]; }
  if ((self = [super initWithCoder:c])) { [self setMaxValue:b > a ? b : 1]; [self setMinValue:a]; [self setDoubleValue:v]; } return self;
}
@end
@implementation NSProgressIndicator (NSCells)
- (id)initWithCoder:(NSCoder *)c { if ((self = [super initWithCoder:c])) { uint32_t f = (uint32_t)[c decodeIntForKey:@"NSpiFlags"]; [self setMaxValue:[c containsValueForKey:@"NSMaxValue"] ? [c decodeDoubleForKey:@"NSMaxValue"] : 100]; [self setMinValue:[c decodeDoubleForKey:@"NSMinValue"]]; [self setIndeterminate:f >> 1 & 1]; [self setDisplayedWhenStopped:!(f >> 13 & 1)]; [self setStyle:f >> 12 & 1]; } return self; }
@end

@implementation NSStepper (NSCells)
+ (Class)cellClass { return [NSStepperCell class]; }
@end
@implementation NSStepper { double _least, _most, _step; BOOL _wraps, _repeats; int _seen; }
- (id)initWithFrame:(NSRect)r { if ((self = [super initWithFrame:r])) { _most = 59; _step = 1; _wraps = _repeats = YES; } return self; }
PLAIN(double, minValue, setMinValue, _least) PLAIN(double, maxValue, setMaxValue, _most) PLAIN(double, increment, setIncrement, _step) PLAIN(BOOL, valueWraps, setValueWraps, _wraps) PLAIN(BOOL, autorepeat, setAutorepeat, _repeats)
- (void)_adopt:(NSCell *)c { [super _adopt:c]; if (![c isKindOfClass:[NSStepperCell class]]) return; NSStepperCell *s = (NSStepperCell *)c; _least = s->_least; _most = s->_most; _step = s->_step ? s->_step : 1; [self setDoubleValue:s->_now]; }
- (int)_part { return KIND_STEPPER; } - (void)_show { _seen = _step ? (int)lround(([self doubleValue] - _least) / _step) : 0; control_set(self, SET_STATE, _seen); }
// The desktop counts steps from the least value on, and knows no upper end.
- (void)_used:(const Event *)e text:(NSString *)t { if (e->v[0] != ACTION_CHANGE) return; double v = _least + e->v[1] * _step; if (v > _most) v = _wraps ? _least : _most; [self setDoubleValue:v]; [self sendAction:[self action] to:[self target]]; }
@end
@implementation NSSegmentedControl { NSMutableArray *_parts; NSInteger _chosen; }
- (id)initWithFrame:(NSRect)r { if ((self = [super initWithFrame:r])) { _parts = [[NSMutableArray alloc] init]; _chosen = -1; } return self; } - (void)dealloc { [_parts release]; [super dealloc]; }
- (void)_adopt:(NSCell *)c { [super _adopt:c]; if (![c isKindOfClass:[NSSegmentedCell class]]) return; NSSegmentedCell *s = (NSSegmentedCell *)c; if (s->_parts) [_parts setArray:s->_parts]; _chosen = s->_chosen; }
- (NSInteger)segmentCount { return (NSInteger)[_parts count]; } - (void)setSegmentCount:(NSInteger)n { while ((NSInteger)[_parts count] > MAX(0, n)) [_parts removeLastObject]; while ((NSInteger)[_parts count] < n) [_parts addObject:[[[NSSegmentItem alloc] init] autorelease]]; control_text(self, TEXT_TEXT, [self _startText]); }
- (NSSegmentItem *)_at:(NSInteger)i { return i >= 0 && i < (NSInteger)[_parts count] ? [_parts objectAtIndex:(NSUInteger)i] : nil; }
- (void)setLabel:(NSString *)l forSegment:(NSInteger)i { NSSegmentItem *s = [self _at:i]; if (!s) return; [s->_label autorelease]; s->_label = [l copy]; control_text(self, TEXT_TEXT, [self _startText]); } - (NSString *)labelForSegment:(NSInteger)i { NSSegmentItem *s = [self _at:i]; return s ? s->_label : nil; } - (void)setTag:(NSInteger)t forSegment:(NSInteger)i { NSSegmentItem *s = [self _at:i]; if (s) s->_tag = t; } - (NSInteger)tagForSegment:(NSInteger)i { NSSegmentItem *s = [self _at:i]; return s ? s->_tag : 0; }
- (NSInteger)selectedSegment { return _chosen; } - (void)setSelectedSegment:(NSInteger)i { _chosen = i; [self _show]; } - (BOOL)isSelectedForSegment:(NSInteger)i { return i == _chosen; } - (void)setSelected:(BOOL)y forSegment:(NSInteger)i { if (y) [self setSelectedSegment:i]; else if (i == _chosen) [self setSelectedSegment:-1]; } - (void)setEnabled:(BOOL)y forSegment:(NSInteger)i { NSSegmentItem *s = [self _at:i]; if (s) s->_disabled = !y; } - (NSImage *)imageForSegment:(NSInteger)i { NSSegmentItem *s = [self _at:i]; return s ? s->_image : nil; }
- (void)setImage:(NSImage *)m forSegment:(NSInteger)i { NSSegmentItem *s = [self _at:i]; if (!s) return; [s->_image autorelease]; s->_image = [m retain]; [self _picture:i]; }
- (void)_picture:(NSInteger)i { NSImage *m = [self imageForSegment:i]; control_picture(self, i, 0, [m isTemplate], picture_data(m, NSMakeSize(64, _frame.size.height - 4), nil)); } - (void)_describe { [super _describe]; for (NSInteger i = 0; i < [self segmentCount]; i++) if ([self imageForSegment:i]) [self _picture:i]; }
 - (void)setWidth:(CGFloat)w forSegment:(NSInteger)i { } - (void)setToolTip:(NSString *)t forSegment:(NSInteger)i { } - (NSInteger)segmentStyle { return 0; } - (void)setSegmentStyle:(NSInteger)s { } - (NSInteger)trackingMode { return 0; } - (void)setTrackingMode:(NSInteger)m { }
- (NSSize)intrinsicContentSize { CGFloat w = 0; for (NSSegmentItem *s in _parts) w = fmax(w, fmax([s->_label length] ? [s->_label sizeWithAttributes:[NSDictionary dictionaryWithObject:[self font] forKey:NSFontAttributeName]].width + 24 : 0, s->_image ? [s->_image size].width + 16 : 32)); return NSMakeSize(ceil(w) * [_parts count], 28); }
- (int)_part { return KIND_SEGMENTED; } - (NSString *)_startText { NSMutableArray *a = [NSMutableArray array]; for (NSSegmentItem *s in _parts) [a addObject:s->_label ? s->_label : @""]; return [a componentsJoinedByString:@"|"]; } - (void)_show { if (_chosen >= 0) control_set(self, SET_STATE, _chosen); }
- (void)_used:(const Event *)e text:(NSString *)t { if (e->v[0] == ACTION_CHANGE) { _chosen = e->v[1]; [self sendAction:[self action] to:[self target]]; } }
@end

// ---- Tabs: a bar of the desktop above the view of the chosen one

