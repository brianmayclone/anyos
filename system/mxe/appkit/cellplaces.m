// Where the cells of a table are, and the cell that draws one of them.
#import "view.h"

@implementation NSTableView (NSCellPlaces)
- (NSRect)rectOfColumn:(NSInteger)c {
    NSArray *all = [self tableColumns];
    if (c < 0 || c >= (NSInteger)[all count]) return NSZeroRect;
    CGFloat x = 0;
    for (NSInteger i = 0; i < c; i++) x += [[all objectAtIndex:(NSUInteger)i] width];
    return NSMakeRect(x, 0, [[all objectAtIndex:(NSUInteger)c] width], [self bounds].size.height);
}
- (NSRect)frameOfCellAtColumn:(NSInteger)c row:(NSInteger)r {
    if (c < 0 || r < 0 || c >= (NSInteger)[[self tableColumns] count] || r >= [self numberOfRows]) return NSZeroRect;
    return NSIntersectionRect([self rectOfColumn:c], [self rectOfRow:r]);
}
- (NSCell *)preparedCellAtColumn:(NSInteger)c row:(NSInteger)r {
    if (c < 0 || r < 0 || c >= (NSInteger)[[self tableColumns] count] || r >= [self numberOfRows]) return nil;
    NSTableColumn *column = [[self tableColumns] objectAtIndex:(NSUInteger)c];
    NSCell *cell = [column dataCellForRow:r];
    id source = [self dataSource];
    if (![source isKindOfClass:[NSNull class]] && [source respondsToSelector:@selector(tableView:objectValueForTableColumn:row:)])
        [cell setObjectValue:[source tableView:self objectValueForTableColumn:column row:r]];
    return cell;
}
@end

@implementation NSView (NSCellPlaces)
// The frame is what layout sees: nothing lies outside, such as a shadow.
- (NSEdgeInsets)alignmentRectInsets { return (NSEdgeInsets){0}; }
@end

@implementation NSCell (NSCellPlaces)
// The text in full, for a cell that is too narrow for it. Nothing if it fits.
- (NSRect)expansionFrameWithFrame:(NSRect)f inView:(NSView *)v {
    const NSSize s = [self cellSize];
    return s.width > f.size.width ? NSMakeRect(f.origin.x, f.origin.y, s.width, f.size.height) : NSZeroRect;
}
@end

@implementation NSView (NSOrderOfViews)
- (void)sortSubviewsUsingFunction:(NSInteger (*)(id, id, void *))f context:(void *)c {
    [self setSubviews:[[self subviews] sortedArrayUsingFunction:f context:c]];
}
@end

@implementation NSOutlineView (NSCellPlaces)
// The triangle in front of a row that can be opened.
- (NSRect)frameOfOutlineCellAtRow:(NSInteger)r {
    if (r < 0 || r >= [self numberOfRows] || ![self isExpandable:[self itemAtRow:r]]) return NSZeroRect;
    const NSRect row = [self rectOfRow:r];
    const CGFloat step = [self indentationPerLevel];
    return NSMakeRect(row.origin.x + step * (CGFloat)[self levelForRow:r], row.origin.y, step, row.size.height);
}
@end
