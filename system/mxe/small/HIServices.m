// Pasteboards by functions, and what programs ask before they control others.
#import <AppKit/AppKit.h>
#import "../appkit/pasteboard.h"
const CFStringRef kAXTrustedCheckOptionPrompt = CFSTR("AXTrustedCheckOptionPrompt"), kPasteboardClipboard = CFSTR("com.apple.pasteboard.clipboard"), kPasteboardFind = CFSTR("com.apple.pasteboard.find");
Boolean AXIsProcessTrustedWithOptions(CFDictionaryRef o) { return false; } Boolean AXIsProcessTrusted(void) { return false; } Boolean AXAPIEnabled(void) { return false; }
enum { WRONG = -25130, NOTHING = -25133, NO_ITEM = -25131 };
// Items have identifiers that the program chooses, those of others a number.
@interface MXEPasteboard : NSObject { @public NSPasteboard *_board; NSInteger _count; NSMutableArray *_ids; OSStatus (*_keeper)(CFTypeRef, void *, CFStringRef, void *); void *_info; NSString *_name; }
@end
@implementation MXEPasteboard
// Nobody can ask the program any more.
- (void)dealloc { if ([_ids count] && [_board changeCount] == _count) for (NSPasteboardItem *i in [_board pasteboardItems]) [i _breakPromises]; [_board release]; [_ids release]; [_name release]; [super dealloc]; }
@end
#define B(p) ((MXEPasteboard *)(p))
static NSPasteboardItem *item(MXEPasteboard *p, void *id) { NSArray *a = [p->_board pasteboardItems]; NSUInteger n = [p->_ids count] ? [p->_ids indexOfObject:[NSValue valueWithPointer:id]] : (NSUInteger)id - 1; return n < [a count] ? [a objectAtIndex:n] : nil; }
OSStatus PasteboardCreate(CFStringRef n, CFTypeRef *out) { if (!out) return -50; MXEPasteboard *p = [[MXEPasteboard alloc] init]; NSString *s = n ? (id)n : [[NSUUID UUID] UUIDString]; p->_name = [s copy]; p->_board = [([s isEqual:(id)kPasteboardClipboard] ? [NSPasteboard generalPasteboard] : [NSPasteboard pasteboardWithName:s]) retain]; p->_count = [p->_board changeCount]; p->_ids = [[NSMutableArray alloc] init]; *out = (CFTypeRef)p; return 0; }
OSStatus PasteboardCopyName(CFTypeRef p, CFStringRef *out) { if (!p || !out) return WRONG; *out = (CFStringRef)[B(p)->_name copy]; return 0; }
UInt32 PasteboardSynchronize(CFTypeRef p) { if (!p) return 0; NSInteger n = [B(p)->_board changeCount]; BOOL changed = n != B(p)->_count; if (changed) { B(p)->_count = n; [B(p)->_ids removeAllObjects]; } return changed ? 1 : 2; } // modified, or still ours
OSStatus PasteboardClear(CFTypeRef p) { if (!p) return WRONG; [B(p)->_ids removeAllObjects]; B(p)->_count = [B(p)->_board clearContents]; return 0; }
OSStatus PasteboardSetPromiseKeeper(CFTypeRef p, void *f, void *info) { if (!p) return WRONG; B(p)->_keeper = f; B(p)->_info = info; return 0; }
OSStatus PasteboardResolvePromises(CFTypeRef p) { if (!p) return WRONG; if ([B(p)->_ids count]) for (NSPasteboardItem *i in [B(p)->_board pasteboardItems]) for (NSString *t in [i types]) [i dataForType:t]; return 0; }
// Text goes to the desktop at once, as other programs do not ask back.
OSStatus PasteboardPutItemFlavor(CFTypeRef p, void *id, CFStringRef f, CFDataRef d, UInt32 flags) {
  MXEPasteboard *b = B(p); if (!b || !f) return WRONG; NSValue *k = [NSValue valueWithPointer:id]; if (![b->_ids containsObject:k]) [b->_ids addObject:k]; NSPasteboardItem *i = [b->_board _item:[b->_ids indexOfObject:k]]; b->_count = [b->_board changeCount]; if (d) return [i setData:(NSData *)d forType:(NSString *)f] ? 0 : WRONG;
  [i _promise:^(NSString *t) { if (b->_keeper) b->_keeper((CFTypeRef)b, id, (CFStringRef)t, b->_info); } for:(NSString *)f]; if (b->_board == [NSPasteboard generalPasteboard] && CFEqual(f, CFSTR("public.utf8-plain-text"))) [i dataForType:(NSString *)f]; return 0;
}
OSStatus PasteboardGetItemCount(CFTypeRef p, unsigned long *n) { if (!p || !n) return WRONG; *n = [[B(p)->_board pasteboardItems] count]; return 0; }
OSStatus PasteboardGetItemIdentifier(CFTypeRef p, long i, void **out) { if (!p || i < 1 || !out || (NSUInteger)i > [[B(p)->_board pasteboardItems] count]) return NO_ITEM; NSArray *a = B(p)->_ids; *out = (NSUInteger)i <= [a count] ? [[a objectAtIndex:(NSUInteger)i - 1] pointerValue] : (void *)i; return 0; }
OSStatus PasteboardCopyItemFlavors(CFTypeRef p, void *id, CFArrayRef *out) { if (!p || !out) return WRONG; NSPasteboardItem *i = item(B(p), id); if (!i) return NO_ITEM; *out = (CFArrayRef)[[i types] retain]; return 0; }
OSStatus PasteboardGetItemFlavorFlags(CFTypeRef p, void *id, CFStringRef f, UInt32 *out) { if (!p || !out) return WRONG; NSPasteboardItem *i = item(B(p), id); if (!i) return NO_ITEM; *out = [i _isPromised:(NSString *)f] ? 0x200 : 0; return [[i types] containsObject:(NSString *)f] ? 0 : NOTHING; }
OSStatus PasteboardCopyItemFlavorData(CFTypeRef p, void *id, CFStringRef f, CFDataRef *out) { if (!p || !out) return WRONG; *out = NULL; NSData *d = [item(B(p), id) dataForType:(NSString *)f]; if (!d) return NOTHING; *out = (CFDataRef)[d copy]; return 0; }
OSStatus PlotIconRefInContext(CGContextRef c, const CGRect *r, SInt16 a, SInt16 t, const void *l, UInt32 f, void *i) { return -50; }
// Programs that start without a bundle ask for a place in the Dock this way,
// often before they make their own kind of NSApplication.
extern void _MXESetActivationPolicy(NSApplicationActivationPolicy);
OSStatus TransformProcessType(const void *who, UInt32 kind) { NSApplicationActivationPolicy p = kind == 1 ? NSApplicationActivationPolicyRegular : kind == 4 ? NSApplicationActivationPolicyAccessory : NSApplicationActivationPolicyProhibited; _MXESetActivationPolicy(p); return 0; }
// There is no magnifier that follows the insertion point.
Boolean UAZoomEnabled(void) { return false; }
OSStatus UAZoomChangeFocus(const CGRect *r, const CGRect *selected, UInt32 what) { return 0; }
OSStatus PasteboardSetPasteLocation(CFTypeRef p, CFURLRef u) { return p && u ? 0 : -50; } // promised files go where the receiver says
OSStatus SetApplicationIsDaemon(Boolean yes) { return 0; }
