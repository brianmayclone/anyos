// The little of Carbon that programs still use.
#import <AppKit/AppKit.h>
UInt32 GetCurrentKeyModifiers(void) { NSEventModifierFlags f = [NSEvent modifierFlags]; return (f & NSEventModifierFlagCommand ? 0x100 : 0) | (f & NSEventModifierFlagShift ? 0x200 : 0) | (f & NSEventModifierFlagCapsLock ? 0x400 : 0) | (f & NSEventModifierFlagOption ? 0x800 : 0) | (f & NSEventModifierFlagControl ? 0x1000 : 0); }
// A bit for each key, the lowest of a byte first.
extern void MXEKeysHeld(uint8_t out[16]); void GetKeys(uint8_t keys[16]) { MXEKeysHeld(keys); }
UInt32 GetCurrentEventKeyModifiers(void) { return GetCurrentKeyModifiers(); }

// The keyboard belongs to the desktop. Programs see the layout that is in use.
const CFStringRef kTISPropertyInputSourceID = CFSTR("TISPropertyInputSourceID"), kTISPropertyLocalizedName = CFSTR("TISPropertyLocalizedName"), kTISPropertyInputSourceLanguages = CFSTR("TISPropertyInputSourceLanguages"),
    kTISPropertyUnicodeKeyLayoutData = CFSTR("TISPropertyUnicodeKeyLayoutData"), kTISNotifySelectedKeyboardInputSourceChanged = CFSTR("AppleSelectedInputSourcesChangedNotification");
typedef struct { uint32_t number; uint16_t layer[4][128]; } Keys; extern Keys MXEKeys; // of AppKit
// The layout as `UCKeyboardLayout`: which table belongs to the modifiers, then
// the characters of each table by the number of the key.
static NSData *layout_data(void) {
  enum { TABLES = 7, KEYS = 128 }; static const struct { uint8_t key; UniChar c; } fixed[] = {{36, 13}, {48, 9}, {51, 8}, {53, 27}, {76, 3}, {114, 5}, {115, 1}, {116, 11}, {117, 127}, {119, 4}, {121, 12}, {123, 28}, {124, 29}, {125, 31}, {126, 30}, {65, '.'}, {67, '*'}, {69, '+'}, {71, 27}, {75, '/'}, {78, '-'}, {81, '='}, {82, '0'}, {83, '1'}, {84, '2'}, {85, '3'}, {86, '4'}, {87, '5'}, {88, '6'}, {89, '7'}, {91, '8'}, {92, '9'}};
  struct { uint16_t format, version; uint32_t features, types, first, last, modifiers, characters, states, terminators, sequences;
    struct { uint16_t format, normal; uint32_t count; uint8_t table[256]; } mods; struct { uint16_t format, size; uint32_t count, at[TABLES]; } index; UniChar table[TABLES][KEYS]; struct { uint16_t format, count; } none; } d = {.format = 0x1002, .version = 0x100, .types = 1, .last = 0xffffffff};
#define AT(field) (uint32_t)((char *)&d.field - (char *)&d)
  d.modifiers = AT(mods); d.characters = AT(index); d.states = AT(none); d.none.format = 0x5001; d.mods.format = 0x3001; d.mods.count = 256; d.index.format = 0x4001; d.index.size = KEYS; d.index.count = TABLES;
  // Plain, Shift, caps lock, Option, Shift and Option, Control, Command.
  for (int m = 0; m < 256; m++) { BOOL shift = m & 0x22, option = m & 0x48; d.mods.table[m] = m & 0x90 ? 5 : option ? shift ? 4 : 3 : m & 1 ? 6 : shift ? 1 : m & 4 ? 2 : 0; }
  for (int t = 0; t < TABLES; t++) { d.index.at[t] = AT(table[t]); for (int k = 0; k < KEYS; k++) {
    UniChar low = MXEKeys.layer[0][k], high = MXEKeys.layer[1][k], c = t == 1 ? high : t == 3 ? MXEKeys.layer[2][k] : t == 4 ? MXEKeys.layer[3][k] : low;
    if (t == 2 && high && [[NSString stringWithCharacters:&high length:1] isEqual:[[NSString stringWithCharacters:&low length:1] uppercaseString]]) c = high;
    if (!c) c = low; for (size_t i = 0; !c && i < sizeof fixed / sizeof *fixed; i++) if (fixed[i].key == k) c = fixed[i].c;
    if (t == 5 && c >= '@' && c < 0x7f) c &= 31; d.table[t][k] = c ? c : 0xffff; } }
  return [NSData dataWithBytes:&d length:sizeof d];
}
extern void MXEDescribeSource(CFMutableDictionaryRef d);
static CFTypeRef layout(void) {
  static const struct { NSString *code, *name; } known[] = {{@"en-US", @"U.S."}, {@"de-DE", @"German"}, {@"de-CH", @"Swiss German"}, {@"fr-FR", @"French"}, {@"pl-PL", @"Polish"}};
  static NSDictionary *d; static uint32_t number; CFTypeRef r;
  @synchronized([NSApplication class]) {
    if (!d || number != MXEKeys.number) { [d release]; number = MXEKeys.number; uint32_t n = number < sizeof known / sizeof *known ? number : 0; d = [[NSMutableDictionary alloc] initWithObjectsAndKeys:[@"org.anyos.keylayout." stringByAppendingString:known[n].code], (id)kTISPropertyInputSourceID, known[n].name, (id)kTISPropertyLocalizedName, [NSArray arrayWithObject:[known[n].code substringToIndex:2]], (id)kTISPropertyInputSourceLanguages, layout_data(), (id)kTISPropertyUnicodeKeyLayoutData, nil]; MXEDescribeSource((CFMutableDictionaryRef)d); }
    r = CFRetain((CFTypeRef)d);
  }
  return r;
}
CFTypeRef TISCopyCurrentKeyboardInputSource(void) { return layout(); }
CFTypeRef TISCopyCurrentASCIICapableKeyboardInputSource(void) { return layout(); }
CFTypeRef TISCopyCurrentKeyboardLayoutInputSource(void) { return layout(); }
CFTypeRef TISCopyInputSourceForLanguage(CFStringRef l) { return layout(); }
void *TISGetInputSourceProperty(CFTypeRef s, CFStringRef k) { return s ? (void *)CFDictionaryGetValue((CFDictionaryRef)s, k) : NULL; }
OSStatus TISSelectInputSource(CFTypeRef s) { return 0; }
CFArrayRef TISCreateInputSourceList(CFDictionaryRef p, Boolean all) { CFTypeRef l = layout(); CFArrayRef a = CFArrayCreate(NULL, &l, 1, &kCFTypeArrayCallBacks); CFRelease(l); return a; } CFTypeRef TISCopyInputMethodKeyboardLayoutOverride(void) { return NULL; } UInt8 LMGetKbdType(void) { return 40; }

// Events of the Carbon kind never come. Keys for the whole desktop cannot be had yet, which a program learns.
void *GetApplicationEventTarget(void) { static int t; return &t; } void *GetEventDispatcherTarget(void) { return GetApplicationEventTarget(); } OSStatus InstallEventHandler(void *t, void *f, unsigned long n, const void *l, void *x, void **out) { static int h; if (out) *out = &h; return 0; } OSStatus RemoveEventHandler(void *h) { return 0; }
OSStatus GetEventParameter(void *e, UInt32 n, UInt32 t, UInt32 *was, unsigned long room, unsigned long *size, void *out) { return -9870; } UInt32 GetEventClass(void *e) { return 0; } UInt32 GetEventKind(void *e) { return 0; }
OSStatus RegisterEventHotKey(UInt32 k, UInt32 m, UInt64 id, void *t, UInt32 o, void **out) { if (out) *out = NULL; return -9878; } OSStatus UnregisterEventHotKey(void *h) { return 0; } OSStatus EnableSecureEventInput(void) { return 0; } OSStatus DisableSecureEventInput(void) { return 0; } Boolean IsSecureEventInputEnabled(void) { return false; }
// Dock and menu bar stay as the desktop shows them.
OSStatus SetSystemUIMode(UInt32 mode, UInt32 options) { return mode > 4 ? -50 : 0; }

// ---- Parts of the interface that toolkits draw themselves, in the colors of the desktop.
// Coordinates grow down (orientation 0) or up; for these simple shapes both look the same.
typedef struct { UInt32 version, kind, state; Boolean focused; } FrameInfo; typedef struct { UInt32 version; UInt16 kind, state; } ItemInfo;
static void paint(CGContextRef c, CGRect r, NSColor *k) { CGContextSaveGState(c); CGContextSetFillColorWithColor(c, [k CGColor]); CGContextFillRect(c, r); CGContextRestoreGState(c); }
OSStatus GetThemeMetric(UInt32 which, SInt32 *out) { static const SInt32 known[] = {15, 11, 18, 18, 4, 1, 1, 3, 1, 0, 21, 16, 0, 20, 20, 3, 14, 14, 20, 20, 16, 12, 12, 23, 20, 17}; if (!out) return -50; if (which >= sizeof known / sizeof *known) { *out = 0; return -30560; } *out = known[which]; return 0; }
// Appearance assigns separate ranges to general fonts and window controls.
// Current-port and caller-specified fonts have no fixed Core Text role.
CTFontUIFontType HIThemeGetUIFontType(UInt16 font) {
  static const CTFontUIFontType general[] = {
    kCTFontUIFontSystem, kCTFontUIFontSmallSystem, kCTFontUIFontSmallEmphasizedSystem,
    kCTFontUIFontViews, kCTFontUIFontEmphasizedSystem, kCTFontUIFontApplication,
    kCTFontUIFontLabel, kCTFontUIFontSystemDetail, kCTFontUIFontEmphasizedSystemDetail
  };
  static const CTFontUIFontType controls[] = {
    kCTFontUIFontMenuTitle, kCTFontUIFontMenuItem, kCTFontUIFontMenuItemMark,
    kCTFontUIFontMenuItemCmdKey, kCTFontUIFontWindowTitle, kCTFontUIFontPushButton,
    kCTFontUIFontUtilityWindowTitle, kCTFontUIFontAlertHeader, kCTFontUIFontToolbar,
    kCTFontUIFontMiniSystem
  };
  if (font < sizeof general / sizeof *general) return general[font];
  if (font >= 100 && font < 100 + sizeof controls / sizeof *controls) return controls[font - 100];
  return kCTFontUIFontNone;
}

OSStatus HIThemeDrawFrame(const CGRect *r, const FrameInfo *i, CGContextRef c, UInt32 o) { if (!r || !i || !c) return -50; CGContextSaveGState(c); CGContextSetStrokeColorWithColor(c, [(i->focused ? [NSColor keyboardFocusIndicatorColor] : [NSColor separatorColor]) CGColor]); CGContextStrokeRectWithWidth(c, CGRectInset(*r, .5, .5), 1); CGContextRestoreGState(c); return 0; }
OSStatus HIThemeDrawMenuBackground(const CGRect *r, const void *i, CGContextRef c, UInt32 o) { if (!r || !c) return -50; paint(c, *r, [NSColor windowBackgroundColor]); return 0; }
// Logical points. Reserve the same side insets used by the label rectangle
// and the desktop menu's icon and submenu columns when requested.
enum { MenuInset = 4, MenuArrow = 16, MenuIcon = 24, MenuSeparator = 9 };
OSStatus GetThemeMenuItemExtra(UInt16 kind, SInt16 *height, SInt16 *width) {
  UInt16 item = kind & 0xff;
  if (!height || !width || item > 3) return -50;
  *height = 0;
  *width = 2 * MenuInset;
  if (item == 1) *width += MenuArrow;
  if (item < 2 && (kind & 0x8000)) *width += MenuIcon;
  return 0;
}
OSStatus GetThemeMenuSeparatorHeight(SInt16 *height) {
  if (!height) return -50;
  *height = MenuSeparator;
  return 0;
}
OSStatus HIThemeDrawMenuItem(const CGRect *menu, const CGRect *r, const ItemInfo *i, CGContextRef c, UInt32 o, CGRect *label) { if (!r || !i || !c) return -50; if (i->state == 1) paint(c, *r, [NSColor selectedContentBackgroundColor]); if (label) *label = CGRectInset(*r, MenuInset, 0); return 0; }
OSStatus HIThemeDrawTextBox(CFTypeRef s, const CGRect *r, void *i, CGContextRef c, UInt32 o) { return -50; }
// Splitters, the ring around what has the keyboard, and bars that show how far something is.
typedef struct { UInt32 version; UInt16 kind; CGRect bounds; SInt32 least, most, value; UInt32 reserved; UInt16 attributes; UInt8 enabled, filler; } TrackInfo;
OSStatus HIThemeDrawBackground(const CGRect *r, const void *i, CGContextRef c, UInt32 o) { if (!r || !i || !c) return -50; paint(c, *r, [NSColor windowBackgroundColor]); return 0; }
OSStatus HIThemeDrawPaneSplitter(const CGRect *r, const void *i, CGContextRef c, UInt32 o) { if (!r || !i || !c) return -50; paint(c, *r, [NSColor separatorColor]); return 0; }
OSStatus HIThemeDrawFocusRect(const CGRect *r, Boolean y, CGContextRef c, UInt32 o) { if (!r || !c) return -50; if (!y) return 0; CGContextSaveGState(c); CGContextSetStrokeColorWithColor(c, [[NSColor keyboardFocusIndicatorColor] CGColor]); CGContextStrokeRectWithWidth(c, CGRectInset(*r, -1.5, -1.5), 3); CGContextRestoreGState(c); return 0; }
OSStatus HIThemeBrushCreateCGColor(SInt16 brush, CGColorRef *out) { if (!out) return -50; *out = CGColorRetain([(brush < 0 ? [NSColor selectedContentBackgroundColor] : [NSColor windowBackgroundColor]) CGColor]); return 0; }
OSStatus HIThemeDrawTrack(const TrackInfo *i, const CGRect *ghost, CGContextRef c, UInt32 o) {
  if (!i || !c) return -50;
  CGRect r = i->bounds, part = r; const BOOL lying = i->attributes & 1; const double all = (double)i->most - i->least, share = all > 0 ? MIN(1, MAX(0, (i->value - (double)i->least) / all)) : 0;
  if (lying) part.size.width *= share; else { part.size.height *= share; if (!o) part.origin.y += r.size.height - part.size.height; }
  paint(c, r, [NSColor separatorColor]); paint(c, part, i->enabled == 1 ? [NSColor controlAccentColor] : [NSColor tertiaryLabelColor]); return 0;
}
double GetCurrentEventTime(void) { return [[NSProcessInfo processInfo] systemUptime]; } double GetEventTime(void *e) { return GetCurrentEventTime(); }
UInt32 GetCurrentEventButtonState(void) { return (UInt32)[NSEvent pressedMouseButtons]; }
// The queue of these events is therefore empty.
void *GetMainEventQueue(void) { static int q; return &q; } void *RetainEvent(void *e) { return e; } void ReleaseEvent(void *e) { }
OSStatus ReceiveNextEvent(unsigned long n, const void *kinds, double wait, Boolean take, void **out) { enum { TIMED_OUT = -9875 }; if (out) *out = NULL; return TIMED_OUT; }
UInt8 LMGetKbdLast(void) { return LMGetKbdType(); }
