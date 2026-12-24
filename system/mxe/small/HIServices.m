// Pasteboards by functions, and what programs ask before they control others.
#import <AppKit/AppKit.h>
const CFStringRef kAXTrustedCheckOptionPrompt = CFSTR("AXTrustedCheckOptionPrompt"), kPasteboardClipboard = CFSTR("com.apple.pasteboard.clipboard"), kPasteboardFind = CFSTR("com.apple.pasteboard.find");
Boolean AXIsProcessTrustedWithOptions(CFDictionaryRef o) { return false; } Boolean AXIsProcessTrusted(void) { return false; } Boolean AXAPIEnabled(void) { return false; }
enum { WRONG = -25130, NOTHING = -25133, NO_ITEM = -25131 };
// One item, as our pasteboards have. Data that a program promises is asked for when somebody wants it.
@interface MXEPasteboard : NSObject { @public NSPasteboard *_board; NSInteger _count; void *_item; OSStatus (*_keeper)(CFTypeRef, void *, CFStringRef, void *); void *_info; NSMutableArray *_promised; NSString *_name; }
@end
@implementation MXEPasteboard
- (void)dealloc { [_board release]; [_promised release]; [_name release]; [super dealloc]; }
@end
#define B(p) ((MXEPasteboard *)(p))
OSStatus PasteboardCreate(CFStringRef n, CFTypeRef *out) { if (!out) return -50; MXEPasteboard *p = [[MXEPasteboard alloc] init]; NSString *s = n ? (id)n : [[NSUUID UUID] UUIDString]; p->_name = [s copy]; p->_board = [([s isEqual:(id)kPasteboardClipboard] || [s isEqual:NSPasteboardNameGeneral] ? [NSPasteboard generalPasteboard] : [NSPasteboard pasteboardWithName:s]) retain]; p->_count = [p->_board changeCount]; p->_promised = [[NSMutableArray alloc] init]; *out = (CFTypeRef)p; return 0; }
OSStatus PasteboardCopyName(CFTypeRef p, CFStringRef *out) { if (!p || !out) return WRONG; *out = (CFStringRef)[B(p)->_name copy]; return 0; }
UInt32 PasteboardSynchronize(CFTypeRef p) { if (!p) return 0; NSInteger n = [B(p)->_board changeCount]; BOOL changed = n != B(p)->_count; if (changed) { B(p)->_count = n; B(p)->_item = NULL; [B(p)->_promised removeAllObjects]; } return changed ? 1 : 2; } // modified, or still ours
OSStatus PasteboardClear(CFTypeRef p) { if (!p) return WRONG; [B(p)->_promised removeAllObjects]; B(p)->_item = NULL; B(p)->_count = [B(p)->_board clearContents]; return 0; }
OSStatus PasteboardSetPromiseKeeper(CFTypeRef p, void *f, void *info) { if (!p) return WRONG; B(p)->_keeper = f; B(p)->_info = info; return 0; }
static void promise(MXEPasteboard *p, NSString *f) { if (![p->_promised containsObject:f]) return; [f retain]; [p->_promised removeObject:f]; if (p->_keeper) p->_keeper((CFTypeRef)p, p->_item, (CFStringRef)f, p->_info); [f release]; }
OSStatus PasteboardResolvePromises(CFTypeRef p) { if (!p) return WRONG; for (NSString *f in [[B(p)->_promised copy] autorelease]) promise(B(p), f); return 0; }
// Text goes to the desktop at once, as other programs do not ask back.
OSStatus PasteboardPutItemFlavor(CFTypeRef p, void *item, CFStringRef f, CFDataRef d, UInt32 flags) { if (!p || !f) return WRONG; if (B(p)->_item && B(p)->_item != item) return 0; B(p)->_item = item; if (!d) { if (![B(p)->_promised containsObject:(id)f]) [B(p)->_promised addObject:(id)f]; if (CFEqual(f, CFSTR("public.utf8-plain-text"))) promise(B(p), (id)f); return 0; } [B(p)->_board setData:(id)d forType:(id)f]; B(p)->_count = [B(p)->_board changeCount]; return 0; }
static NSArray *types(MXEPasteboard *p) { NSMutableArray *a = [NSMutableArray arrayWithArray:[p->_board types]]; for (id f in p->_promised) if (![a containsObject:f]) [a addObject:f]; return a; }
OSStatus PasteboardGetItemCount(CFTypeRef p, unsigned long *n) { if (!p || !n) return WRONG; *n = [types(B(p)) count] ? 1 : 0; return 0; }
OSStatus PasteboardGetItemIdentifier(CFTypeRef p, long i, void **out) { if (!p || i != 1 || !out) return NO_ITEM; *out = B(p)->_item ? B(p)->_item : (void *)1; return 0; }
OSStatus PasteboardCopyItemFlavors(CFTypeRef p, void *item, CFArrayRef *out) { if (!p || !out) return WRONG; *out = (CFArrayRef)[types(B(p)) copy]; return 0; }
OSStatus PasteboardGetItemFlavorFlags(CFTypeRef p, void *item, CFStringRef f, UInt32 *out) { if (!p || !out) return WRONG; *out = [B(p)->_promised containsObject:(id)f] ? 0x200 : 0; return [types(B(p)) containsObject:(id)f] ? 0 : NOTHING; }
OSStatus PasteboardCopyItemFlavorData(CFTypeRef p, void *item, CFStringRef f, CFDataRef *out) { if (!p || !out) return WRONG; *out = NULL; promise(B(p), (id)f); NSData *d = [B(p)->_board dataForType:(id)f]; if (!d) return NOTHING; *out = (CFDataRef)[d copy]; return 0; }
OSStatus PlotIconRefInContext(CGContextRef c, const CGRect *r, SInt16 a, SInt16 t, const void *l, UInt32 f, void *i) { return -50; }
// Programs that start without a bundle ask for a place in the Dock this way.
OSStatus TransformProcessType(const void *who, UInt32 kind) { NSApplicationActivationPolicy p = kind == 1 ? NSApplicationActivationPolicyRegular : kind == 4 ? NSApplicationActivationPolicyAccessory : NSApplicationActivationPolicyProhibited; return [[NSApplication sharedApplication] setActivationPolicy:p] ? 0 : -50; }
