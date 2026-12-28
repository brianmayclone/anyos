// Pictures and other things in a text. A text keeps them. They are not drawn between its letters yet.
#import "kit.h"
@interface NSTextAttachmentCell : NSCell @property (nonatomic, assign) id attachment; @end
@implementation NSTextAttachmentCell
- (NSSize)cellSize { NSImage *i = [self image]; return i ? [i size] : NSZeroSize; }
- (NSPoint)cellBaselineOffset { return NSZeroPoint; }
- (NSRect)cellFrameForTextContainer:(id)c proposedLineFragment:(NSRect)l glyphPosition:(NSPoint)p characterIndex:(NSUInteger)i { NSRect r; r.origin = [self cellBaselineOffset]; r.size = [self cellSize]; return r; }
- (void)drawWithFrame:(NSRect)r inView:(NSView *)v { [[self image] drawInRect:r]; }
- (void)drawWithFrame:(NSRect)r inView:(NSView *)v characterIndex:(NSUInteger)i { [self drawWithFrame:r inView:v]; }
- (void)drawWithFrame:(NSRect)r inView:(NSView *)v characterIndex:(NSUInteger)i layoutManager:(id)m { [self drawWithFrame:r inView:v characterIndex:i]; }
- (BOOL)wantsToTrackMouse { return NO; }
@end
@interface NSTextAttachment : NSObject { id _wrapper, _cell; } @property (nonatomic, copy) NSData *contents; @property (nonatomic, copy) NSString *fileType; @property (nonatomic, retain) NSImage *image; @property (nonatomic) NSRect bounds; @end
@implementation NSTextAttachment
- (id)initWithFileWrapper:(id)w { if ((self = [super init])) _wrapper = [w retain]; return self; }
- (id)initWithData:(NSData *)d ofType:(NSString *)t { if ((self = [super init])) { _contents = [d copy]; _fileType = [t copy]; } return self; }
- (void)dealloc { if ([_cell respondsToSelector:@selector(setAttachment:)]) [_cell setAttachment:nil]; [_wrapper release]; [_cell release]; [_contents release]; [_fileType release]; [_image release]; [super dealloc]; }
- (id)fileWrapper { return _wrapper; } - (void)setFileWrapper:(id)w { [w retain]; [_wrapper release]; _wrapper = w; }
- (void)setAttachmentCell:(id)c { [c retain]; [_cell release]; _cell = c; if ([c respondsToSelector:@selector(setAttachment:)]) [c setAttachment:self]; }
- (id)attachmentCell { if (!_cell && _image) { NSTextAttachmentCell *c = [[NSTextAttachmentCell alloc] init]; [c setImage:_image]; [self setAttachmentCell:c]; [c release]; } return _cell; }
@end
@implementation NSAttributedString (MXEAttachment)
+ (NSAttributedString *)attributedStringWithAttachment:(NSTextAttachment *)a { unichar c = 0xfffc; return [[[NSAttributedString alloc] initWithString:[NSString stringWithCharacters:&c length:1] attributes:[NSDictionary dictionaryWithObject:a forKey:@"NSAttachment"]] autorelease]; }
@end
