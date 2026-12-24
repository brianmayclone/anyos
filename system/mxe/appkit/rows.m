// Tables whose cells are more than a text and a picture: each visible row is a
// view with the cells of the program. The scroll view of the desktop moves them.
#import "view.h"

// Lies over the cells and gets the mouse for all of them. The window then finds the view below.
@interface MXEGlass : NSView
@end
@implementation MXEGlass
- (NSView *)hitTest:(NSPoint)p { return nil; } - (void)mouseDown:(NSEvent *)e { [super mouseDown:e]; } - (void)rightMouseDown:(NSEvent *)e { [super rightMouseDown:e]; }
@end

@interface NSTableRowView () { @public BOOL _on, _dim, _grouped, _odd; NSInteger _light; int _mark; NSColor *_back; NSMutableDictionary *_cells; NSButton *_triangle; MXEGlass *_glass; }
@end
@implementation NSTableRowView
- (id)initWithFrame:(NSRect)r { if ((self = [super initWithFrame:r])) { _cells = [[NSMutableDictionary alloc] init]; _glass = [[[MXEGlass alloc] initWithFrame:NSMakeRect(0, 0, r.size.width, r.size.height)] autorelease]; [_glass setAutoresizingMask:NSViewWidthSizable | NSViewHeightSizable]; [self addSubview:_glass]; } return self; }
- (void)dealloc { [_cells release]; [_back release]; [super dealloc]; } - (BOOL)isFlipped { return YES; }
- (BOOL)isSelected { return _on; } - (void)setSelected:(BOOL)y { if (_on == y) return; _on = y; [self setNeedsDisplay:YES]; for (NSView *v in [_cells allValues]) if ([v respondsToSelector:@selector(setBackgroundStyle:)]) [(NSTableCellView *)v setBackgroundStyle:y]; }
- (BOOL)isEmphasized { return !_dim; } - (void)setEmphasized:(BOOL)y { _dim = !y; [self setNeedsDisplay:YES]; } - (BOOL)isGroupRowStyle { return _grouped; } - (void)setGroupRowStyle:(BOOL)y { _grouped = y; [self setNeedsDisplay:YES]; } - (NSInteger)selectionHighlightStyle { return _light; } - (void)setSelectionHighlightStyle:(NSInteger)s { _light = s; } - (NSColor *)backgroundColor { return _back; } - (void)setBackgroundColor:(NSColor *)c { [_back autorelease]; _back = [c copy]; [self setNeedsDisplay:YES]; }
- (NSInteger)interiorBackgroundStyle { return _on; } - (NSInteger)numberOfColumns { return (NSInteger)[_cells count]; } - (NSView *)viewAtColumn:(NSInteger)c { return [_cells objectForKey:[NSNumber numberWithInteger:c]]; }
- (void)drawBackgroundInRect:(NSRect)r { NSColor *c = _back ? _back : _grouped && _light != 1 ? [NSColor quaternaryLabelColor] : _odd ? [[NSColor labelColor] colorWithAlphaComponent:.04] : nil; if (c) { [c set]; NSRectFillUsingOperation(_bounds, NSCompositingOperationSourceOver); } }
- (void)drawSelectionInRect:(NSRect)r { [[[NSColor controlAccentColor] colorWithAlphaComponent:.35] set]; [[NSBezierPath bezierPathWithRoundedRect:NSInsetRect(_bounds, 4, 1) xRadius:6 yRadius:6] fill]; } - (void)drawSeparatorInRect:(NSRect)r { }
- (void)drawRect:(NSRect)r { [self drawBackgroundInRect:r]; if (_on && _light != -1) [self drawSelectionInRect:r]; [self drawSeparatorInRect:r];
  if (!_mark) return; [[NSColor controlAccentColor] set]; if (_mark == 1) { NSBezierPath *p = [NSBezierPath bezierPathWithRoundedRect:NSInsetRect(_bounds, 5, 2) xRadius:6 yRadius:6]; [p setLineWidth:2]; [p stroke]; } else NSRectFill(NSMakeRect(4, _mark == 2 ? 0 : _bounds.size.height - 2, _bounds.size.width - 8, 2));
}
@end
void row_mark(NSTableRowView *v, int how) { if (v->_mark == how) return; v->_mark = how; [v setNeedsDisplay:YES]; }

// Whether a cell shows something that the grid cannot.
static BOOL composed(NSView *v, NSView *text, NSView *picture) {
  if (own(v, @selector(drawRect:), [NSView class]) && ![v isKindOfClass:[NSControl class]]) return YES; int more = 0;
  for (NSView *s in [v subviews]) { if (s == text || s == picture) continue; if ([s isKindOfClass:[NSControl class]]) { if (more++ || text) return YES; } else if (composed(s, text, picture)) return YES; } return NO;
}
static NSNumber *key(NSInteger n) { return [NSNumber numberWithInteger:n]; }

@implementation NSTableView (Rows)
- (void)_decide {
  if (_own || !_count || (_header && [[self _visible] count] > 1)) return; NSTableColumn *c = [[self _visible] firstObject]; BOOL views = NO;
  for (NSInteger r = 0; r < MIN(_count, 3) && !views; r++) { NSView *v = [self _viewOf:c row:r]; if (!v || [v isKindOfClass:[NSControl class]]) continue; NSTableCellView *k = [v isKindOfClass:[NSTableCellView class]] ? (NSTableCellView *)v : nil; views = composed(v, [k textField], [k imageView]); }
  if (!views) return; _own = YES; _rowViews = [[NSMutableDictionary alloc] init]; _spare = [[NSMutableDictionary alloc] init]; _tops = [[NSMutableData alloc] init]; _anchor = -1; NSView *p = [self superview]; [[p isKindOfClass:[NSClipView class]] ? p : self _remake]; _stale = YES;
}
- (CGFloat)_heightOf:(NSInteger)r { return [_watcher respondsToSelector:@selector(tableView:heightOfRow:)] ? [_watcher tableView:self heightOfRow:r] : _height; } - (BOOL)_grouped:(NSInteger)r { return [_watcher respondsToSelector:@selector(tableView:isGroupRow:)] && [_watcher tableView:self isGroupRow:r]; }
- (NSTableRowView *)_rowViewFor:(NSInteger)r { return [_watcher respondsToSelector:@selector(tableView:rowViewForRow:)] ? [_watcher tableView:self rowViewForRow:r] : nil; } - (CGFloat)_indent:(NSInteger)r { return 0; } - (int)_triangleOf:(NSInteger)r { return 0; }
- (CGFloat)_edge:(NSInteger)r { NSInteger n = (NSInteger)([_tops length] / sizeof(CGFloat)); return n && r >= 0 ? ((const CGFloat *)[_tops bytes])[MIN(r, n - 1)] : 0; }
- (NSInteger)_rowAt:(CGFloat)y { NSInteger a = 0, b = (NSInteger)([_tops length] / sizeof(CGFloat)) - 1; if (b < 1 || y < 0 || y >= [self _edge:b]) return -1; while (b - a > 1) { NSInteger m = (a + b) / 2; if ([self _edge:m] <= y) a = m; else b = m; } return a; }
- (NSView *)_cell:(NSInteger)c row:(NSInteger)r { return [[_rowViews objectForKey:key(r)] viewAtColumn:c]; }
// Views that are free again serve for other rows.
- (NSView *)_spareView:(NSString *)i { NSMutableArray *a = i ? [_spare objectForKey:i] : nil; NSView *v = [[[a lastObject] retain] autorelease]; if (!v) return nil; [a removeLastObject]; if ([v respondsToSelector:@selector(prepareForReuse)]) [v performSelector:@selector(prepareForReuse)]; return v; }
- (void)_free:(NSView *)v { NSString *i = [v identifier]; if (![i length]) return; NSMutableArray *a = [_spare objectForKey:i]; if (!a) { a = [NSMutableArray array]; [_spare setObject:a forKey:i]; } if ([a count] < 64) [a addObject:v]; }
- (void)_drop:(NSNumber *)k { NSTableRowView *v = [[[_rowViews objectForKey:k] retain] autorelease]; [_rowViews removeObjectForKey:k]; for (NSView *c in [v->_cells allValues]) { [c removeFromSuperview]; [self _free:c]; } [v removeFromSuperview]; }
- (void)_dropRows { for (NSNumber *k in [_rowViews allKeys]) [self _drop:k]; }
- (void)_triangle:(NSButton *)b { NSInteger r = [self rowForView:b]; if (r >= 0) [self _toggle:r]; }
- (void)_row:(NSInteger)r into:(NSTableRowView *)v {
  CGFloat y = [self _edge:r], h = [self _edge:r + 1] - y; [v setFrame:NSMakeRect(0, y, _frame.size.width, h)]; [self _mark:v column:0 row:r]; v->_odd = _stripes && r & 1; v->_light = _light; [v setSelected:[_chosen containsIndex:(NSUInteger)r]]; BOOL group = [self _grouped:r]; if (group != v->_grouped) [v setGroupRowStyle:group];
  NSArray *all = [self _visible]; if (group && [all count]) all = [NSArray arrayWithObject:[all objectAtIndex:0]]; CGFloat x = [self _indent:r]; int open = [self _triangleOf:r];
  if (open) { if (!v->_triangle) { v->_triangle = [NSButton buttonWithImage:[NSImage imageWithSystemSymbolName:@"chevron.right" accessibilityDescription:nil] target:self action:@selector(_triangle:)]; [v->_triangle setBordered:NO]; [v addSubview:v->_triangle positioned:-1 relativeTo:v->_glass]; } [v->_triangle setImage:[NSImage imageWithSystemSymbolName:open == 2 ? @"chevron.down" : @"chevron.right" accessibilityDescription:nil]]; [v->_triangle setFrame:NSMakeRect(x - 16, floor((h - 16) / 2), 16, 16)]; } else if (v->_triangle) { [v->_triangle removeFromSuperview]; v->_triangle = nil; }
  NSMutableDictionary *old = [[v->_cells mutableCopy] autorelease]; [v->_cells removeAllObjects];
  for (NSTableColumn *c in all) {
    NSInteger n = (NSInteger)[_columns indexOfObjectIdenticalTo:c]; NSView *was = [old objectForKey:key(n)]; if (was) { [old removeObjectForKey:key(n)]; [self _free:was]; } NSView *w = group ? [self _viewOf:nil row:r] : nil; if (!w) w = [self _viewOf:c row:r]; [w setNeedsDisplay:YES]; if (was && w != was) [was removeFromSuperview];
    CGFloat wide = c == [all lastObject] ? fmax([c minWidth], _frame.size.width - x) : [c width]; if (w) { w->_island = YES; [w setTranslatesAutoresizingMaskIntoConstraints:YES]; [self _mark:w column:n row:r]; [w setFrame:NSMakeRect(x, _spacing.height / 2, wide, fmax(1, h - _spacing.height))]; if ([w superview] != v) [v addSubview:w positioned:-1 relativeTo:v->_glass]; [v->_cells setObject:w forKey:key(n)]; if ([w isKindOfClass:[NSTableCellView class]]) { id o = [self _valueOf:c row:r]; if (o) [(NSTableCellView *)w setObjectValue:o]; [(NSTableCellView *)w setBackgroundStyle:v->_on]; } } x += [c width] + _spacing.width;
  }
  for (NSView *w in [old allValues]) { [w removeFromSuperview]; [self _free:w]; }
}
- (void)_fill {
  NSView *clip = [self superview]; NSRect seen = [clip isKindOfClass:[NSClipView class]] ? [clip bounds] : _bounds; BOOL all = _stale; _stale = _newColumns = NO;
  if (all) { [_tops setLength:(NSUInteger)(_count + 1) * sizeof(CGFloat)]; CGFloat *t = [_tops mutableBytes], y = 0; for (NSInteger r = 0; r < _count; r++) { t[r] = y; y += fmax(1, [self _heightOf:r]) + _spacing.height; } t[_count] = y; if (clip && clip != self && [clip isKindOfClass:[NSClipView class]]) { [super setFrameSize:NSMakeSize(seen.size.width, fmax(y, seen.size.height))]; CGFloat most = fmax(0, _frame.size.height - seen.size.height); if (seen.origin.y > most) { [clip setBoundsOrigin:NSMakePoint(seen.origin.x, most)]; seen = [clip bounds]; } } }
  // Some programs take all views out of the table before they load it again.
  // Some rows more than are visible, so that there is something to see before the program has followed.
  NSRange show = [self rowsInRect:seen]; NSInteger a = MAX(0, (NSInteger)show.location - 4), b = show.length ? MIN(_count, (NSInteger)NSMaxRange(show) + 4) : 0; for (NSNumber *k in [_rowViews allKeys]) if ([k integerValue] < a || [k integerValue] >= b) [self _drop:k];
  for (NSInteger r = a; r < b; r++) { NSTableRowView *v = [_rowViews objectForKey:key(r)]; BOOL there = [v superview] == self; if (v && there && !all) continue; if (!v) { v = [self _rowViewFor:r]; if (!v) v = [[[NSTableRowView alloc] initWithFrame:NSMakeRect(0, 0, _frame.size.width, 20)] autorelease]; [_rowViews setObject:v forKey:key(r)]; } [self _row:r into:v]; if (!there) [self addSubview:v]; }
}
- (void)_scrolled { if (!_own) return; NSView *c = [self superview]; if ([c bounds].size.width != _frame.size.width || [c bounds].size.height > _frame.size.height || _frame.size.height > fmax([self _edge:_count], [c bounds].size.height)) _stale = YES; [self setNeedsLayout:YES]; }
- (void)_showChosen { for (NSNumber *k in _rowViews) [[_rowViews objectForKey:k] setSelected:[_chosen containsIndex:[k unsignedIntegerValue]]]; }

// ---- Mouse and keyboard, which the grid does by itself otherwise
- (BOOL)acceptsFirstResponder { return YES; }
- (void)_pick:(NSInteger)r flags:(NSEventModifierFlags)f {
  NSMutableIndexSet *n = [NSMutableIndexSet indexSet]; if (r >= 0) { if (_many && f & NSEventModifierFlagShift && _anchor >= 0 && _anchor < _count) [n addIndexesInRange:NSMakeRange((NSUInteger)MIN(r, _anchor), (NSUInteger)(labs(r - _anchor) + 1))]; else if (f & NSEventModifierFlagCommand) { if (_many) [n addIndexes:_chosen]; if ([_chosen containsIndex:(NSUInteger)r]) [n removeIndex:(NSUInteger)r]; else [n addIndex:(NSUInteger)r]; _anchor = r; } else { [n addIndex:(NSUInteger)r]; _anchor = r; } }
  if (![n count] && !_emptyAllowed) return; NSIndexSet *want = [[n copy] autorelease]; [want enumerateIndexesUsingBlock:^(NSUInteger i, BOOL *stop) { if (![_chosen containsIndex:i] && ![self _may:(NSInteger)i]) [n removeIndex:i]; }]; if ([want count] && ![n count]) return; [self _choose:n];
}
- (void)mouseDown:(NSEvent *)e {
  if (!_own) { [super mouseDown:e]; return; } [_window makeFirstResponder:self]; NSPoint p = [self convertPoint:[e locationInWindow] fromView:nil]; NSInteger r = [self rowAtPoint:p]; _clickedRow = r; _clickedColumn = r < 0 ? -1 : [self columnAtPoint:p]; _press = p; _late = NO; _pressed = r; if (r >= 0 && [e clickCount] < 2 && [_chosen count] > 1 && [_chosen containsIndex:(NSUInteger)r] && !([e modifierFlags] & (NSEventModifierFlagShift | NSEventModifierFlagCommand)) && [self _gives]) _late = YES; else if ([e clickCount] < 2 || [e modifierFlags] & (NSEventModifierFlagShift | NSEventModifierFlagCommand)) [self _pick:r flags:[e modifierFlags]]; if ([e clickCount] == 2 && _double && r >= 0) [self sendAction:_double to:_target]; else if (_action) [self sendAction:_action to:_target];
}
// Several rows stay selected until it is clear that they are not dragged.
- (void)mouseUp:(NSEvent *)e { if (!_own) { [super mouseUp:e]; return; } if (_late) [self _pick:_pressed flags:0]; _late = NO; _pressed = -1; }
- (void)mouseDragged:(NSEvent *)e { if (!_own) { [super mouseDragged:e]; return; } NSPoint p = [self convertPoint:[e locationInWindow] fromView:nil]; if (_pressed < 0 || _pressed >= _count || hypot(p.x - _press.x, p.y - _press.y) < 5 || ![self _gives]) return; NSInteger r = _pressed; _pressed = -1; _late = NO; [self _drag:r]; }
- (void)rightMouseDown:(NSEvent *)e { if (_own) { NSInteger r = [self rowAtPoint:[self convertPoint:[e locationInWindow] fromView:nil]]; _clickedRow = r; if (r >= 0 && ![_chosen containsIndex:(NSUInteger)r]) [self _pick:r flags:0]; } [super rightMouseDown:e]; }
- (void)keyDown:(NSEvent *)e {
  NSString *k = [e charactersIgnoringModifiers]; unichar c = [k length] ? [k characterAtIndex:0] : 0; NSInteger now = [_chosen count] ? (_anchor >= 0 && _anchor == (NSInteger)[_chosen firstIndex] ? (NSInteger)[_chosen lastIndex] : (NSInteger)[_chosen firstIndex]) : -1, to = -1; if (!_own || !_count) { [super keyDown:e]; return; }
  if (c == NSUpArrowFunctionKey) to = now < 0 ? _count - 1 : MAX(0, now - 1); else if (c == NSDownArrowFunctionKey) to = now < 0 ? 0 : MIN(_count - 1, now + 1); else if (c == NSHomeFunctionKey) to = 0; else if (c == NSEndFunctionKey) to = _count - 1; else if ((c == NSLeftArrowFunctionKey || c == NSRightArrowFunctionKey) && now >= 0 && [self _triangleOf:now] == (c == NSLeftArrowFunctionKey ? 2 : 1)) { [self _toggle:now]; return; } else { [super keyDown:e]; return; }
  [self _pick:to flags:[e modifierFlags] & NSEventModifierFlagShift]; [self scrollRowToVisible:to];
}
@end
