// Places in a text for screen readers: bytes that only the program understands.
#import <Foundation/Foundation.h>
@interface MXETextMarker : NSObject { @public NSData *_bytes; }
@end
@implementation MXETextMarker
- (BOOL)isEqual:(id)o { return [o isKindOfClass:[MXETextMarker class]] && [_bytes isEqual:((MXETextMarker *)o)->_bytes]; }
- (NSUInteger)hash { return [_bytes hash]; }
- (void)dealloc { [_bytes release]; [super dealloc]; }
@end
@interface MXETextMarkerRange : NSObject { @public MXETextMarker *_start, *_end; }
@end
@implementation MXETextMarkerRange
- (BOOL)isEqual:(id)o { return [o isKindOfClass:[MXETextMarkerRange class]] && [_start isEqual:((MXETextMarkerRange *)o)->_start] && [_end isEqual:((MXETextMarkerRange *)o)->_end]; }
- (NSUInteger)hash { return [_start hash] * 31 + [_end hash]; }
- (void)dealloc { [_start release]; [_end release]; [super dealloc]; }
@end
CFTypeRef AXTextMarkerCreate(CFAllocatorRef a, const UInt8 *bytes, CFIndex n) { MXETextMarker *m = [[MXETextMarker alloc] init]; m->_bytes = [[NSData alloc] initWithBytes:bytes length:(NSUInteger)n]; return m; }
CFIndex AXTextMarkerGetLength(CFTypeRef m) { return m ? (CFIndex)[((MXETextMarker *)m)->_bytes length] : 0; }
const UInt8 *AXTextMarkerGetBytePtr(CFTypeRef m) { return m ? [((MXETextMarker *)m)->_bytes bytes] : NULL; }
CFTypeRef AXTextMarkerRangeCreate(CFAllocatorRef a, CFTypeRef start, CFTypeRef end) { MXETextMarkerRange *r = [[MXETextMarkerRange alloc] init]; r->_start = [(id)start retain]; r->_end = [(id)end retain]; return r; }
CFTypeRef AXTextMarkerRangeCopyStartMarker(CFTypeRef r) { return r ? [((MXETextMarkerRange *)r)->_start retain] : NULL; }
CFTypeRef AXTextMarkerRangeCopyEndMarker(CFTypeRef r) { return r ? [((MXETextMarkerRange *)r)->_end retain] : NULL; }
// Objects share one number; no CF object has it, so a check only tells that it is one.
CFTypeID AXTextMarkerRangeGetTypeID(void) { NSObject *o = [[NSObject alloc] init]; CFTypeID t = CFGetTypeID(o); [o release]; return t; }
CFTypeID AXTextMarkerGetTypeID(void) { return AXTextMarkerRangeGetTypeID(); }
