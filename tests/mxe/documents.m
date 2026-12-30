// Document ownership and editing without loading a nib or touching the disk.
#import <AppKit/AppKit.h>
#include <stdio.h>

#define CHECK(code, expr) do { if (!(expr)) { printf("FAIL %d: %s\n", code, #expr); return code; } } while (0)

@interface TestDocument : NSDocument
@property NSUInteger marker;
@end
@implementation TestDocument
- (instancetype)init {
  if ((self = [super init])) _marker = 42;
  return self;
}
@end

int main(void) { @autoreleasepool {
  TestDocument *doc = [[TestDocument alloc] init];
  CHECK(1, doc.marker == 42 && ![doc isDocumentEdited]);
  NSURL *url = [NSURL fileURLWithPath:@"/tmp/document.txt"];
  [doc setFileURL:url];
  [doc setFileType:@"public.plain-text"];
  [doc setDisplayName:@"Draft"];
  CHECK(2, [[doc fileURL] isEqual:url]);
  CHECK(3, [[doc fileType] isEqualToString:@"public.plain-text"]);
  CHECK(4, [[doc displayName] isEqualToString:@"Draft"]);

  [doc updateChangeCount:NSChangeDone];
  CHECK(5, [doc isDocumentEdited]);
  [doc updateChangeCount:NSChangeUndone];
  CHECK(6, ![doc isDocumentEdited]);
  [doc updateChangeCount:NSChangeRedone];
  CHECK(7, [doc isDocumentEdited]);
  [doc updateChangeCount:NSChangeCleared];
  CHECK(8, ![doc isDocumentEdited]);

  NSDocumentController *owner = [NSDocumentController sharedDocumentController];
  [owner addDocument:doc];
  CHECK(9, [owner.documents containsObject:doc]);
  CHECK(10, [owner documentForURL:url] == doc);
  [owner removeDocument:doc];
  CHECK(11, ![owner.documents containsObject:doc] && ![owner documentForURL:url]);
  [owner addDocument:doc];

  NSWindowController *a = [[NSWindowController alloc] initWithWindow:nil];
  NSWindowController *b = [[NSWindowController alloc] initWithWindow:nil];
  a.document = doc;
  [doc addWindowController:a];
  [doc addWindowController:a];
  [doc addWindowController:b];
  CHECK(12, a.document == doc && b.document == doc && doc.windowControllers.count == 2);
  [doc removeWindowController:a];
  CHECK(13, !a.document && b.document == doc && doc.windowControllers.count == 1);
  CHECK(14, [doc.windowControllers containsObject:b] && [owner documentForURL:url] == doc);
  [doc close];
  CHECK(15, !b.document && doc.windowControllers.count == 0);
  CHECK(16, ![owner.documents containsObject:doc] && ![owner documentForURL:url]);
  CHECK(17, doc.marker == 42);
  NSWindowController *survivor;
  __weak NSDocument *former;
  @autoreleasepool {
    TestDocument *temporary = [[TestDocument alloc] init];
    former = temporary;
    survivor = [[NSWindowController alloc] initWithWindowNibName:@"Unused" owner:temporary];
    [temporary addWindowController:survivor];
  }
  CHECK(18, !former && !survivor.document && !survivor.window);
  puts("18 checks, 0 failures");
  return 0;
} }
