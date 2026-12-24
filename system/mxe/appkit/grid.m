// Views in rows and columns. Every row and column is a layout guide, and the
// constraints of all of them are made again whenever the grid changes.
#import "kit.h"
#import <AppKit/NSGrids.h>

const CGFloat NSGridViewSizeForContent = 1.1754943508222875e-38;

@interface NSGridView (MXE)
- (void)_changed;
@end
@interface NSGridCell (MXE)
- (void)_take:(NSView *)v;
@end

@interface NSGridCell () { @public NSGridView *_grid; NSGridRow *_row; NSGridColumn *_column; NSGridCell *_head; NSUInteger _across, _down; NSView *_view; NSGridCellPlacement _x, _y; NSGridRowAlignment _line; NSArray *_own; } @end
@interface NSGridRow () { @public NSGridView *_grid; NSLayoutGuide *_guide; NSMutableArray *_cells; NSGridCellPlacement _place; NSGridRowAlignment _line; CGFloat _size, _before, _after; BOOL _hidden; } @end
@interface NSGridColumn () { @public NSGridView *_grid; NSLayoutGuide *_guide; NSGridCellPlacement _place; CGFloat _size, _before, _after; BOOL _hidden; } @end

#define VALUE(type, get, set, field) - (type)get { return field; } - (void)set:(type)v { field = v; [_grid _changed]; }

@implementation NSGridCell
+ (NSView *)emptyContentView { static NSView *v; if (!v) v = [[NSView alloc] initWithFrame:NSZeroRect]; return v; }
- (id)init { if ((self = [super init])) { _across = _down = 1; _own = [[NSArray alloc] init]; } return self; }
- (void)dealloc { [_view release]; [_own release]; [super dealloc]; }
- (NSView *)contentView { return _head ? [_head contentView] : _view; }
- (void)_take:(NSView *)v {
    if (v == _view) return;
    if ([_view superview] == _grid) [_view removeFromSuperview];
    [_view release];
    _view = [v retain];
    if (v && v != [NSGridCell emptyContentView]) { [v setTranslatesAutoresizingMaskIntoConstraints:NO]; [_grid addSubview:v]; }
}
- (void)setContentView:(NSView *)v { [_head ? _head : self _take:v]; [_grid _changed]; }
- (NSGridRow *)row { return _row; }
- (NSGridColumn *)column { return _column; }
VALUE(NSGridCellPlacement, xPlacement, setXPlacement, _x) VALUE(NSGridCellPlacement, yPlacement, setYPlacement, _y)
VALUE(NSGridRowAlignment, rowAlignment, setRowAlignment, _line)
- (NSArray *)customPlacementConstraints { return _own; }
- (void)setCustomPlacementConstraints:(NSArray *)a { [NSLayoutConstraint deactivateConstraints:_own]; [_own autorelease]; _own = [a copy]; [_grid _changed]; }
@end

@implementation NSGridRow
- (id)init { if ((self = [super init])) { _guide = [[NSLayoutGuide alloc] init]; _cells = [[NSMutableArray alloc] init]; _size = NSGridViewSizeForContent; } return self; }
- (void)dealloc { [_guide release]; [_cells release]; [super dealloc]; }
- (NSGridView *)gridView { return _grid; }
- (NSInteger)numberOfCells { return (NSInteger)[_cells count]; }
- (NSGridCell *)cellAtIndex:(NSInteger)i { return [_cells objectAtIndex:(NSUInteger)i]; }
VALUE(NSGridCellPlacement, yPlacement, setYPlacement, _place) VALUE(NSGridRowAlignment, rowAlignment, setRowAlignment, _line)
VALUE(CGFloat, height, setHeight, _size) VALUE(CGFloat, topPadding, setTopPadding, _before) VALUE(CGFloat, bottomPadding, setBottomPadding, _after)
VALUE(BOOL, isHidden, setHidden, _hidden)
- (void)mergeCellsInRange:(NSRange)r { [_grid mergeCellsInHorizontalRange:r verticalRange:NSMakeRange((NSUInteger)[_grid indexOfRow:self], 1)]; }
@end

@implementation NSGridColumn
- (id)init { if ((self = [super init])) { _guide = [[NSLayoutGuide alloc] init]; _size = NSGridViewSizeForContent; } return self; }
- (void)dealloc { [_guide release]; [super dealloc]; }
- (NSGridView *)gridView { return _grid; }
- (NSInteger)numberOfCells { return [_grid numberOfRows]; }
- (NSGridCell *)cellAtIndex:(NSInteger)i { return [_grid cellAtColumnIndex:[_grid indexOfColumn:self] rowIndex:i]; }
VALUE(NSGridCellPlacement, xPlacement, setXPlacement, _place) VALUE(CGFloat, width, setWidth, _size)
VALUE(CGFloat, leadingPadding, setLeadingPadding, _before) VALUE(CGFloat, trailingPadding, setTrailingPadding, _after)
VALUE(BOOL, isHidden, setHidden, _hidden)
- (void)mergeCellsInRange:(NSRange)r { [_grid mergeCellsInHorizontalRange:NSMakeRange((NSUInteger)[_grid indexOfColumn:self], 1) verticalRange:r]; }
@end

@implementation NSGridView { NSMutableArray *_rows, *_columns, *_made; NSGridCellPlacement _x, _y; NSGridRowAlignment _line; CGFloat _rowGap, _columnGap; BOOL _stale; }
- (id)initWithFrame:(NSRect)r {
    if ((self = [super initWithFrame:r])) {
        _rows = [[NSMutableArray alloc] init]; _columns = [[NSMutableArray alloc] init]; _made = [[NSMutableArray alloc] init];
        _x = NSGridCellPlacementLeading; _y = NSGridCellPlacementBottom; _line = NSGridRowAlignmentNone; _rowGap = _columnGap = 6;
    }
    return self;
}
- (void)dealloc { [_made release]; for (NSGridRow *r in _rows) r->_grid = nil; for (NSGridColumn *c in _columns) c->_grid = nil; [_rows release]; [_columns release]; [super dealloc]; }
+ (id)gridViewWithNumberOfColumns:(NSInteger)c rows:(NSInteger)r {
    NSGridView *g = [[[self alloc] initWithFrame:NSZeroRect] autorelease];
    [g setTranslatesAutoresizingMaskIntoConstraints:NO];
    for (NSInteger i = 0; i < c; i++) [g addColumnWithViews:@[]];
    for (NSInteger i = 0; i < r; i++) [g addRowWithViews:@[]];
    return g;
}
+ (id)gridViewWithViews:(NSArray *)a { NSGridView *g = [self gridViewWithNumberOfColumns:0 rows:0]; for (NSArray *row in a) [g addRowWithViews:row]; return g; }
- (NSInteger)numberOfRows { return (NSInteger)[_rows count]; }
- (NSInteger)numberOfColumns { return (NSInteger)[_columns count]; }
- (NSGridRow *)rowAtIndex:(NSInteger)i { return [_rows objectAtIndex:(NSUInteger)i]; }
- (NSGridColumn *)columnAtIndex:(NSInteger)i { return [_columns objectAtIndex:(NSUInteger)i]; }
static NSInteger place_of(NSArray *a, id o) { NSUInteger i = [a indexOfObjectIdenticalTo:o]; return i == NSNotFound ? -1 : (NSInteger)i; }
- (NSInteger)indexOfRow:(NSGridRow *)r { return place_of(_rows, r); }
- (NSInteger)indexOfColumn:(NSGridColumn *)c { return place_of(_columns, c); }
- (NSGridCell *)cellAtColumnIndex:(NSInteger)c rowIndex:(NSInteger)r { return [[self rowAtIndex:r] cellAtIndex:c]; }
- (NSGridCell *)cellForView:(NSView *)v {
    for (; v && v != self; v = [v superview]) for (NSGridRow *r in _rows) for (NSGridCell *c in r->_cells) if (c->_view == v) return c;
    return nil;
}
- (NSGridCell *)_cell:(NSGridRow *)r column:(NSGridColumn *)c { NSGridCell *x = [[[NSGridCell alloc] init] autorelease]; x->_grid = self; x->_row = r; x->_column = c; return x; }
- (NSGridColumn *)insertColumnAtIndex:(NSInteger)i withViews:(NSArray *)a {
    while ([_rows count] < [a count]) [self addRowWithViews:@[]];
    NSGridColumn *c = [[[NSGridColumn alloc] init] autorelease];
    c->_grid = self;
    [_columns insertObject:c atIndex:(NSUInteger)i];
    [self addLayoutGuide:c->_guide];
    NSUInteger n = 0;
    for (NSGridRow *r in _rows) { NSGridCell *x = [self _cell:r column:c]; [r->_cells insertObject:x atIndex:(NSUInteger)i]; if (n < [a count]) [x _take:[a objectAtIndex:n]]; n++; }
    [self _changed];
    return c;
}
- (NSGridColumn *)addColumnWithViews:(NSArray *)a { return [self insertColumnAtIndex:[self numberOfColumns] withViews:a]; }
- (NSGridRow *)insertRowAtIndex:(NSInteger)i withViews:(NSArray *)a {
    while ([_columns count] < [a count]) [self addColumnWithViews:@[]];
    NSGridRow *r = [[[NSGridRow alloc] init] autorelease];
    r->_grid = self;
    [_rows insertObject:r atIndex:(NSUInteger)i];
    [self addLayoutGuide:r->_guide];
    NSUInteger n = 0;
    for (NSGridColumn *c in _columns) { NSGridCell *x = [self _cell:r column:c]; [r->_cells addObject:x]; if (n < [a count]) [x _take:[a objectAtIndex:n]]; n++; }
    [self _changed];
    return r;
}
- (NSGridRow *)addRowWithViews:(NSArray *)a { return [self insertRowAtIndex:[self numberOfRows] withViews:a]; }
static void move(NSMutableArray *a, NSInteger from, NSInteger to) { id o = [[a objectAtIndex:(NSUInteger)from] retain]; [a removeObjectAtIndex:(NSUInteger)from]; [a insertObject:o atIndex:(NSUInteger)to]; [o release]; }
- (void)moveRowAtIndex:(NSInteger)a toIndex:(NSInteger)b { move(_rows, a, b); [self _changed]; }
- (void)moveColumnAtIndex:(NSInteger)a toIndex:(NSInteger)b { move(_columns, a, b); for (NSGridRow *r in _rows) move(r->_cells, a, b); [self _changed]; }
- (void)_clear { [NSLayoutConstraint deactivateConstraints:_made]; [_made removeAllObjects]; }
- (void)removeRowAtIndex:(NSInteger)i {
    [self _clear];
    NSGridRow *r = [self rowAtIndex:i];
    for (NSGridCell *c in r->_cells) { [c _take:nil]; c->_grid = nil; c->_row = nil; }
    [self removeLayoutGuide:r->_guide]; r->_grid = nil;
    [_rows removeObjectAtIndex:(NSUInteger)i];
    [self _changed];
}
- (void)removeColumnAtIndex:(NSInteger)i {
    [self _clear];
    for (NSGridRow *r in _rows) { NSGridCell *c = [r->_cells objectAtIndex:(NSUInteger)i]; [c _take:nil]; c->_grid = nil; c->_column = nil; [r->_cells removeObjectAtIndex:(NSUInteger)i]; }
    NSGridColumn *c = [self columnAtIndex:i];
    [self removeLayoutGuide:c->_guide]; c->_grid = nil;
    [_columns removeObjectAtIndex:(NSUInteger)i];
    [self _changed];
}
- (void)mergeCellsInHorizontalRange:(NSRange)h verticalRange:(NSRange)v {
    if (!h.length || !v.length) return;
    NSGridCell *head = [self cellAtColumnIndex:(NSInteger)h.location rowIndex:(NSInteger)v.location];
    head->_across = h.length; head->_down = v.length;
    for (NSUInteger r = v.location; r < NSMaxRange(v); r++) for (NSUInteger c = h.location; c < NSMaxRange(h); c++) {
        NSGridCell *x = [self cellAtColumnIndex:(NSInteger)c rowIndex:(NSInteger)r];
        if (x != head) { [x _take:nil]; x->_head = head; }
    }
    [self _changed];
}
#undef VALUE
#define VALUE(type, get, set, field) - (type)get { return field; } - (void)set:(type)v { field = v; [self _changed]; }
VALUE(NSGridCellPlacement, xPlacement, setXPlacement, _x) VALUE(NSGridCellPlacement, yPlacement, setYPlacement, _y)
VALUE(NSGridRowAlignment, rowAlignment, setRowAlignment, _line) VALUE(CGFloat, rowSpacing, setRowSpacing, _rowGap) VALUE(CGFloat, columnSpacing, setColumnSpacing, _columnGap)

- (void)_changed { _stale = YES; [self setNeedsUpdateConstraints:YES]; [self setNeedsLayout:YES]; }
- (void)updateConstraints { if (_stale) { _stale = NO; [self _clear]; [self _make]; [NSLayoutConstraint activateConstraints:_made]; } [super updateConstraints]; }

- (void)_tie:(id)a at:(NSLayoutAttribute)p relation:(NSLayoutRelation)r to:(id)b at:(NSLayoutAttribute)q by:(CGFloat)k priority:(float)w {
    NSLayoutConstraint *c = [NSLayoutConstraint constraintWithItem:a attribute:p relatedBy:r toItem:b attribute:q multiplier:1 constant:k];
    [c setPriority:w];
    [_made addObject:c];
}
#define TIE(a, p, r, b, q, k, w) [self _tie:a at:NSLayoutAttribute##p relation:NSLayoutRelation##r to:b at:NSLayoutAttribute##q by:k priority:w]
- (void)_make {
    // Lines follow each other, hidden ones have no size and no gap.
    NSLayoutGuide *last = nil;
    CGFloat pad = 0;
    for (NSGridColumn *c in _columns) {
        CGFloat before = c->_hidden ? 0 : c->_before;
        if (!last) TIE(c->_guide, Left, Equal, self, Left, before, 1000);
        else TIE(c->_guide, Left, Equal, last, Right, pad + before + (c->_hidden ? 0 : _columnGap), 1000);
        if (c->_hidden) TIE(c->_guide, Width, Equal, nil, NotAnAttribute, 0, 1000);
        else if (c->_size != NSGridViewSizeForContent) TIE(c->_guide, Width, Equal, nil, NotAnAttribute, c->_size, 1000);
        else TIE(c->_guide, Width, Equal, nil, NotAnAttribute, 0, 40);
        last = c->_guide; pad = c->_hidden ? 0 : c->_after;
    }
    if (last) TIE(self, Right, Equal, last, Right, pad, 1000);
    last = nil; pad = 0;
    for (NSGridRow *r in _rows) {
        CGFloat before = r->_hidden ? 0 : r->_before;
        if (!last) TIE(r->_guide, Top, Equal, self, Top, before, 1000);
        else TIE(r->_guide, Top, Equal, last, Bottom, pad + before + (r->_hidden ? 0 : _rowGap), 1000);
        if (r->_hidden) TIE(r->_guide, Height, Equal, nil, NotAnAttribute, 0, 1000);
        else if (r->_size != NSGridViewSizeForContent) TIE(r->_guide, Height, Equal, nil, NotAnAttribute, r->_size, 1000);
        else TIE(r->_guide, Height, Equal, nil, NotAnAttribute, 0, 40);
        last = r->_guide; pad = r->_hidden ? 0 : r->_after;
    }
    if (last) TIE(self, Bottom, Equal, last, Bottom, pad, 1000);
    for (NSUInteger i = 0; i < [_rows count]; i++) {
        NSGridRow *r = [_rows objectAtIndex:i];
        NSView *line = nil;
        for (NSUInteger k = 0; k < [_columns count]; k++) {
            NSGridCell *c = [r->_cells objectAtIndex:k];
            NSView *v = c->_view;
            if (!v || c->_head || [v superview] != self) continue;
            NSGridColumn *first = [_columns objectAtIndex:k], *end = [_columns objectAtIndex:MIN(k + c->_across, [_columns count]) - 1];
            NSGridRow *low = [_rows objectAtIndex:MIN(i + c->_down, [_rows count]) - 1];
            [v setHidden:r->_hidden || first->_hidden];
            if (r->_hidden || first->_hidden) continue;
            NSGridCellPlacement x = c->_x ? c->_x : first->_place ? first->_place : _x, y = c->_y ? c->_y : r->_place ? r->_place : _y;
            NSGridRowAlignment a = c->_line ? c->_line : r->_line ? r->_line : _line;
            if (x != NSGridCellPlacementNone) {
                TIE(v, Left, GreaterThanOrEqual, first->_guide, Left, 0, 1000); TIE(v, Right, LessThanOrEqual, end->_guide, Right, 0, 1000);
                if (x == NSGridCellPlacementLeading || x == NSGridCellPlacementFill) TIE(v, Left, Equal, first->_guide, Left, 0, 1000);
                if (x == NSGridCellPlacementTrailing || x == NSGridCellPlacementFill) TIE(v, Right, Equal, end->_guide, Right, 0, 1000);
                if (x == NSGridCellPlacementCenter && first == end) TIE(v, CenterX, Equal, first->_guide, CenterX, 0, 1000);
            }
            if (y != NSGridCellPlacementNone || a > NSGridRowAlignmentNone) { TIE(v, Top, GreaterThanOrEqual, r->_guide, Top, 0, 1000); TIE(v, Bottom, LessThanOrEqual, low->_guide, Bottom, 0, 1000); }
            if (a > NSGridRowAlignmentNone && c->_down == 1) {
                if (!line) line = v;
                else if (a == NSGridRowAlignmentFirstBaseline) TIE(v, FirstBaseline, Equal, line, FirstBaseline, 0, 1000);
                else TIE(v, LastBaseline, Equal, line, LastBaseline, 0, 1000);
            } else {
                if (y == NSGridCellPlacementTop || y == NSGridCellPlacementFill) TIE(v, Top, Equal, r->_guide, Top, 0, 1000);
                if (y == NSGridCellPlacementBottom || y == NSGridCellPlacementFill) TIE(v, Bottom, Equal, low->_guide, Bottom, 0, 1000);
                if (y == NSGridCellPlacementCenter && r == low) TIE(v, CenterY, Equal, r->_guide, CenterY, 0, 1000);
            }
            [_made addObjectsFromArray:c->_own];
        }
    }
}
@end
