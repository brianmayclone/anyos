// Controls. Each one is an ordinary control of libanyui. A subclass that
// draws by itself becomes a canvas instead.
#import "view.h"

NAMED(NSControlTextDidBeginEditingNotification, "NSControlTextDidBeginEditingNotification") NAMED(NSControlTextDidChangeNotification, "NSControlTextDidChangeNotification") NAMED(NSControlTextDidEndEditingNotification, "NSControlTextDidEndEditingNotification")
#define VALUE(type, get, set, field) - (type)get { return field; } - (void)set:(type)v { field = v; }

@implementation NSControl
- (id)initWithFrame:(NSRect)r { if ((self = [super initWithFrame:r])) { _tag = 0; _alignment = NSTextAlignmentNatural; } return self; }
- (void)dealloc { [_value release]; [_font release]; [_formatter release]; [super dealloc]; }
VALUE(id, target, setTarget, _target) VALUE(SEL, action, setAction, _action) VALUE(BOOL, isContinuous, setContinuous, _continuous)
- (BOOL)isEnabled { return !_disabled; } - (void)setEnabled:(BOOL)y { _disabled = !y; control_set(self, SET_ENABLED, y); [self setNeedsDisplay:YES]; } - (BOOL)acceptsFirstResponder { return !_disabled && !_refuses; }
- (BOOL)refusesFirstResponder { return _refuses; } - (void)setRefusesFirstResponder:(BOOL)y { _refuses = y; }
- (NSFont *)font { return _font ? _font : [NSFont systemFontOfSize:13]; } - (void)setFont:(NSFont *)f { [_font autorelease]; _font = [f copy]; [self _type]; [self setNeedsDisplay:YES]; }
- (NSTextAlignment)alignment { return _alignment; } - (void)setAlignment:(NSTextAlignment)a { _alignment = a; control_set(self, SET_ALIGNMENT, a == NSTextAlignmentCenter ? 1 : a == NSTextAlignmentRight ? 2 : 0); }
- (NSFormatter *)formatter { return _formatter; } - (void)setFormatter:(NSFormatter *)f { if (f == _formatter) return; [_formatter autorelease]; _formatter = [f retain]; [self _show]; [self setNeedsDisplay:YES]; }
// What was typed is text. A formatter says what it stands for.
- (id)objectValue { id o = nil; return _formatter && [_value isKindOfClass:[NSString class]] && [_formatter getObjectValue:&o forString:_value errorDescription:NULL] ? o : _value; }
- (void)setObjectValue:(id)v { if (v != _value) { [_value autorelease]; _value = [v copy]; } cell_follows(self, _value); [self _show]; [self setNeedsDisplay:YES]; }
- (NSString *)stringValue { NSString *t = _formatter && _value && ![_value isKindOfClass:[NSString class]] ? [_formatter stringForObjectValue:_value] : nil; if (t) return t; return !_value ? @"" : [_value isKindOfClass:[NSString class]] ? _value : [_value isKindOfClass:[NSAttributedString class]] ? [_value string] : [_value description]; } - (void)setStringValue:(NSString *)s { [self setObjectValue:s ? s : @""]; }
- (NSAttributedString *)attributedStringValue { return [_value isKindOfClass:[NSAttributedString class]] ? _value : [[[NSAttributedString alloc] initWithString:[self stringValue]] autorelease]; } - (void)setAttributedStringValue:(NSAttributedString *)s { [self setObjectValue:s]; }
- (double)doubleValue { return [_value respondsToSelector:@selector(doubleValue)] ? [_value doubleValue] : [[self stringValue] doubleValue]; } - (void)setDoubleValue:(double)d { [self setObjectValue:[NSNumber numberWithDouble:d]]; }
- (float)floatValue { return (float)[self doubleValue]; } - (void)setFloatValue:(float)f { [self setDoubleValue:f]; } - (NSInteger)integerValue { return (NSInteger)[self doubleValue]; } - (void)setIntegerValue:(NSInteger)n { [self setObjectValue:[NSNumber numberWithInteger:n]]; } - (int)intValue { return (int)[self integerValue]; } - (void)setIntValue:(int)n { [self setIntegerValue:n]; }
- (void)takeStringValueFrom:(id)s { [self setStringValue:[s stringValue]]; } - (void)takeIntValueFrom:(id)s { [self setIntValue:[s intValue]]; } - (void)takeDoubleValueFrom:(id)s { [self setDoubleValue:[s doubleValue]]; }
- (BOOL)sendAction:(SEL)a to:(id)t { [self _store]; return [NSApp sendAction:a to:t from:self]; } - (void)performClick:(id)s { if (!_disabled) [self sendAction:_action to:_target]; }
- (CGFloat)_baseline:(BOOL)first share:(CGFloat *)k { NSFont *f = [self font]; CGFloat up = [f ascender], down = -[f descender]; if ([self intrinsicContentSize].height >= 0 && [self _heightFor:_frame.size.width] > 2 * (up + down)) { *k = first ? 0 : 1; return first ? up + 1 : -down - 1; } *k = .5; return (up - down) / 2; }
- (NSUInteger)controlSize { return _size; } - (void)setControlSize:(NSUInteger)z { if (z == _size) return; _size = z; [self invalidateIntrinsicContentSize]; } - (CGFloat)_tall { return _size == 1 ? 24 : _size == 2 ? 20 : 30; }
- (NSInteger)sendActionOn:(NSUInteger)m { return 0; }
- (void)sizeToFit { NSSize s = [self intrinsicContentSize]; [self setFrameSize:NSMakeSize(s.width < 0 ? _frame.size.width : s.width, s.height < 0 ? _frame.size.height : s.height)]; }
// libanyui has the system font in several cuts, and one for code.
- (void)_type { if (!_font) { if ([self _kind] == KIND_LABEL) control_set(self, SET_FONT_SIZE, 13); return; } // as it is measured
  CTFontSymbolicTraits t = CTFontGetSymbolicTraits((CTFontRef)_font); control_set(self, SET_FONT, t & kCTFontTraitMonoSpace ? 4 : t & kCTFontTraitBold ? 1 : t & kCTFontTraitItalic ? 3 : 0); control_set(self, SET_FONT_SIZE, lround([_font pointSize])); }
- (int)_part { return KIND_VIEW; } - (void)_show { }
- (int)_kind { return [self _draws] ? KIND_VIEW : [self _part]; }
- (BOOL)_draws { return own(self, @selector(drawRect:), [NSControl class]); } - (void)drawRect:(NSRect)r { [[self cell] drawWithFrame:_bounds inView:self]; }
- (void)_describe { if (_disabled) control_set(self, SET_ENABLED, 0); [self _type]; [self _show]; }
@end

static BOOL rejected_field(NSWindow *window);
static void focus_control(NSControl *control);

@implementation NSButton
- (id)initWithFrame:(NSRect)r { if ((self = [super initWithFrame:r])) { _title = @"Button"; _other = _key = @""; } return self; }
- (void)dealloc { [_image release]; [_second release]; [_tint release]; [_title release]; [_other release]; [_key release]; [super dealloc]; }
+ (id)_title:(NSString *)t kind:(NSButtonType)k target:(id)o action:(SEL)a { NSButton *b = [[[self alloc] initWithFrame:NSZeroRect] autorelease]; [b setButtonType:k]; [b setTitle:t]; [b setTarget:o]; [b setAction:a]; [b sizeToFit]; return b; }
+ (id)buttonWithTitle:(NSString *)t image:(NSImage *)i target:(id)o action:(SEL)a { NSButton *b = [self _title:t kind:NSButtonTypeMomentaryPushIn target:o action:a]; [b setImagePosition:NSImageLeft]; [b setImage:i]; [b sizeToFit]; return b; } + (id)buttonWithImage:(NSImage *)i target:(id)o action:(SEL)a { NSButton *b = [self buttonWithTitle:@"" image:i target:o action:a]; [b setImagePosition:NSImageOnly]; [b sizeToFit]; return b; }
+ (id)buttonWithTitle:(NSString *)t target:(id)o action:(SEL)a { return [self _title:t kind:NSButtonTypeMomentaryPushIn target:o action:a]; } + (id)checkboxWithTitle:(NSString *)t target:(id)o action:(SEL)a { return [self _title:t kind:NSButtonTypeSwitch target:o action:a]; } + (id)radioButtonWithTitle:(NSString *)t target:(id)o action:(SEL)a { return [self _title:t kind:NSButtonTypeRadio target:o action:a]; }
- (NSString *)title { return _title; } - (void)setTitle:(NSString *)t { [_title autorelease]; _title = [t copy]; control_text(self, TEXT_TEXT, [self _startText]); [self setNeedsDisplay:YES]; } - (NSString *)alternateTitle { return _other; } - (void)setAlternateTitle:(NSString *)t { [_other autorelease]; _other = [t copy]; } - (NSString *)keyEquivalent { return _key; } - (void)setKeyEquivalent:(NSString *)t { [_key autorelease]; _key = [t copy]; [self _show]; }
VALUE(NSEventModifierFlags, keyEquivalentModifierMask, setKeyEquivalentModifierMask, _keyMask) VALUE(BOOL, allowsMixedState, setAllowsMixedState, _mixed)
// The button for help shows a question mark whatever its title is.
- (BOOL)_helps { return _bezel == 9 && ![self _pictured]; }
// Recessed buttons have no edge and are lower than others.
- (NSUInteger)bezelStyle { return _bezel; } - (void)setBezelStyle:(NSUInteger)b { _bezel = b; [self _changed]; } - (BOOL)_low { return _bezel == 13 && _type != NSButtonTypeSwitch && _type != NSButtonTypeRadio; }
// The title is one line in the middle, however high the button is.
- (CGFloat)_baseline:(BOOL)first share:(CGFloat *)k { NSFont *f = [self font]; *k = .5; return ([f ascender] + [f descender]) / 2; }
- (BOOL)isBordered { return !_plain; } - (void)setBordered:(BOOL)y { _plain = !y; [self _changed]; } - (void)setButtonType:(NSButtonType)t { _type = t; [self _changed]; }
// A button with a picture is another control of the desktop than one without.
- (BOOL)_pictured { return _image && _position != NSNoImage && _type != NSButtonTypeSwitch && _type != NSButtonTypeRadio; } - (void)_changed { if (_number && ![self _draws] && [self _part] != _made) [self _remake]; else [self _show]; }
- (NSImage *)image { return _image; } - (void)setImage:(NSImage *)i { if (i != _image) { [_image autorelease]; _image = [i retain]; } if (i && _position == NSNoImage) [self setImagePosition:NSImageOnly]; else [self _changed]; [self setNeedsDisplay:YES]; } - (NSImage *)alternateImage { return _second; } - (void)setAlternateImage:(NSImage *)i { if (i != _second) { [_second autorelease]; _second = [i retain]; } [self _show]; }
- (NSCellImagePosition)imagePosition { return _position; } - (void)setImagePosition:(NSCellImagePosition)p { _position = p; [self _changed]; if ([self _pictured]) control_text(self, TEXT_TEXT, [self _startText]); } - (NSColor *)contentTintColor { return _tint; } - (void)setContentTintColor:(NSColor *)c { [_tint autorelease]; _tint = [c copy]; [self _show]; }
- (NSControlStateValue)state { return _state; } - (void)setState:(NSControlStateValue)s { _state = s; [self _show]; [self setNeedsDisplay:YES]; } - (void)setNextState { [self setState:_state == NSControlStateValueOn ? NSControlStateValueOff : NSControlStateValueOn]; }
- (id)objectValue { return [NSNumber numberWithInteger:_state]; } - (void)setObjectValue:(id)v { [self setState:[v integerValue]]; } - (NSInteger)integerValue { return _state; } - (int)intValue { return (int)_state; } - (double)doubleValue { return _state; } - (NSString *)stringValue { return [NSString stringWithFormat:@"%ld", (long)_state]; }
- (NSSize)intrinsicContentSize {
  CGFloat w = [_title length] ? ceil([_title sizeWithAttributes:[NSDictionary dictionaryWithObject:[self font] forKey:NSFontAttributeName]].width) : 0; if ([self _pictured]) { NSSize s = [_image size]; BOOL text = [[self _startText] length] != 0; return NSMakeSize(ceil(s.width) + (text ? w + 16 : 12), fmax(_plain ? 0 : 28, ceil(s.height) + 8)); } if ([self _low]) return NSMakeSize(w + 14, 20); return _type == NSButtonTypeSwitch || _type == NSButtonTypeRadio ? NSMakeSize(w + 30, 22) : [self _helps] ? NSMakeSize(30, 30) : NSMakeSize(fmax(72, w + 32), [self _tall]); }
- (int)_part { return _type == NSButtonTypeSwitch ? KIND_CHECKBOX : _type == NSButtonTypeRadio ? KIND_RADIO : [self _pictured] || [self _low] ? KIND_ICON_BUTTON : KIND_BUTTON; } - (NSString *)_startText { return [self _pictured] && _position == NSImageOnly ? @"" : [self _helps] ? @"?" : _title; }
- (void)setHighlightsBy:(NSUInteger)m { } - (void)setShowsStateBy:(NSUInteger)m { }
// Interface files give push buttons with an empty edge, so that two of them can touch.
- (void)_pad:(BOOL)y { _padded = y; } - (NSRect)_seen { return _padded && _translates ? NSInsetRect(_frame, 5, 1) : _frame; }
- (BOOL)_stays { return _type == NSButtonTypePushOnPushOff || _type == NSButtonTypeToggle || _type == NSButtonTypeOnOff; }
- (void)_show {
  int k = [self _part]; if (k != KIND_BUTTON && k != KIND_ICON_BUTTON) { control_set(self, SET_STATE, _state != 0); return; } BOOL on = _state && [self _stays], lit = (on && !_second && !(_plain && [self _pictured])) || [_key isEqual:@"\r"]; if ((lit || [self _stays]) && [self _kind] == k) control_set(self, SET_COLOR, lit ? argb([NSColor controlAccentColor]) : 0); if (k != KIND_ICON_BUTTON || !_number) return;
  control_set(self, SET_FLAT, _plain || [self _low]); NSColor *c = lit ? [NSColor whiteColor] : _tint; NSSize s = NSMakeSize(_frame.size.width - (_plain ? 0 : 4), _frame.size.height - (_plain ? 0 : 4)); control_picture(self, 0, 0, NO, picture_data(on && _second ? _second : _image, s, c));
}
- (void)_describe { _made = [self _part]; [super _describe]; NSColor *c = colour_of([self _ownTitle]); if (c) control_set(self, SET_TEXT_COLOR, argb(c)); }
// Radio buttons with the same action in the same view belong together.
- (void)_chosen { if (_type != NSButtonTypeRadio || !_state) return; for (NSView *v in [_superview subviews]) if (v != self && [v isKindOfClass:[NSButton class]] && ((NSButton *)v)->_type == NSButtonTypeRadio && ((NSButton *)v)->_action == _action && ((NSButton *)v)->_state) [(NSButton *)v setState:NSControlStateValueOff]; }
- (void)_used:(const Event *)e text:(NSString *)t {
  if (e->v[0] == ACTION_FOCUS) { focus_control(self); return; }
  if (e->v[0] != ACTION_CLICK && e->v[0] != ACTION_CHANGE) return;
  // A mouse-up may still deliver the click after a rejected focus change.
  if (rejected_field(_window) && ![_key isEqual:@"\033"]) return;
  if (_type == NSButtonTypeSwitch || _type == NSButtonTypeRadio) { _state = e->v[1] != 0; [self _chosen]; } else if (_type == NSButtonTypePushOnPushOff || _type == NSButtonTypeToggle || _type == NSButtonTypeOnOff) [self setState:!_state]; [self sendAction:_action to:_target]; }
- (void)performClick:(id)s { if (_disabled) return; if (_type == NSButtonTypeSwitch || _type == NSButtonTypeRadio) { [self setState:_type == NSButtonTypeRadio || !_state]; [self _chosen]; } else if ([self _stays]) [self setState:!_state]; [self sendAction:_action to:_target]; }
- (void)mouseDown:(NSEvent *)e { [self performClick:nil]; }
- (BOOL)performKeyEquivalent:(NSEvent *)e { if (_disabled || [self isHiddenOrHasHiddenAncestor] || ![_key length] || ![[e charactersIgnoringModifiers] isEqual:_key] || ([e modifierFlags] & (NSEventModifierFlagCommand | NSEventModifierFlagOption)) != _keyMask) return NO; [self performClick:nil]; return YES; }
@end
@implementation NSView (KeyEquivalents)
- (BOOL)performKeyEquivalent:(NSEvent *)e { for (NSView *v in [NSArray arrayWithArray:[self subviews]]) if ([v performKeyEquivalent:e]) return YES; return NO; }
@end
@implementation NSSwitch { NSControlStateValue _state; }
- (NSControlStateValue)state { return _state; } - (void)setState:(NSControlStateValue)s { _state = s; [self _show]; } - (int)_part { return KIND_TOGGLE; } - (void)_show { control_set(self, SET_STATE, _state != 0); } - (NSSize)intrinsicContentSize { return NSMakeSize(44, 24); } - (NSInteger)integerValue { return _state; }
- (void)_used:(const Event *)e text:(NSString *)t { if (e->v[0] == ACTION_CHANGE) { _state = e->v[1] != 0; [self sendAction:_action to:_target]; } }
@end

@interface NSTextField () { @public NSUndoManager *_fieldUndo; id _beforeEditing; NSString *_hint; NSColor *_colour, *_back; BOOL _fixed, _unselectable, _bare, _clear, _editing, _rejectedBlur, _wraps, _single, _styled, _toned; NSLineBreakMode _break; CGFloat _most, _shownFor; NSInteger _lines; __weak id _delegate; }
@end
static BOOL rejected_field(NSWindow *window) {
  NSResponder *old = [window firstResponder];
  return [old isKindOfClass:[NSTextField class]] && ((NSTextField *)old)->_rejectedBlur;
}

static void focus_control(NSControl *control) {
  NSWindow *window = [control window];
  NSResponder *old = [window firstResponder];
  if (!old || old == control) return;
  // The desktop queues blur then focus before validation has completed.
  if (rejected_field(window)) control_set((NSTextField *)old, SET_FOCUS, 1);
  else window->_first = control;
}

@implementation NSTextField
// Undo actions do not retain their targets. A client may retain the manager
// after this editing session ends, or even after the control is released.
- (void)_endFieldUndo {
  _editing = _rejectedBlur = NO;
  [_fieldUndo removeAllActionsWithTarget:self];
  [_fieldUndo autorelease]; _fieldUndo = nil; // a change callback can close the window during undo
  [_beforeEditing release]; _beforeEditing = nil;
}
- (void)dealloc { [self _endFieldUndo]; [_hint release]; [_colour release]; [_back release]; [super dealloc]; }
+ (id)labelWithString:(NSString *)s { NSTextField *f = [[[self alloc] initWithFrame:NSZeroRect] autorelease]; f->_fixed = f->_unselectable = f->_bare = f->_clear = YES; [f setStringValue:s]; [f sizeToFit]; return f; } + (id)labelWithAttributedString:(NSAttributedString *)s { NSTextField *f = [self labelWithString:[s string]]; [f setAttributedStringValue:s]; [f sizeToFit]; return f; } + (id)wrappingLabelWithString:(NSString *)s { NSTextField *f = [self labelWithString:s]; f->_wraps = YES; f->_unselectable = NO; return f; } + (id)textFieldWithString:(NSString *)s { NSTextField *f = [[[self alloc] initWithFrame:NSZeroRect] autorelease]; [f setStringValue:s]; [f sizeToFit]; return f; }
- (NSString *)placeholderString { return _hint; } - (void)setPlaceholderString:(NSString *)s { [_hint autorelease]; _hint = [s copy]; control_text(self, TEXT_PLACEHOLDER, s); } - (NSColor *)textColor { return _colour ? _colour : [NSColor controlTextColor]; } - (void)setTextColor:(NSColor *)c { [_colour autorelease]; _colour = [c copy]; [self _tone]; } - (NSColor *)backgroundColor { return _back ? _back : [NSColor textBackgroundColor]; } - (void)setBackgroundColor:(NSColor *)c { [_back autorelease]; _back = [c copy]; }
- (BOOL)isEditable { return !_fixed; } - (void)setEditable:(BOOL)y { [self _change:^{ _fixed = !y; }]; } - (BOOL)isSelectable { return !_unselectable; } - (void)setSelectable:(BOOL)y { _unselectable = !y; } - (BOOL)isBordered { return !_bare; } - (void)setBordered:(BOOL)y { [self _change:^{ _bare = !y; }]; } - (BOOL)isBezeled { return !_bare; } - (void)setBezeled:(BOOL)y { [self setBordered:y]; } - (BOOL)drawsBackground { return !_clear; } - (void)setDrawsBackground:(BOOL)y { _clear = !y; } VALUE(id, delegate, setDelegate, _delegate) VALUE(BOOL, allowsEditingTextAttributes, setAllowsEditingTextAttributes, _styled)
// A label and a field are different controls.
- (void)_change:(void (^)(void))b { int k = [self _kind]; b(); if (_number && k != [self _kind]) { [self _forget]; [self _realize]; } else control_set(self, SET_READ_ONLY, _fixed); }
- (BOOL)acceptsFirstResponder { return !_fixed && !_disabled && !_refuses; }
- (int)_part { return _fixed && _bare ? KIND_LABEL : KIND_TEXTFIELD; } - (NSString *)_startText { return [self _shown:_shownFor = _frame.size.width]; }
- (void)_show { [self invalidateIntrinsicContentSize]; if (!_editing) control_text(self, TEXT_TEXT, [self _startText]); [self _tone]; }
- (void)_tone { NSColor *c = colour_of(_value); if (!c) c = _colour; if (c || _toned) control_set(self, SET_TEXT_COLOR, c ? argb(c) : 0); _toned = c != nil; }
- (void)_nib:(NSCoder *)c { [super _nib:c]; _single = [c decodeBoolForKey:@"NSControlUsesSingleLineMode"]; _break = (NSLineBreakMode)[c decodeIntegerForKey:@"NSControlLineBreakMode"]; _wraps = [c containsValueForKey:@"NSControlLineBreakMode"] && _break <= NSLineBreakByCharWrapping && !_single; }
// The label of the desktop begins a new line only where the text does.
- (NSString *)_shown:(CGFloat)w {
  NSString *s = [self stringValue]; if (!_wraps || [self _part] != KIND_LABEL || w < 8 || [s length] > 20000) return s; NSMutableString *out = [NSMutableString string]; NSDictionary *d = [NSDictionary dictionaryWithObject:[self font] forKey:NSFontAttributeName]; if ([s sizeWithAttributes:d].width + 4 <= w) return s;
  for (NSString *p in [s componentsSeparatedByString:@"\n"]) { if (out != nil && [out length]) [out appendString:@"\n"]; NSAttributedString *a = [[[NSAttributedString alloc] initWithString:p attributes:d] autorelease]; CTTypesetterRef t = CTTypesetterCreateWithAttributedString((CFAttributedStringRef)a); CFIndex i = 0, n = (CFIndex)[p length]; while (i < n) { CFIndex k = _break == NSLineBreakByCharWrapping ? CTTypesetterSuggestClusterBreak(t, i, w - 4) : CTTypesetterSuggestLineBreak(t, i, w - 4); if (k < 1) k = 1; if (i) [out appendString:@"\n"]; [out appendString:[p substringWithRange:NSMakeRange((NSUInteger)i, (NSUInteger)k)]]; i += k; } CFRelease(t); }
  return out;
}
- (CGFloat)_heightFor:(CGFloat)w { if (!_wraps || [self _part] != KIND_LABEL) return [self intrinsicContentSize].height; return ceil([[self _shown:w] sizeWithAttributes:[NSDictionary dictionaryWithObject:[self font] forKey:NSFontAttributeName]].height); }
- (void)setFrameSize:(NSSize)s { [super setFrameSize:s]; if (_wraps && !_editing && _frame.size.width != _shownFor && [self _part] == KIND_LABEL) control_text(self, TEXT_TEXT, [self _startText]); }
- (NSLineBreakMode)lineBreakMode { return _break; } - (void)setLineBreakMode:(NSLineBreakMode)m { _break = m; if (m > NSLineBreakByCharWrapping) _wraps = NO; [self _show]; } - (BOOL)usesSingleLineMode { return _single; } - (void)setUsesSingleLineMode:(BOOL)y { _single = y; if (y) _wraps = NO; [self _show]; } - (NSInteger)maximumNumberOfLines { return _lines; } - (void)setMaximumNumberOfLines:(NSInteger)n { _lines = n; if (n == 1) _wraps = NO; [self _show]; }
- (CGFloat)preferredMaxLayoutWidth { return _most; } - (void)setPreferredMaxLayoutWidth:(CGFloat)w { _most = w; [self invalidateIntrinsicContentSize]; }
- (void)_describe { [super _describe]; if (_hint) control_text(self, TEXT_PLACEHOLDER, _hint); [self _tone]; if (_fixed) control_set(self, SET_READ_ONLY, 1); [self setAlignment:_alignment]; }
- (NSSize)intrinsicContentSize { NSSize s = [[self stringValue] sizeWithAttributes:[NSDictionary dictionaryWithObject:[self font] forKey:NSFontAttributeName]]; if (_wraps && _most > 0 && s.width + 4 > _most && [self _part] == KIND_LABEL) return NSMakeSize(_most, [self _heightFor:_most]); return [self _part] == KIND_LABEL ? NSMakeSize(ceil(s.width) + 4, ceil(s.height)) : NSMakeSize(-1, [self _tall]); }
- (void)selectText:(id)s { [_window makeFirstResponder:self]; control_set(self, SET_SELECTION, (int64_t)MIN([[self stringValue] length], 65535) << 16); }
- (void)_note:(NSString *)n call:(SEL)s { NSNotification *o = [NSNotification notificationWithName:n object:self]; if ([_delegate respondsToSelector:s]) [_delegate performSelector:s withObject:o]; [[NSNotificationCenter defaultCenter] postNotification:o]; }
// Keep incomplete edits (including invalid formatter input) separate from
// committed model actions. The desktop reports one change per edit.
- (NSUndoManager *)undoManager { return _fieldUndo ?: [super undoManager]; }
- (void)cancelOperation:(id)sender {
  if (!_fieldUndo) { [[self nextResponder] tryToPerform:_cmd with:sender]; return; }
  id original = [[_beforeEditing retain] autorelease];
  [self _endFieldUndo];
  [self setObjectValue:original];
  [self _note:NSControlTextDidEndEditingNotification call:@selector(controlTextDidEndEditing:)];
}
- (void)keyDown:(NSEvent *)event {
  if (_fieldUndo && [event keyCode] == 53) [self cancelOperation:self];
  else [super keyDown:event];
}
- (void)_gone {
  if (_editing && _window && _window->_closing) [self _endFieldUndo];
  [super _gone];
}
- (void)_restoreFieldValue:(id)value {
  [_fieldUndo registerUndoWithTarget:self selector:@selector(_restoreFieldValue:) object:_value];
  [self setObjectValue:value];
  control_text(self, TEXT_TEXT, [self stringValue]);
  [self _note:NSControlTextDidChangeNotification call:@selector(controlTextDidChange:)];
  if (_continuous) [self sendAction:_action to:_target];
}
- (BOOL)performKeyEquivalent:(NSEvent *)event {
  if (!_fieldUndo || [_window firstResponder] != self) return [super performKeyEquivalent:event];
  NSEventModifierFlags flags = [event modifierFlags];
  if ((flags & (NSEventModifierFlagCommand | NSEventModifierFlagOption | NSEventModifierFlagControl)) != NSEventModifierFlagCommand ||
      ![[[event charactersIgnoringModifiers] lowercaseString] isEqual:@"z"]) return [super performKeyEquivalent:event];
  if (flags & NSEventModifierFlagShift) [_fieldUndo redo]; else [_fieldUndo undo];
  return YES;
}
- (void)_used:(const Event *)e text:(NSString *)t {
  switch (e->v[0]) {
    case ACTION_FOCUS: focus_control(self); break;
    case ACTION_CHANGE: {
      _rejectedBlur = NO;
      if (!_editing) {
        _editing = YES;
        if (![self isKindOfClass:[NSSecureTextField class]]) {
          _beforeEditing = [_value retain];
          _fieldUndo = [NSUndoManager new];
          [_fieldUndo setGroupsByEvent:NO];
          [_fieldUndo setLevelsOfUndo:100];
        }
        [self _note:NSControlTextDidBeginEditingNotification call:@selector(controlTextDidBeginEditing:)];
      }
      if (![t isEqual:[self stringValue]]) {
        [_fieldUndo beginUndoGrouping];
        [_fieldUndo registerUndoWithTarget:self selector:@selector(_restoreFieldValue:) object:_value];
        [_fieldUndo endUndoGrouping];
        [self setObjectValue:t];
        [self _note:NSControlTextDidChangeNotification call:@selector(controlTextDidChange:)];
        if (_continuous) [self sendAction:_action to:_target];
      }
      break;
    }
    case ACTION_SUBMIT: case ACTION_BLUR:
      if (_editing) {
        id parsed = nil;
        BOOL formatted = _formatter && [_value isKindOfClass:[NSString class]];
        // An invalid edit stays available for correction. Do not send a
        // string to a target expecting the formatter's object type.
        if (formatted && ![_formatter getObjectValue:&parsed forString:_value errorDescription:NULL]) {
          _rejectedBlur = e->v[0] == ACTION_BLUR;
          return;
        }
        [self _endFieldUndo];
        if (formatted) [self setObjectValue:parsed];
        [self _note:NSControlTextDidEndEditingNotification call:@selector(controlTextDidEndEditing:)];
        [self _store];
      }
      if (e->v[0] == ACTION_SUBMIT) {
        if (_action) [self sendAction:_action to:_target];
        else if (_window) {
          // Native fields consume Return. Only after successful validation,
          // let the window try its default key equivalent.
          NSEvent *enter = [NSEvent keyEventWithType:NSEventTypeKeyDown location:NSZeroPoint
              modifierFlags:0 timestamp:0 windowNumber:[_window windowNumber] context:nil
              characters:@"\r" charactersIgnoringModifiers:@"\r" isARepeat:NO keyCode:36];
          [_window performKeyEquivalent:enter];
        }
      }
      break; }
}
@end
@implementation NSSecureTextField
- (void)_describe { control_set(self, SET_PASSWORD, 1); [super _describe]; }
@end
@implementation NSSearchField { NSMenu *_searches; NSString *_saved; }
- (void)dealloc { [_searches release]; [_saved release]; [super dealloc]; } - (NSMenu *)searchMenuTemplate { return _searches; } - (void)setSearchMenuTemplate:(NSMenu *)m { [_searches autorelease]; _searches = [m retain]; } - (NSString *)recentsAutosaveName { return _saved; } - (void)setRecentsAutosaveName:(NSString *)n { [_saved autorelease]; _saved = [n copy]; } - (BOOL)sendsWholeSearchString { return NO; } - (void)setSendsWholeSearchString:(BOOL)y { } - (BOOL)sendsSearchStringImmediately { return YES; } - (void)setSendsSearchStringImmediately:(BOOL)y { }
- (int)_part { return KIND_SEARCH; } - (NSSize)intrinsicContentSize { return NSMakeSize(-1, 24); }
@end

@implementation NSSlider { double _least, _most; }
- (id)initWithFrame:(NSRect)r { if ((self = [super initWithFrame:r])) { _most = 1; _continuous = YES; } return self; }
+ (id)sliderWithValue:(double)v minValue:(double)a maxValue:(double)b target:(id)t action:(SEL)s { NSSlider *r = [[[self alloc] initWithFrame:NSMakeRect(0, 0, 120, 24)] autorelease]; r->_least = a; r->_most = b; [r setTarget:t]; [r setAction:s]; [r setDoubleValue:v]; return r; }
- (double)minValue { return _least; } - (void)setMinValue:(double)v { _least = v; [self _show]; } - (double)maxValue { return _most; } - (void)setMaxValue:(double)v { _most = v; [self _show]; } - (void)setDoubleValue:(double)d { [super setDoubleValue:fmax(_least, fmin(_most, d))]; }
- (int)_part { return KIND_SLIDER; } - (void)_show { if (_most > _least) control_set(self, SET_STATE, lround(([self doubleValue] - _least) / (_most - _least) * 100)); } - (NSSize)intrinsicContentSize { return NSMakeSize(-1, 24); }
- (void)_used:(const Event *)e text:(NSString *)t { if (e->v[0] != ACTION_CHANGE) return; double d = _least + (_most - _least) * e->v[1] / 100.; [_value autorelease]; _value = [[NSNumber alloc] initWithDouble:d]; [self sendAction:_action to:_target]; }
@end
@implementation NSProgressIndicator (Drawing)
- (BOOL)_draws { return own(self, @selector(drawRect:), [NSProgressIndicator class]); } - (void)drawRect:(NSRect)r { if ([self style] == 1) return; double a = [self minValue], b = [self maxValue]; control_paint([self bounds], KIND_PROGRESS, b > a && ![self isIndeterminate] ? (int)lround(([self doubleValue] - a) / (b - a) * 100) : 0, 0, 0, NO); }
@end
@implementation NSBox (Drawing)
- (BOOL)_draws { return own(self, @selector(drawRect:), [NSBox class]); }
- (void)drawRect:(NSRect)r { NSUInteger t = [self boxType]; if (t == 4) { [[self fillColor] set]; if (![self isTransparent]) [[NSBezierPath bezierPathWithRoundedRect:[self bounds] xRadius:[self cornerRadius] yRadius:[self cornerRadius]] fill]; } else control_paint([self bounds], t == 2 ? KIND_DIVIDER : KIND_GROUP, 0, 0, 0, NO); }
@end
@implementation NSProgressIndicator { double _least, _most, _now; BOOL _endless, _stays, _runs, _flat; NSUInteger _style, _size; }
- (id)initWithFrame:(NSRect)r { if ((self = [super initWithFrame:r])) { _most = 100; _endless = _stays = YES; } return self; }
#define CHANGED(type, get, set, field) - (type)get { return field; } - (void)set:(type)v { field = v; [self _show]; }
CHANGED(double, minValue, setMinValue, _least) CHANGED(double, maxValue, setMaxValue, _most) CHANGED(double, doubleValue, setDoubleValue, _now) CHANGED(BOOL, isIndeterminate, setIndeterminate, _endless) CHANGED(BOOL, isDisplayedWhenStopped, setDisplayedWhenStopped, _stays) VALUE(NSUInteger, style, setStyle, _style) VALUE(NSUInteger, controlSize, setControlSize, _size)
- (void)startAnimation:(id)s { _runs = YES; [self _show]; } - (void)stopAnimation:(id)s { _runs = NO; [self _show]; } - (void)incrementBy:(double)d { [self setDoubleValue:_now + d]; } - (void)setUsesThreadedAnimation:(BOOL)y { }
// The frame around the bar is a matter of anyOS.
- (BOOL)isBezeled { return !_flat; } - (void)setBezeled:(BOOL)y { _flat = !y; }
- (int)_kind { return _style == 1 ? KIND_SPINNER : KIND_PROGRESS; } - (void)_describe { [self _show]; } - (void)_show { control_set(self, SET_VISIBLE, !_hidden && (_stays || _runs || !_endless)); if (_style != 1 && _most > _least) control_set(self, SET_STATE, _endless ? 0 : lround((_now - _least) / (_most - _least) * 100)); }
@end

// A box of the custom type is an area with a colour.
@implementation NSBox { NSString *_title; NSView *_inner; NSUInteger _type, _place, _borderType; NSColor *_fill, *_border; CGFloat _radius, _width; NSSize _margins; BOOL _clear; }
VALUE(CGFloat, cornerRadius, setCornerRadius, _radius) VALUE(CGFloat, borderWidth, setBorderWidth, _width) VALUE(NSUInteger, borderType, setBorderType, _borderType) VALUE(NSSize, contentViewMargins, setContentViewMargins, _margins)
- (NSColor *)borderColor { return _border ? _border : [NSColor separatorColor]; } - (void)setBorderColor:(NSColor *)c { [_border autorelease]; _border = [c copy]; }
- (NSColor *)fillColor { return _fill ? _fill : [NSColor clearColor]; } - (void)setFillColor:(NSColor *)c { [_fill autorelease]; _fill = [c copy]; [self _describe]; } - (BOOL)isTransparent { return _clear; } - (void)setTransparent:(BOOL)y { _clear = y; [self _describe]; }
- (void)_describe { if (_type == 4) control_set(self, SET_COLOR, _clear ? 0 : argb([self fillColor])); }
- (void)setBoxType:(NSUInteger)t { if (t == _type) return; BOOL there = _number != 0; if (there) [self _forget]; _type = t; if (_inner && t == 4) [_inner setFrame:NSMakeRect(0, 0, _frame.size.width, _frame.size.height)]; if (there) [self _realize]; } - (NSUInteger)boxType { return _type; }
- (id)initWithCoder:(NSCoder *)c { if ((self = [super initWithCoder:c])) { _type = (NSUInteger)[c decodeIntegerForKey:@"NSBoxType"]; _place = (NSUInteger)[c decodeIntegerForKey:@"NSTitlePosition"]; NSCell *t = [c decodeObjectForKey:@"NSTitleCell"]; [self setTitle:_place && [t isKindOfClass:[NSCell class]] ? [t stringValue] : @""]; NSView *v = [c decodeObjectForKey:@"NSContentView"]; if (v) { [_inner removeFromSuperview]; [_inner release]; _inner = [v retain]; } } return self; }
- (id)initWithFrame:(NSRect)r { if ((self = [super initWithFrame:r])) { _title = @"Box"; NSView *v = [[[NSView alloc] init] autorelease]; [self setContentView:v]; } return self; } - (void)dealloc { [_title release]; [_inner release]; [_fill release]; [_border release]; [super dealloc]; }
- (NSString *)title { return _title; } - (void)setTitle:(NSString *)t { [_title autorelease]; _title = [t copy]; control_text(self, TEXT_TEXT, _place ? t : @""); }  - (NSUInteger)titlePosition { return _place; } - (void)setTitlePosition:(NSUInteger)p { _place = p; }
- (NSView *)contentView { return _inner; } - (void)setContentView:(NSView *)v { if (v == _inner) return; [_inner removeFromSuperview]; [_inner release]; _inner = [v retain]; if (!v) return; [v setAutoresizingMask:NSViewWidthSizable | NSViewHeightSizable]; [v setFrame:_type == 4 ? NSMakeRect(0, 0, _frame.size.width, _frame.size.height) : NSInsetRect(NSMakeRect(0, 0, _frame.size.width, fmax(0, _frame.size.height - 16)), 8, 6)]; [self addSubview:v]; }
- (int)_kind { return _type == 2 ? KIND_DIVIDER : _type == 4 ? KIND_VIEW : KIND_GROUP; } - (NSString *)_startText { return _title; }
// As large as what lies in it, with the edge that it has now.
- (void)sizeToFit {
  NSRect all = NSZeroRect; for (NSView *v in [_inner subviews]) all = NSUnionRect(all, [v frame]); if (NSIsEmptyRect(all)) return;
  const NSSize in = [_inner frame].size; [self setFrameSize:NSMakeSize(NSMaxX(all) + _frame.size.width - in.width, NSMaxY(all) + _frame.size.height - in.height)];
}
@end

// ---- Messages
