// Taking changes back, tables with weak references, index paths and parts of addresses.
#import <Foundation/Foundation.h>
#include <stdio.h>
static int checks, failures;
#define CHECK(c) do { checks++; if (!(c)) { failures++; printf("undo: line %d: %s\n", __LINE__, #c); } } while (0)

@interface Text : NSObject
@property (copy) NSString *value;
@property (strong) NSUndoManager *undo;
- (void)change:(NSString *)v;
- (void)setSize:(int)w by:(double)h;
@property int width; @property double height;
@end
@implementation Text
- (void)change:(NSString *)v { [self.undo registerUndoWithTarget:self selector:@selector(change:) object:self.value]; self.value = v; }
- (void)setSize:(int)w by:(double)h { [[self.undo prepareWithInvocationTarget:self] setSize:self.width by:self.height]; self.width = w; self.height = h; }
@end

static void turn(void) { CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.01, false); }
static void undo(void) {
    Text *t = [Text new]; NSUndoManager *u = t.undo = [NSUndoManager new];
    t.value = @"a";
    CHECK(!u.canUndo && !u.canRedo && u.groupsByEvent && u.groupingLevel == 0);
    [t change:@"b"]; [t change:@"c"]; [u setActionName:@"Typing"];
    CHECK(u.canUndo && u.groupingLevel == 1);
    turn();
    CHECK(u.groupingLevel == 0 && [u.undoActionName isEqual:@"Typing"] && [u.undoMenuItemTitle isEqual:@"Undo Typing"]);
    [t change:@"d"]; turn();
    __block int undone = 0;
    id seen = [[NSNotificationCenter defaultCenter] addObserverForName:NSUndoManagerDidUndoChangeNotification object:u queue:nil usingBlock:^(NSNotification *n) { undone++; }];
    [u undo]; CHECK([t.value isEqual:@"c"] && u.canRedo && undone == 1);
    [u undo]; CHECK([t.value isEqual:@"a"] && !u.canUndo && [u.redoActionName isEqual:@"Typing"]);
    [u redo]; CHECK([t.value isEqual:@"c"] && u.canUndo && u.canRedo);
    [u redo]; CHECK([t.value isEqual:@"d"] && !u.canRedo);
    [u undo]; [t change:@"e"]; turn(); CHECK(!u.canRedo);
    [u undo]; CHECK([t.value isEqual:@"c"]);
    [[NSNotificationCenter defaultCenter] removeObserver:seen];
    [u removeAllActions]; CHECK(!u.canUndo && !u.canRedo);
    [t setSize:3 by:4.5]; turn(); [t setSize:6 by:7]; turn();
    [u undo]; CHECK(t.width == 3 && t.height == 4.5);
    [u undo]; CHECK(t.width == 0 && t.height == 0);
    [u removeAllActions]; [u disableUndoRegistration]; [t change:@"x"]; [u enableUndoRegistration]; CHECK(!u.canUndo);
    u.groupsByEvent = NO; u.levelsOfUndo = 2;
    for (int i = 0; i < 4; i++) { [u beginUndoGrouping]; [t change:[NSString stringWithFormat:@"%d", i]]; [u endUndoGrouping]; }
    [u undo]; [u undo]; CHECK(!u.canUndo && [t.value isEqual:@"1"]);
    BOOL raised = NO; @try { [t change:@"y"]; } @catch (NSException *e) { raised = YES; } CHECK(raised);
    [u beginUndoGrouping]; [u registerUndoWithTarget:t handler:^(Text *o) { o.value = @"block"; }]; [u endUndoGrouping];
    [u undo]; CHECK([t.value isEqual:@"block"]);
    [u beginUndoGrouping]; [u registerUndoWithTarget:t handler:^(Text *o) {}]; [u endUndoGrouping];
    [u removeAllActionsWithTarget:t]; CHECK(!u.canUndo);
}

static void tables(void) {
    NSPointerArray *weak = [NSPointerArray weakObjectsPointerArray]; NSString *lasting = [[NSMutableString alloc] initWithString:@"lasting"];
    @autoreleasepool { NSObject *gone = [[NSObject alloc] init]; [weak addPointer:(__bridge void *)gone]; [weak addPointer:(__bridge void *)lasting]; [weak insertPointer:NULL atIndex:0]; CHECK(weak.count == 3 && weak.allObjects.count == 2); gone = nil; }
    CHECK(weak.count == 3 && ![weak pointerAtIndex:1] && [weak pointerAtIndex:2] == (__bridge void *)lasting); [weak compact]; CHECK(weak.count == 1 && [weak.allObjects isEqual:@[@"lasting"]]);
    NSPointerArray *plain = [NSPointerArray pointerArrayWithOptions:NSPointerFunctionsOpaqueMemory | NSPointerFunctionsOpaquePersonality]; for (long n = 1; n < 40; n++) [plain addPointer:(void *)n];
    [plain removePointerAtIndex:0]; [plain replacePointerAtIndex:0 withPointer:(void *)77]; plain.count = 39; CHECK(plain.count == 39 && [plain pointerAtIndex:0] == (void *)77 && [plain pointerAtIndex:37] == (void *)39 && ![plain pointerAtIndex:38]);
    CHECK([[[plain copy] description] length] && [[plain copy] count] == 39);
    NSMapTable *m = [NSMapTable strongToWeakObjectsMapTable]; NSHashTable *h = [NSHashTable weakObjectsHashTable];
    NSObject *kept = [NSObject new];
    @autoreleasepool {
        for (int i = 0; i < 100; i++) { NSObject *o = [NSObject new]; [m setObject:o forKey:@(i)]; [h addObject:o]; CHECK([m objectForKey:@(i)] == o); }
        [m setObject:kept forKey:@"kept"]; [h addObject:kept]; [h addObject:kept];
    }
    CHECK(m.count == 1 && h.count == 1 && [m objectForKey:@"kept"] == kept && ![m objectForKey:@5] && h.anyObject == kept);
    NSMapTable *s = [NSMapTable strongToStrongObjectsMapTable];
    for (int i = 0; i < 200; i++) [s setObject:@(i * i) forKey:[NSString stringWithFormat:@"%d", i]];
    CHECK(s.count == 200 && [[s objectForKey:@"12"] isEqual:@144]);
    int n = 0; for (NSString *k in s) { n++; if (k.intValue % 2) [s removeObjectForKey:k]; }
    CHECK(n == 200 && s.count == 100 && ![s objectForKey:@"13"] && [s copy] != s && [[s copy] isEqual:s]);
    CHECK(s.keyEnumerator.allObjects.count == 100 && [s.dictionaryRepresentation[@"4"] isEqual:@16]);
    NSMutableString *a = [@"x" mutableCopy], *b = [@"x" mutableCopy];
    NSHashTable *p = [NSHashTable hashTableWithOptions:NSHashTableObjectPointerPersonality]; [p addObject:a]; [p addObject:b];
    CHECK(p.count == 2 && [p containsObject:a]); [p removeObject:a]; CHECK(p.count == 1 && ![p containsObject:a]);
}

static void paths(void) {
    NSUInteger i[] = {1, 2, 3}, to[2];
    NSIndexPath *p = [NSIndexPath indexPathWithIndexes:i length:3], *q = [[NSIndexPath indexPathWithIndex:1] indexPathByAddingIndex:2];
    CHECK([[q indexPathByAddingIndex:3] isEqual:p] && [p.indexPathByRemovingLastIndex isEqual:q] && [q compare:p] == NSOrderedAscending);
    [p getIndexes:to range:NSMakeRange(1, 2)]; CHECK(to[0] == 2 && to[1] == 3 && [p indexAtPosition:3] == NSNotFound && p.length == 3);
}

static void addresses(void) {
    NSURLComponents *c = [NSURLComponents componentsWithString:@"https://me:pa%40ss@example.org:8080/a%20b/c?x=1&y=a%26b&z#end"];
    CHECK([c.scheme isEqual:@"https"] && [c.user isEqual:@"me"] && [c.password isEqual:@"pa@ss"] && [c.host isEqual:@"example.org"]);
    CHECK([c.port isEqual:@8080] && [c.path isEqual:@"/a b/c"] && [c.percentEncodedPath isEqual:@"/a%20b/c"] && [c.fragment isEqual:@"end"]);
    CHECK(c.queryItems.count == 3 && [c.queryItems[1].value isEqual:@"a&b"] && !c.queryItems[2].value);
    CHECK([c.string isEqual:@"https://me:pa%40ss@example.org:8080/a%20b/c?x=1&y=a%26b&z#end"] && [[c copy] isEqual:c]);
    NSURLComponents *n = [NSURLComponents new]; n.scheme = @"http"; n.host = @"h"; n.path = @"/ü";
    n.queryItems = @[[NSURLQueryItem queryItemWithName:@"a=b" value:@"c d"]];
    CHECK([n.string isEqual:@"http://h/%C3%BC?a%3Db=c%20d"] && [n.URL.host isEqual:@"h"]);
    n.path = @"rel"; CHECK(!n.string && !n.URL);
    CHECK(![NSURLComponents componentsWithString:@"http://h/a b"] && ![NSURLComponents componentsWithString:@"http://h:x/"]);
    CHECK([[NSURLComponents componentsWithString:@"http://[::1]:80/"].port isEqual:@80] && [[NSURLComponents componentsWithString:@"mailto:a@b"].path isEqual:@"a@b"]);
}

int main(void) { @autoreleasepool {
    undo(); tables(); paths(); addresses();
    printf("undo: %d checks, %d failures\n", checks, failures);
    return failures != 0;
} }
