// Fixed-size collection items, laid out left to right with a new row per section.
#import <AppKit/AppKit.h>

@implementation NSIndexPath (NSCollectionView)
+ (instancetype)indexPathForItem:(NSInteger)item inSection:(NSInteger)section {
    NSUInteger indices[] = { (NSUInteger)section, (NSUInteger)item };
    return [self indexPathWithIndexes:indices length:2];
}
- (NSInteger)section { return (NSInteger)[self indexAtPosition:0]; }
- (NSInteger)item { return (NSInteger)[self indexAtPosition:1]; }
@end

@implementation NSCollectionViewItem
@end

@implementation NSCollectionView {
    NSArray *_sections;
    NSSet *_selection;
}
- (void)dealloc {
    [_sections release];
    [_selection release];
    [super dealloc];
}
- (BOOL)isFlipped { return YES; }
- (NSInteger)numberOfSections { return (NSInteger)[_sections count]; }
- (NSInteger)numberOfItemsInSection:(NSInteger)section {
    if ((NSUInteger)section >= [_sections count]) return 0;
    return (NSInteger)[[_sections objectAtIndex:section] count];
}
- (NSCollectionViewItem *)itemAtIndexPath:(NSIndexPath *)path {
    if ([path length] != 2 || (NSUInteger)path.item >= (NSUInteger)[self numberOfItemsInSection:path.section]) return nil;
    return [[_sections objectAtIndex:path.section] objectAtIndex:path.item];
}
- (NSIndexPath *)indexPathForItem:(NSCollectionViewItem *)item {
    NSInteger section = 0;
    for (NSArray *items in _sections) {
        NSUInteger index = [items indexOfObjectIdenticalTo:item];
        if (index != NSNotFound) return [NSIndexPath indexPathForItem:index inSection:section];
        section++;
    }
    return nil;
}
- (NSIndexPath *)indexPathForItemAtPoint:(NSPoint)p {
    for (NSArray *items in _sections) for (NSCollectionViewItem *item in items) {
        if (NSPointInRect(p, item.view.frame)) return [self indexPathForItem:item];
    }
    return nil;
}
- (void)reloadData {
    id<NSCollectionViewDataSource> source = self.dataSource;
    NSInteger count = !source ? 0 : [source respondsToSelector:@selector(numberOfSectionsInCollectionView:)]
        ? [source numberOfSectionsInCollectionView:self] : 1;
    for (NSArray *items in _sections) for (NSCollectionViewItem *item in items) {
        item.selected = NO;
        [item.view removeFromSuperview];
    }
    [_sections release];
    _sections = nil;
    NSMutableArray *sections = [NSMutableArray array];
    for (NSInteger s = 0; s < count; ++s) {
        NSMutableArray *items = [NSMutableArray array];
        NSInteger n = [source collectionView:self numberOfItemsInSection:s];
        for (NSInteger i = 0; i < n; ++i) {
            NSIndexPath *path = [NSIndexPath indexPathForItem:i inSection:s];
            NSCollectionViewItem *item = [source collectionView:self itemForRepresentedObjectAtIndexPath:path];
            [items addObject:item];
            [self addSubview:item.view];
        }
        [sections addObject:items];
    }
    _sections = [sections copy];
    self.selectionIndexPaths = self.selectionIndexPaths;
    [self setNeedsLayout:YES];
}
- (void)setMinItemSize:(NSSize)s { _minItemSize = s; [self setNeedsLayout:YES]; }
- (void)layout {
    [super layout];
    CGFloat width = _minItemSize.width > 0 ? _minItemSize.width : 100;
    CGFloat height = _minItemSize.height > 0 ? _minItemSize.height : 80;
    CGFloat y = 0;
    for (NSArray *items in _sections) {
        CGFloat x = 0;
        for (NSCollectionViewItem *item in items) {
            if (x > 0 && x + width > NSWidth(self.bounds)) { x = 0; y += height; }
            item.view.frame = NSMakeRect(x, y, width, height);
            x += width;
        }
        if (x > 0) y += height;
    }
}
- (NSSet *)selectionIndexPaths { return _selection ?: [NSSet set]; }
- (void)setSelectionIndexPaths:(NSSet *)paths {
    NSMutableSet *valid = [NSMutableSet set];
    for (NSIndexPath *path in paths) if ([self itemAtIndexPath:path]) {
        [valid addObject:path];
        if (!_allowsMultipleSelection) break;
    }
    for (NSIndexPath *path in _selection) [self itemAtIndexPath:path].selected = NO;
    [_selection release];
    _selection = [valid copy];
    for (NSIndexPath *path in _selection) [self itemAtIndexPath:path].selected = YES;
}
- (void)mouseDown:(NSEvent *)event {
    if (!_selectable) { [super mouseDown:event]; return; }
    NSIndexPath *path = [self indexPathForItemAtPoint:[self convertPoint:event.locationInWindow fromView:nil]];
    self.selectionIndexPaths = path ? [NSSet setWithObject:path] : [NSSet set];
}
@end
