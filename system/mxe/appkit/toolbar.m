// The part of a window above its content: what a program puts into the title
// bar, toolbar and accessory views. They
// lie in one view of their own, the controls in it are ordinary ones.
#import "view.h"

NAMED(NSToolbarSpaceItemIdentifier, "NSToolbarSpaceItem") NAMED(NSToolbarFlexibleSpaceItemIdentifier, "NSToolbarFlexibleSpaceItem") NAMED(NSToolbarSeparatorItemIdentifier, "NSToolbarSeparatorItem") NAMED(NSToolbarShowColorsItemIdentifier, "NSToolbarShowColorsItem") NAMED(NSToolbarShowFontsItemIdentifier, "NSToolbarShowFontsItem") NAMED(NSToolbarPrintItemIdentifier, "NSToolbarPrintItem") NAMED(NSToolbarCustomizeToolbarItemIdentifier, "NSToolbarCustomizeToolbarItem")
NAMED(NSToolbarWillAddItemNotification, "NSToolbarWillAddItemNotification") NAMED(NSToolbarDidRemoveItemNotification, "NSToolbarDidRemoveItemNotification")
#define ROW 40 // height of a toolbar
#define TITLE 28 // height of a title bar
#define VALUE(type, get, set, field) - (type)get { return field; } - (void)set:(type)v { field = v; }
#define COPIED(type, get, set, field) - (type)get { return field; } - (void)set:(type)v { if (v != field) { [field autorelease]; field = [v copy]; } [self _changed]; }

@interface NSToolbarItem () { @public NSString *_name, *_label, *_palette, *_title, *_tip; NSToolbar *_toolbar; __weak id _target; SEL _action; NSImage *_image; NSView *_view, *_shown; NSButton *_button; NSMenuItem *_menu; NSInteger _tag, _priority; NSSize _least, _most; BOOL _disabled, _border, _leads, _manual;  NSSet *_possible; }
- (NSView *)_control; - (NSSize)_size; - (void)_changed;
@end
@interface NSToolbar () { @public NSString *_name, *_chosen, *_centre; NSMutableArray *_items; __weak id _delegate; NSWindow *_window; BOOL _hidden, _filled, _custom, _saves, _line, _extends; NSToolbarDisplayMode _mode; NSToolbarSizeMode _size;
@private
  BOOL _customOnDrag;
  NSInteger _firstMoveable;
}
- (void)_fill; - (void)_changed;
@end

@implementation NSToolbarItem
- (id)init { return [self initWithItemIdentifier:@""]; }
- (id)initWithItemIdentifier:(NSString *)i { if ((self = [super init])) { _name = [i copy]; _label = _palette = _title = @""; } return self; }
- (void)dealloc { [_button setTarget:nil]; [_name release]; [_possible release]; [_label release]; [_palette release]; [_title release]; [_tip release]; [_image release]; [_view release]; [_button release]; [_menu release]; [super dealloc]; }
- (id)copyWithZone:(NSZone *)z { NSToolbarItem *i = [[[self class] alloc] initWithItemIdentifier:_name]; i->_label = [_label copy]; i->_palette = [_palette copy]; i->_title = [_title copy]; i->_tip = [_tip copy]; i->_target = _target; i->_action = _action; i->_image = [_image retain]; i->_tag = _tag; i->_disabled = _disabled; i->_border = _border; i->_manual = _manual; i->_least = _least; i->_most = _most; return i; }
- (void)_changed { [_toolbar _changed]; }
- (NSString *)itemIdentifier { return _name; } - (NSToolbar *)toolbar { return _toolbar; } - (BOOL)allowsDuplicatesInToolbar { return NO; }
COPIED(NSSet *, possibleLabels, setPossibleLabels, _possible) COPIED(NSString *, label, setLabel, _label) COPIED(NSString *, paletteLabel, setPaletteLabel, _palette) COPIED(NSString *, title, setTitle, _title)
- (NSString *)toolTip { return _tip; } - (void)setToolTip:(NSString *)t { [_tip autorelease]; _tip = [t copy]; [_button setToolTip:_tip ? _tip : _label]; [_view setToolTip:t]; }
// An item with a control of the program passes these on to it.
- (NSControl *)_inner { return [_view isKindOfClass:[NSControl class]] ? (NSControl *)_view : nil; }
- (id)target { return [self _inner] ? [[self _inner] target] : _target; } - (void)setTarget:(id)t { _target = t; [[self _inner] setTarget:t]; } - (SEL)action { return [self _inner] ? [[self _inner] action] : _action; } - (void)setAction:(SEL)a { _action = a; [[self _inner] setAction:a]; }
 VALUE(NSInteger, visibilityPriority, setVisibilityPriority, _priority) VALUE(BOOL, isNavigational, setNavigational, _leads)
- (NSInteger)tag { return _tag; } - (void)setTag:(NSInteger)t { _tag = t; [_button setTag:t]; }
- (BOOL)autovalidates { return !_manual; } - (void)setAutovalidates:(BOOL)y { _manual = !y; }
- (BOOL)isBordered { return _border; } - (void)setBordered:(BOOL)y { _border = y; [_button setBordered:y]; }
- (NSSize)minSize { return _least; } - (void)setMinSize:(NSSize)s { _least = s; [self _changed]; } - (NSSize)maxSize { return _most; } - (void)setMaxSize:(NSSize)s { _most = s; [self _changed]; }
- (NSMenuItem *)menuFormRepresentation { return _menu; } - (void)setMenuFormRepresentation:(NSMenuItem *)m { [m retain]; [_menu release]; _menu = m; }
- (NSImage *)image { return _image; } - (void)setImage:(NSImage *)i { [i retain]; [_image release]; _image = i; [_button setImage:i]; if ([[self _inner] respondsToSelector:@selector(setImage:)]) [(NSButton *)[self _inner] setImage:i]; [self _changed]; }
- (NSView *)view { return _view; } - (void)setView:(NSView *)v { if (v == _view) return; [_view removeFromSuperview]; [v retain]; [_view release]; _view = v; if (_tip) [v setToolTip:_tip]; [self _changed]; }
// Only a change is passed on: this is asked for after every event.
- (BOOL)isEnabled { return !_disabled; } - (void)setEnabled:(BOOL)y { if (_disabled == !y) return; _disabled = !y; [_button setEnabled:y]; if ([_view isKindOfClass:[NSControl class]]) [(NSControl *)_view setEnabled:y]; }
- (void)validate {
  if (_view || !_action) return; id t = [NSApp targetForAction:_action to:_target from:self]; if (![t respondsToSelector:_action]) { [self setEnabled:NO]; return; }
  [self setEnabled:[t respondsToSelector:@selector(validateToolbarItem:)] ? [t validateToolbarItem:self] : [t respondsToSelector:@selector(validateUserInterfaceItem:)] ? [t validateUserInterfaceItem:(id)self] : YES];
}
- (void)_pressed:(id)s { if (_action) [NSApp sendAction:_action to:_target from:self]; }
- (NSView *)_control {
  if (_view) return _view; if ([_name isEqual:NSToolbarSpaceItemIdentifier] || [_name isEqual:NSToolbarFlexibleSpaceItemIdentifier]) return nil; NSToolbarDisplayMode m = _toolbar ? _toolbar->_mode : 0; BOOL text = !_image || m == NSToolbarDisplayModeLabelOnly; NSString *t = [_title length] ? _title : _label;
  // A picture alone, with its name under the pointer. Both would not fit into one row.
  if (!_button) { _button = [[NSButton buttonWithTitle:@"" target:self action:@selector(_pressed:)] retain]; [_button setTag:_tag]; [_button setEnabled:!_disabled]; } [_button setTitle:t]; [_button setImage:text ? nil : _image]; [_button setImagePosition:text ? NSNoImage : NSImageOnly]; [_button setBordered:text || _border]; [_button setToolTip:_tip ? _tip : _label]; return _button;
}
- (NSSize)_size {
  NSView *v = [self _control]; if (!v) return NSMakeSize([_name isEqual:NSToolbarSpaceItemIdentifier] ? 16 : 0, 0); if (v == _button) { NSSize s = [_button intrinsicContentSize]; return NSMakeSize(fmax(32, s.width), 28); }
  NSSize s = [v fittingSize], f = [v frame].size; if (s.width < 1) s.width = f.width; if (s.height < 1) s.height = f.height; s.width = fmax(s.width, _least.width); s.height = fmax(s.height, _least.height); if (_most.width > 0) s.width = fmin(s.width, fmax(_most.width, _least.width)); return NSMakeSize(fmax(8, s.width), fmin(ROW - 6, fmax(8, s.height)));
}
@end
@interface MXEGroupView : NSView
@end
@implementation MXEGroupView
@end
@implementation NSToolbarItemGroup { NSArray *_parts; MXEGroupView *_box; NSInteger _index; }
- (void)dealloc { [_parts release]; [_box release]; [super dealloc]; }
- (id)initWithItemIdentifier:(NSString *)i { if ((self = [super initWithItemIdentifier:i])) _index = -1; return self; }
- (NSArray *)subitems { return _parts ? _parts : [NSArray array]; } - (void)setSubitems:(NSArray *)a { [_parts autorelease]; _parts = [a copy]; [_box removeFromSuperview]; [_box release]; _box = nil; [self _changed]; }
VALUE(NSInteger, selectedIndex, setSelectedIndex, _index)
- (void)validate { [super validate]; for (NSToolbarItem *i in _parts) if (!i->_manual) [i validate]; }
- (NSView *)_control {
  if (_view) return _view; if (!_box) _box = [[MXEGroupView alloc] initWithFrame:NSZeroRect]; CGFloat x = 0; for (NSToolbarItem *i in _parts) { i->_toolbar = _toolbar; NSView *v = [i _control]; if (!v) continue; NSSize s = [i _size]; if ([v superview] != _box) [_box addSubview:v]; [v setFrame:NSMakeRect(x, 0, s.width, 28)]; x += s.width + 2; } [_box setFrameSize:NSMakeSize(fmax(8, x - 2), 28)]; return _box;
}
- (NSSize)_size { return _view ? [super _size] : [[self _control] frame].size; }
@end

@implementation NSToolbar
- (id)init { return [self initWithIdentifier:@""]; }
- (id)initWithIdentifier:(NSString *)i { if ((self = [super init])) { _name = [i copy]; _items = [[NSMutableArray alloc] init]; _line = YES; } return self; }
- (void)dealloc { for (NSToolbarItem *i in _items) i->_toolbar = nil; [_items release]; [_name release]; [_chosen release]; [_centre release]; [super dealloc]; }
- (NSString *)identifier { return _name; } VALUE(BOOL, allowsUserCustomization, setAllowsUserCustomization, _custom) VALUE(BOOL, autosavesConfiguration, setAutosavesConfiguration, _saves) VALUE(BOOL, allowsExtensionItems, setAllowsExtensionItems, _extends)
// Older preference windows configure this independently of permission
// to customize the toolbar. No customization palette is presented yet.
VALUE(BOOL, _customizesAlwaysOnClickAndDrag, _setCustomizesAlwaysOnClickAndDrag, _customOnDrag)
VALUE(NSInteger, _firstMoveableItemIndex, _setFirstMoveableItemIndex, _firstMoveable)
- (BOOL)customizationPaletteIsRunning { return NO; } - (void)runCustomizationPalette:(id)s { } - (void)_changed { [_window _bars]; }
- (BOOL)showsBaselineSeparator { return _line; } - (void)setShowsBaselineSeparator:(BOOL)y { _line = y; } COPIED(NSString *, centeredItemIdentifier, setCenteredItemIdentifier, _centre)
- (NSToolbarDisplayMode)displayMode { return _mode; } - (void)setDisplayMode:(NSToolbarDisplayMode)m { _mode = m; [self _changed]; } - (NSToolbarSizeMode)sizeMode { return _size; } - (void)setSizeMode:(NSToolbarSizeMode)s { _size = s; }
- (BOOL)isVisible { return !_hidden; } - (void)setVisible:(BOOL)y { if (_hidden == !y) return; _hidden = !y; [self _changed]; }
- (NSString *)selectedItemIdentifier { return _chosen; } - (void)setSelectedItemIdentifier:(NSString *)s { [_chosen autorelease]; _chosen = [s copy]; for (NSToolbarItem *i in _items) if (i->_button) [i->_button setContentTintColor:[i->_name isEqual:s] ? [NSColor controlAccentColor] : nil]; }
- (id)delegate { return _delegate; } - (void)setDelegate:(id)d { NSNotificationCenter *c = [NSNotificationCenter defaultCenter]; NSString *n[] = {NSToolbarWillAddItemNotification, NSToolbarDidRemoveItemNotification}; SEL s[] = {@selector(toolbarWillAddItem:), @selector(toolbarDidRemoveItem:)}; for (int i = 0; i < 2; i++) { if (_delegate) [c removeObserver:_delegate name:n[i] object:self]; if ([d respondsToSelector:s[i]]) [c addObserver:d selector:s[i] name:n[i] object:self]; } _delegate = d; if (_window) { [self _fill]; [self _changed]; } }
- (NSArray *)items { [self _fill]; return [[_items copy] autorelease]; } - (NSArray *)visibleItems { NSMutableArray *a = [NSMutableArray array]; if (!_hidden) for (NSToolbarItem *i in _items) if (![[i _control] isHidden]) [a addObject:i]; return a; }
- (void)_insert:(NSString *)n at:(NSUInteger)k {
  NSToolbarItem *i = nil; if ([n hasPrefix:@"NSToolbar"]) i = [[[NSToolbarItem alloc] initWithItemIdentifier:n] autorelease]; else if ([_delegate respondsToSelector:@selector(toolbar:itemForItemIdentifier:willBeInsertedIntoToolbar:)]) i = [_delegate toolbar:self itemForItemIdentifier:n willBeInsertedIntoToolbar:YES]; if (!i) return;
  [[NSNotificationCenter defaultCenter] postNotificationName:NSToolbarWillAddItemNotification object:self userInfo:[NSDictionary dictionaryWithObject:i forKey:@"item"]]; i->_toolbar = self; [_items insertObject:i atIndex:MIN(k, [_items count])];
}
- (void)_fill { if (_filled || !_delegate) return; _filled = YES; if ([_delegate respondsToSelector:@selector(toolbarDefaultItemIdentifiers:)]) for (NSString *n in [_delegate toolbarDefaultItemIdentifiers:self]) [self _insert:n at:[_items count]]; }
- (void)insertItemWithItemIdentifier:(NSString *)i atIndex:(NSInteger)n { [self _fill]; [self _insert:i at:(NSUInteger)MAX(0, n)]; [self _changed]; }
- (void)removeItemAtIndex:(NSInteger)n { [self _fill]; if (n < 0 || (NSUInteger)n >= [_items count]) return; NSToolbarItem *i = [[_items objectAtIndex:(NSUInteger)n] retain]; [[i _control] removeFromSuperview]; i->_toolbar = nil; [_items removeObjectAtIndex:(NSUInteger)n]; [[NSNotificationCenter defaultCenter] postNotificationName:NSToolbarDidRemoveItemNotification object:self userInfo:[NSDictionary dictionaryWithObject:i forKey:@"item"]]; [i release]; [self _changed]; }
- (void)validateVisibleItems { for (NSToolbarItem *i in [[_items copy] autorelease]) if (!i->_manual) [i validate]; }
// Items beside each other; what is left of the width goes to the flexible spaces.
- (void)_layIn:(NSView *)box width:(CGFloat)w at:(CGFloat)y {
  [self _fill]; NSUInteger n = [_items count], flexible = 0; if (!n) return; CGFloat used = 16, gap = 6; NSSize *s = calloc(n, sizeof *s); BOOL *on = calloc(n, sizeof *on); NSUInteger k = 0;
  for (NSToolbarItem *i in _items) { s[k] = [i _size]; on[k] = YES; used += s[k].width + (k ? gap : 0); flexible += [i->_name isEqual:NSToolbarFlexibleSpaceItemIdentifier]; k++; }
  // Too narrow: the last ones with the lowest priority go first.
  while (used > w) { NSInteger out = -1; for (k = 0; k < n; k++) { NSToolbarItem *i = [_items objectAtIndex:k]; if (on[k] && s[k].width > 0 && (out < 0 || i->_priority <= ((NSToolbarItem *)[_items objectAtIndex:(NSUInteger)out])->_priority)) out = (NSInteger)k; } if (out < 0) break; on[out] = NO; used -= s[out].width + gap; }
  CGFloat x = 8, extra = flexible ? fmax(0, w - used) / flexible : 0; k = 0; for (NSToolbarItem *i in _items) { NSView *v = [i _control]; if (v) { if ([v superview] != box) [box addSubview:v]; [v setHidden:!on[k]]; [v setFrame:NSMakeRect(round(x), round(y + (ROW - s[k].height) / 2), s[k].width, s[k].height)]; } else if ([i->_name isEqual:NSToolbarFlexibleSpaceItemIdentifier]) x += extra; if (on[k]) x += s[k].width + gap; k++; }
  free(s); free(on);
}
@end

@implementation NSTitlebarAccessoryViewController { NSLayoutAttribute _where; CGFloat _full; BOOL _off, _adjusts; }
- (id)init { if ((self = [super init])) { _where = NSLayoutAttributeBottom; _adjusts = YES; } return self; }
VALUE(NSLayoutAttribute, layoutAttribute, setLayoutAttribute, _where) VALUE(CGFloat, fullScreenMinHeight, setFullScreenMinHeight, _full) VALUE(BOOL, automaticallyAdjustsSize, setAutomaticallyAdjustsSize, _adjusts)
- (BOOL)isHidden { return _off; } - (void)setHidden:(BOOL)y { if (_off == y) return; _off = y; [[self view] setHidden:y]; [[[self view] window] _bars]; }
- (void)removeFromParentViewController {
  NSWindow *w = [[self view] window]; NSUInteger i = [[w titlebarAccessoryViewControllers] indexOfObjectIdenticalTo:self];
  if (w && i != NSNotFound) [w removeTitlebarAccessoryViewControllerAtIndex:(NSInteger)i]; else [super removeFromParentViewController];
}
@end

@interface MXEStrip : NSView
@end
@implementation MXEStrip
- (void)drawRect:(NSRect)r { [[NSColor separatorColor] set]; NSRectFill(NSMakeRect(0, 0, _bounds.size.width, 1)); }
@end
@implementation NSWindow (NSBars)
- (NSToolbar *)toolbar { return _toolbar; }
- (void)setToolbar:(NSToolbar *)t { if (t == _toolbar) return; if (_toolbar) { _toolbar->_window = nil; for (NSToolbarItem *i in _toolbar->_items) [[i _control] removeFromSuperview]; } [t retain]; [_toolbar release]; _toolbar = t; if (t) t->_window = self; [self _bars]; }
- (NSWindowToolbarStyle)toolbarStyle { return _barStyle; } - (void)setToolbarStyle:(NSWindowToolbarStyle)s { _barStyle = s; } - (NSWindowTitleVisibility)titleVisibility { return _titleHidden; } - (void)setTitleVisibility:(NSWindowTitleVisibility)v { _titleHidden = v; }
- (NSInteger)titlebarSeparatorStyle { return 0; } - (void)setTitlebarSeparatorStyle:(NSInteger)s { } - (NSString *)subtitle { return _subtitle ? _subtitle : @""; } - (void)setSubtitle:(NSString *)s { [_subtitle autorelease]; _subtitle = [s copy]; } - (BOOL)titlebarAppearsTransparent { return NO; } - (void)setTitlebarAppearsTransparent:(BOOL)y { }
- (NSArray *)titlebarAccessoryViewControllers { return _accessories ? [[_accessories copy] autorelease] : [NSArray array]; } - (void)setTitlebarAccessoryViewControllers:(NSArray *)a { while ([_accessories count]) [self removeTitlebarAccessoryViewControllerAtIndex:0]; for (id c in a) [self addTitlebarAccessoryViewController:c]; }
- (void)addTitlebarAccessoryViewController:(NSTitlebarAccessoryViewController *)c { [self insertTitlebarAccessoryViewController:c atIndex:(NSInteger)[_accessories count]]; }
- (void)insertTitlebarAccessoryViewController:(NSTitlebarAccessoryViewController *)c atIndex:(NSInteger)i { if (!_accessories) _accessories = [[NSMutableArray alloc] init]; [_accessories insertObject:c atIndex:(NSUInteger)MAX(0, MIN(i, (NSInteger)[_accessories count]))]; [self _bars]; }
- (void)removeTitlebarAccessoryViewControllerAtIndex:(NSInteger)i { if (i < 0 || (NSUInteger)i >= [_accessories count]) return; [[[_accessories objectAtIndex:(NSUInteger)i] view] removeFromSuperview]; [_accessories removeObjectAtIndex:(NSUInteger)i]; [self _bars]; }
- (void)toggleToolbarShown:(id)s { [_toolbar setVisible:![_toolbar isVisible]]; } - (void)runToolbarCustomizationPalette:(id)s { [_toolbar runCustomizationPalette:s]; }
// The content keeps its size, the window grows or shrinks by the rows above it.
- (void)_bars {
  if (_laying) return; _laying = YES; CGFloat row = _toolbar && !_toolbar->_hidden ? ROW : 0, title = 0;
  // An empty toolbar only makes the title bar higher.
  NSView *bar = used_title_bar(self); if (bar) { title = TITLE; if (row > 0 && ![[_toolbar items] count]) { title = row; row = 0; } }
  CGFloat top = title + row; for (NSTitlebarAccessoryViewController *c in _accessories) if (![c isHidden]) top += [[c view] frame].size.height; NSSize in = [NSWindow contentRectForFrameRect:_frame styleMask:_style].size;
  if (top != _top) { CGFloat d = top - _top, up = NSMaxY(_frame); _top = top; if (!_resizing) { NSSize s = _frame.size; s.height += d; [self _size:s]; _frame.origin.y = up - s.height; } in = [NSWindow contentRectForFrameRect:_frame styleMask:_style].size; [_content setFrameSize:NSMakeSize(in.width, fmax(0, in.height - top))]; [_content _place]; }
  if (top > 0 && !_strip) { _strip = [[MXEStrip alloc] initWithFrame:NSMakeRect(0, in.height - top, in.width, top)]; _strip->_next = self; [_strip _moveTo:self]; }
  if (_strip) { [_strip setHidden:top == 0]; [_strip setFrame:NSMakeRect(0, in.height - top, in.width, top)]; [_strip _place]; CGFloat y = top - title;
    if (bar) { if ([bar superview] != _strip) [_strip addSubview:bar]; [bar setHidden:NO]; [bar setFrame:NSMakeRect(0, y, in.width, title)]; }
    y -= row; if (row > 0) [_toolbar _layIn:_strip width:in.width at:y]; for (NSTitlebarAccessoryViewController *c in _accessories) { if ([c isHidden]) continue; NSView *v = [c view]; CGFloat h = [v frame].size.height; y -= h; if ([v superview] != _strip) [_strip addSubview:v]; [v setFrame:NSMakeRect(0, y, in.width, h)]; } }
  if (_toolbar && row == 0) for (NSToolbarItem *i in _toolbar->_items) [[i _control] setHidden:YES]; _laying = NO;
}
@end

// ---- Sheets and windows that follow others
@implementation NSWindow (NSSheets)
- (void)beginSheet:(NSWindow *)s completionHandler:(void (^)(NSModalResponse))b {
  if (_sheet) { if (!_sheets) _sheets = [[NSMutableArray alloc] init]; [_sheets addObject:[NSArray arrayWithObjects:s, [[b copy] autorelease], nil]]; return; } // after the one that is there
  _sheet = [s retain]; s->_parent = self; s->_answer = [b copy]; [s setFrameOrigin:NSMakePoint(round(NSMidX(_frame) - s->_frame.size.width / 2), round(NSMaxY(_frame) - 60 - s->_frame.size.height))]; [s makeKeyAndOrderFront:nil]; if (s->_exists && _exists) display_words(MESSAGE_MODAL, (uint32_t)s->_number, 1, (int)_number);
}
- (void)beginCriticalSheet:(NSWindow *)s completionHandler:(void (^)(NSModalResponse))b { [self beginSheet:s completionHandler:b]; }
- (void)endSheet:(NSWindow *)s { [self endSheet:s returnCode:NSModalResponseStop]; }
- (void)endSheet:(NSWindow *)s returnCode:(NSModalResponse)r {
  if (s != _sheet || !s) return; void (^b)(NSModalResponse) = s->_answer; s->_answer = nil; s->_parent = nil; _sheet = nil; [s orderOut:nil]; [self _key:YES]; if (b) { b(r); [b release]; } [s autorelease];
  if (!_sheet && [_sheets count]) { NSArray *a = [[_sheets objectAtIndex:0] retain]; [_sheets removeObjectAtIndex:0]; [self beginSheet:[a objectAtIndex:0] completionHandler:[a count] > 1 ? [a objectAtIndex:1] : nil]; [a release]; }
}
- (NSWindow *)attachedSheet { return _sheet; } - (NSWindow *)sheetParent { return _parent; } - (BOOL)isSheet { return _parent != nil; } - (NSArray *)sheets { return _sheet ? [NSArray arrayWithObject:_sheet] : [NSArray array]; }
- (NSArray *)childWindows { return _children; } - (NSWindow *)parentWindow { return _over; } - (void)setParentWindow:(NSWindow *)w { _over = w; }
- (void)addChildWindow:(NSWindow *)w ordered:(NSInteger)p { if (!_children) _children = [[NSMutableArray alloc] init]; if ([_children indexOfObjectIdenticalTo:w] == NSNotFound) [_children addObject:w]; w->_over = self; if (_visible && p) [w orderFront:nil]; }
- (void)removeChildWindow:(NSWindow *)w { if (w->_over == self) w->_over = nil; [_children removeObjectIdenticalTo:w]; }
@end

// ---- Popovers: a small window beside a view
NAMED(NSPopoverWillShowNotification, "NSPopoverWillShowNotification") NAMED(NSPopoverDidShowNotification, "NSPopoverDidShowNotification") NAMED(NSPopoverWillCloseNotification, "NSPopoverWillCloseNotification") NAMED(NSPopoverDidCloseNotification, "NSPopoverDidCloseNotification")
@interface MXEPopoverWindow : NSPanel { @public NSPopover *_popover; }
@end
@implementation MXEPopoverWindow
- (BOOL)canBecomeKeyWindow { return YES; } - (BOOL)canBecomeMainWindow { return NO; }
- (void)keyDown:(NSEvent *)e { if ([[e characters] isEqual:@"\x1b"]) [_popover performClose:nil]; }
@end
@implementation NSPopover (NSDetaching)
- (BOOL)isDetached { return NO; }
@end
@implementation NSPopover { __weak id _delegate; NSViewController *_controller; NSPopoverBehavior _behavior; NSSize _size; NSRect _rect; BOOL _still, _closing; MXEPopoverWindow *_panel; }
- (void)dealloc { [self _gone]; [_controller release]; [super dealloc]; }
VALUE(id, delegate, setDelegate, _delegate) VALUE(NSPopoverBehavior, behavior, setBehavior, _behavior) VALUE(NSRect, positioningRect, setPositioningRect, _rect) - (BOOL)animates { return !_still; } - (void)setAnimates:(BOOL)y { _still = !y; }
- (NSViewController *)contentViewController { return _controller; } - (void)setContentViewController:(NSViewController *)c { [c retain]; [_controller release]; _controller = c; if (_panel) [_panel setContentView:[c view]]; }
- (NSSize)contentSize { return _size.width > 0 ? _size : [[_controller view] frame].size; } - (void)setContentSize:(NSSize)s { _size = s; if (_panel) [_panel setContentSize:s]; } - (BOOL)isShown { return _panel != nil; }
- (void)_tell:(NSString *)n method:(SEL)s { NSNotification *x = [NSNotification notificationWithName:n object:self]; if ([_delegate respondsToSelector:s]) [_delegate performSelector:s withObject:x]; [[NSNotificationCenter defaultCenter] postNotification:x]; }
- (void)showRelativeToRect:(NSRect)r ofView:(NSView *)v preferredEdge:(NSRectEdge)edge {
  NSWindow *w = [v window]; if (!w || !_controller) return; [self close]; NSView *c = [_controller view]; NSSize s = [self contentSize]; if (NSIsEmptyRect(r)) r = [v bounds]; _rect = r; NSRect at = [w convertRectToScreen:[v convertRect:r toView:nil]], room = [[NSScreen mainScreen] visibleFrame]; BOOL flipped = [v isFlipped];
  if (flipped && (edge == NSMinYEdge || edge == NSMaxYEdge)) edge = edge == NSMinYEdge ? NSMaxYEdge : NSMinYEdge; NSPoint p = NSMakePoint(NSMidX(at) - s.width / 2, NSMidY(at) - s.height / 2);
  // On the other side if there is no room on the wanted one.
  if (edge == NSMinYEdge || edge == NSMaxYEdge) { CGFloat below = NSMinY(at) - 6 - s.height, above = NSMaxY(at) + 6; p.y = edge == NSMinYEdge ? (below >= NSMinY(room) ? below : above) : (above + s.height <= NSMaxY(room) ? above : below); } else { CGFloat left = NSMinX(at) - 6 - s.width, right = NSMaxX(at) + 6; p.x = edge == NSMinXEdge ? (left >= NSMinX(room) ? left : right) : (right + s.width <= NSMaxX(room) ? right : left); }
  p.x = fmax(NSMinX(room) + 4, fmin(p.x, NSMaxX(room) - s.width - 4)); p.y = fmax(NSMinY(room) + 4, fmin(p.y, NSMaxY(room) - s.height - 4)); [self _tell:NSPopoverWillShowNotification method:@selector(popoverWillShow:)];
  _panel = [[MXEPopoverWindow alloc] initWithContentRect:NSMakeRect(p.x, p.y, s.width, s.height) styleMask:NSWindowStyleMaskBorderless backing:NSBackingStoreBuffered defer:YES]; _panel->_popover = self; [_panel setLevel:3]; [_panel setReleasedWhenClosed:NO]; [_panel setBackgroundColor:[NSColor windowBackgroundColor]]; [_panel setContentView:c]; [_panel setContentSize:s]; [self retain];
  [_panel makeKeyAndOrderFront:nil]; if (_behavior != NSPopoverBehaviorApplicationDefined) [[NSNotificationCenter defaultCenter] addObserver:self selector:@selector(_left:) name:NSWindowDidResignKeyNotification object:_panel]; [self _tell:NSPopoverDidShowNotification method:@selector(popoverDidShow:)];
}
- (void)_left:(NSNotification *)n { [self performSelector:@selector(performClose:) withObject:nil afterDelay:0]; }
- (void)performClose:(id)s { if (!_panel) return; if ([_delegate respondsToSelector:@selector(popoverShouldClose:)] && ![_delegate popoverShouldClose:self]) return; [self close]; }
- (void)_gone { if (!_panel) return; [[NSNotificationCenter defaultCenter] removeObserver:self]; MXEPopoverWindow *p = _panel; _panel = nil; p->_popover = nil; [p setContentView:nil]; [p close]; [p release]; }
- (void)close { if (!_panel || _closing) return; _closing = YES; [self _tell:NSPopoverWillCloseNotification method:@selector(popoverWillClose:)]; [self _gone]; _closing = NO; [self _tell:NSPopoverDidCloseNotification method:@selector(popoverDidClose:)]; [self autorelease]; }
@end
