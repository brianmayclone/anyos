// NSArchiver and NSUnarchiver, which programs still use for settings such as a
// colour. What they write is the format of NSKeyedArchiver: each program reads
// only its own settings. Files in the old format of a Mac are not read yet; like
// damaged ones they give nil.
#import <Foundation/Foundation.h>

@implementation NSArchiver
+ (NSData *)archivedDataWithRootObject:(id)o { return [NSKeyedArchiver archivedDataWithRootObject:o]; }
+ (BOOL)archiveRootObject:(id)o toFile:(NSString *)p { return [NSKeyedArchiver archiveRootObject:o toFile:p]; }
- (id)initForWritingWithMutableData:(NSMutableData *)d {
  if ((self = [super init])) {
    _to = [d retain];
    _archive = [[NSKeyedArchiver alloc] initForWritingWithMutableData:d];
  }
  return self;
}
- (void)dealloc { [_to release]; [_archive release]; [super dealloc]; }
- (NSMutableData *)archiverData { return _to; }
// The root is everything there is, so the archive ends with it.
- (void)encodeRootObject:(id)o { [_archive encodeObject:o forKey:NSKeyedArchiveRootObjectKey]; [_archive finishEncoding]; }
@end

@implementation NSUnarchiver
+ (id)unarchiveObjectWithData:(NSData *)d {
  @try { return [NSKeyedUnarchiver unarchiveObjectWithData:d]; }
  @catch (NSException *x) { return nil; }
}
+ (id)unarchiveObjectWithFile:(NSString *)p { return [self unarchiveObjectWithData:[NSData dataWithContentsOfFile:p]]; }
- (id)initForReadingWithData:(NSData *)d {
  if (!(self = [super init])) return nil;
  @try { _archive = [[NSKeyedUnarchiver alloc] initForReadingWithData:d]; }
  @catch (NSException *x) { }
  if (!_archive) { [self release]; return nil; }
  return self;
}
- (void)dealloc { [_archive release]; [super dealloc]; }
- (id)decodeObject { return [_archive decodeObjectForKey:NSKeyedArchiveRootObjectKey]; }
@end
