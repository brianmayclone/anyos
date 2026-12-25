// Programs do not have to wait for each other to use a file: the work starts at once.
#import <Foundation/Foundation.h>
@interface NSFileCoordinator : NSObject @end
@implementation NSFileCoordinator { id _who; }
+ (void)addFilePresenter:(id)p { } + (void)removeFilePresenter:(id)p { } + (NSArray *)filePresenters { return [NSArray array]; }
- (id)initWithFilePresenter:(id)p { if ((self = [super init])) _who = [[[NSUUID UUID] UUIDString] copy]; return self; } - (id)init { return [self initWithFilePresenter:nil]; } - (void)dealloc { [_who release]; [super dealloc]; }
- (NSString *)purposeIdentifier { return _who; } - (void)setPurposeIdentifier:(NSString *)s { [_who autorelease]; _who = [s copy]; } - (void)cancel { }
- (void)coordinateReadingItemAtURL:(NSURL *)u options:(NSUInteger)o error:(NSError **)e byAccessor:(void (^)(NSURL *))b { b(u); }
- (void)coordinateWritingItemAtURL:(NSURL *)u options:(NSUInteger)o error:(NSError **)e byAccessor:(void (^)(NSURL *))b { b(u); }
- (void)coordinateReadingItemAtURL:(NSURL *)u options:(NSUInteger)o writingItemAtURL:(NSURL *)v options:(NSUInteger)p error:(NSError **)e byAccessor:(void (^)(NSURL *, NSURL *))b { b(u, v); }
- (void)coordinateWritingItemAtURL:(NSURL *)u options:(NSUInteger)o writingItemAtURL:(NSURL *)v options:(NSUInteger)p error:(NSError **)e byAccessor:(void (^)(NSURL *, NSURL *))b { b(u, v); }
- (void)itemAtURL:(NSURL *)u willMoveToURL:(NSURL *)v { } - (void)itemAtURL:(NSURL *)u didMoveToURL:(NSURL *)v { }
@end
