// Fixed, single-selection matrices from interface files. Preserve the decoded
// cells themselves because outlets can refer to an individual cell.
#import "view.h"

@implementation NSMatrix {
  NSArray *_cells;
  NSInteger _rows, _columns;
  NSCell *_choice;
  NSSize _cellSize, _spacing;
}
- (id)initWithCoder:(NSCoder *)coder {
  if (!(self = [super initWithCoder:coder])) return nil;
  NSArray *cells = [coder decodeObjectForKey:@"NSCells"];
  NSInteger rows = [coder decodeIntegerForKey:@"NSNumRows"];
  NSInteger cols = [coder decodeIntegerForKey:@"NSNumCols"];
  if (![cells isKindOfClass:[NSArray class]] || rows <= 0 || cols <= 0 ||
      rows > NSIntegerMax / cols || (NSUInteger)(rows * cols) != [cells count]) return self;
  for (id cell in cells) if (![cell isKindOfClass:[NSCell class]]) return self;
  _cells = [cells copy];
  _rows = rows;
  _columns = cols;
  _cellSize = [coder decodeSizeForKey:@"NSCellSize"];
  _spacing = [coder decodeSizeForKey:@"NSIntercellSpacing"];
  if ([coder containsValueForKey:@"NSSelectedRow"] && [coder containsValueForKey:@"NSSelectedCol"])
    _choice = [self cellAtRow:[coder decodeIntegerForKey:@"NSSelectedRow"]
                      column:[coder decodeIntegerForKey:@"NSSelectedCol"]];
  else for (NSCell *cell in _cells) if ([cell state]) { _choice = cell; break; }
  for (NSCell *cell in _cells) {
    [cell setState:cell == _choice];
    [cell setControlView:self];
  }
  return self;
}
- (void)dealloc {
  for (NSCell *cell in _cells) if ([cell controlView] == self) [cell setControlView:nil];
  [_cells release];
  [super dealloc];
}
- (BOOL)isFlipped { return YES; }
- (NSInteger)numberOfRows { return _rows; }
- (NSInteger)numberOfColumns { return _columns; }
- (NSArray *)cells { return _cells ?: @[]; }
- (NSCell *)cellAtRow:(NSInteger)row column:(NSInteger)col {
  if (row < 0 || row >= _rows || col < 0 || col >= _columns) return nil;
  return [_cells objectAtIndex:row * _columns + col];
}
- (NSCell *)selectedCell { return _choice; }
- (NSInteger)selectedRow { return _choice ? (NSInteger)[_cells indexOfObjectIdenticalTo:_choice] / _columns : -1; }
- (NSInteger)selectedColumn { return _choice ? (NSInteger)[_cells indexOfObjectIdenticalTo:_choice] % _columns : -1; }
- (void)selectCellAtRow:(NSInteger)row column:(NSInteger)col {
  NSCell *cell = [self cellAtRow:row column:col];
  if (!cell) return;
  // An outlet may have changed another cell since the previous selection.
  _choice = cell;
  for (NSCell *item in _cells) [item setState:item == cell];
  [self setNeedsDisplay:YES];
}
- (BOOL)selectCellWithTag:(NSInteger)tag {
  NSInteger i = 0;
  for (NSCell *cell in _cells) {
    if ([cell tag] == tag) {
      [self selectCellAtRow:i / _columns column:i % _columns];
      return YES;
    }
    i++;
  }
  return NO;
}
- (NSRect)cellFrameAtRow:(NSInteger)row column:(NSInteger)col {
  if (![self cellAtRow:row column:col]) return NSZeroRect;
  NSSize size = _cellSize;
  if (size.width <= 0) size.width = (_bounds.size.width - (_columns - 1) * _spacing.width) / _columns;
  if (size.height <= 0) size.height = (_bounds.size.height - (_rows - 1) * _spacing.height) / _rows;
  return NSMakeRect(_bounds.origin.x + col * (size.width + _spacing.width),
                    _bounds.origin.y + row * (size.height + _spacing.height), size.width, size.height);
}
// A new row has cells like the first one.
- (void)addRow {
  if (!_columns) return;
  NSMutableArray *all = [NSMutableArray arrayWithArray:_cells];
  for (NSInteger c = 0; c < _columns; c++) {
    NSCell *cell = [[[self cellAtRow:0 column:c] copy] autorelease];
    [cell setState:0];
    [cell setControlView:self];
    [all addObject:cell];
  }
  [_cells release];
  _cells = [all copy];
  _rows++;
  [self setNeedsDisplay:YES];
}
- (void)sizeToCells {
  if (!_rows || !_columns) return;
  const NSSize one = [self cellFrameAtRow:0 column:0].size;
  [self setFrameSize:NSMakeSize(_columns * one.width + (_columns - 1) * _spacing.width, _rows * one.height + (_rows - 1) * _spacing.height)];
}
- (void)drawRect:(NSRect)dirty {
  for (NSInteger r = 0; r < _rows; r++) for (NSInteger c = 0; c < _columns; c++) {
    NSRect frame = [self cellFrameAtRow:r column:c];
    if (NSIntersectsRect(frame, dirty)) [[self cellAtRow:r column:c] drawWithFrame:frame inView:self];
  }
}
- (void)mouseDown:(NSEvent *)event {
  if (![self isEnabled]) return;
  NSPoint p = [self convertPoint:[event locationInWindow] fromView:nil];
  for (NSInteger r = 0; r < _rows; r++) for (NSInteger c = 0; c < _columns; c++) {
    if (!NSPointInRect(p, [self cellFrameAtRow:r column:c])) continue;
    NSCell *cell = [self cellAtRow:r column:c];
    if (![cell isEnabled]) return;
    [self selectCellAtRow:r column:c];
    if ([cell action]) [self sendAction:[cell action] to:[cell target]];
    else if ([self action]) [self sendAction:[self action] to:[self target]];
    return;
  }
}
@end
