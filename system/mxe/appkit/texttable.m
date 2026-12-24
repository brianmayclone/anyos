// Tables within text. They keep what they are told; the lines of a cell are
// laid out one below the other like any paragraphs.
#import "kit.h"
#import <AppKit/NSTextTables.h>

@implementation NSTextBlock
- (void)dealloc { [_back release]; for (int i = 0; i < 4; i++) [_borders[i] release]; [super dealloc]; }
- (id)copyWithZone:(NSZone *)z {
  NSTextBlock *b = [[[self class] alloc] init];
  memcpy(b->_sizes, _sizes, sizeof _sizes); memcpy(b->_edges, _edges, sizeof _edges);
  memcpy(b->_sizeTypes, _sizeTypes, sizeof _sizeTypes); memcpy(b->_edgeTypes, _edgeTypes, sizeof _edgeTypes);
  b->_vertical = _vertical; b->_back = [_back copy];
  for (int i = 0; i < 4; i++) b->_borders[i] = [_borders[i] copy];
  return b;
}
- (void)setValue:(CGFloat)v type:(NSTextBlockValueType)t forDimension:(NSTextBlockDimension)d { if (d < 7) { _sizes[d] = v; _sizeTypes[d] = (unsigned char)t; } }
- (CGFloat)valueForDimension:(NSTextBlockDimension)d { return d < 7 ? _sizes[d] : 0; }
- (NSTextBlockValueType)valueTypeForDimension:(NSTextBlockDimension)d { return d < 7 ? _sizeTypes[d] : 0; }
- (void)setContentWidth:(CGFloat)v type:(NSTextBlockValueType)t { [self setValue:v type:t forDimension:NSTextBlockWidth]; }
- (CGFloat)contentWidth { return _sizes[NSTextBlockWidth]; }
- (NSTextBlockValueType)contentWidthValueType { return _sizeTypes[NSTextBlockWidth]; }
- (void)setWidth:(CGFloat)v type:(NSTextBlockValueType)t forLayer:(NSTextBlockLayer)l edge:(NSRectEdge)e {
  if (l < -1 || l > 1 || e > 3) return;
  _edges[l + 1][e] = v; _edgeTypes[l + 1][e] = (unsigned char)t;
}
- (void)setWidth:(CGFloat)v type:(NSTextBlockValueType)t forLayer:(NSTextBlockLayer)l { for (int e = 0; e < 4; e++) [self setWidth:v type:t forLayer:l edge:(NSRectEdge)e]; }
- (CGFloat)widthForLayer:(NSTextBlockLayer)l edge:(NSRectEdge)e { return l < -1 || l > 1 || e > 3 ? 0 : _edges[l + 1][e]; }
- (NSTextBlockValueType)widthValueTypeForLayer:(NSTextBlockLayer)l edge:(NSRectEdge)e { return l < -1 || l > 1 || e > 3 ? 0 : _edgeTypes[l + 1][e]; }
- (void)setBorderColor:(NSColor *)c forEdge:(NSRectEdge)e { if (e > 3) return; [_borders[e] autorelease]; _borders[e] = [c copy]; }
- (void)setBorderColor:(NSColor *)c { for (int e = 0; e < 4; e++) [self setBorderColor:c forEdge:(NSRectEdge)e]; }
- (NSColor *)borderColorForEdge:(NSRectEdge)e { return e > 3 ? nil : _borders[e]; }
@synthesize backgroundColor = _back, verticalAlignment = _vertical;
@end

@implementation NSTextTable
@synthesize numberOfColumns = _columns, layoutAlgorithm = _algorithm, collapsesBorders = _collapses, hidesEmptyCells = _hides;
- (id)copyWithZone:(NSZone *)z {
  NSTextTable *t = [super copyWithZone:z];
  t->_columns = _columns; t->_algorithm = _algorithm; t->_collapses = _collapses; t->_hides = _hides;
  return t;
}
@end

@implementation NSTextTableBlock
@synthesize table = _table, startingRow = _row, rowSpan = _rows, startingColumn = _column, columnSpan = _columns;
- (id)initWithTable:(NSTextTable *)t startingRow:(NSInteger)r rowSpan:(NSInteger)rs startingColumn:(NSInteger)c columnSpan:(NSInteger)cs {
  if ((self = [super init])) { _table = [t retain]; _row = r; _rows = rs; _column = c; _columns = cs; }
  return self;
}
- (void)dealloc { [_table release]; [super dealloc]; }
- (id)copyWithZone:(NSZone *)z {
  NSTextTableBlock *b = [super copyWithZone:z];
  b->_table = [_table retain]; b->_row = _row; b->_rows = _rows; b->_column = _column; b->_columns = _columns;
  return b;
}
@end

static char blocks_key;
@implementation NSParagraphStyle (NSTextBlocks)
- (NSArray *)textBlocks { NSArray *a = objc_getAssociatedObject(self, &blocks_key); return a ? a : [NSArray array]; }
@end
@implementation NSMutableParagraphStyle (NSTextBlocks)
- (void)setTextBlocks:(NSArray *)a { objc_setAssociatedObject(self, &blocks_key, a, OBJC_ASSOCIATION_COPY); }
@end
