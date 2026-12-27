// Rows of the Touch Bar. No computer with anyOS has one, so programs only
// build them: they keep what was set, know their items and are never touched.
#import "kit.h"
#import <objc/runtime.h>

@implementation NSScrubberSelectionStyle
+ (NSScrubberSelectionStyle *)outlineOverlayStyle { static NSScrubberSelectionStyle *s; if (!s) s = [[self alloc] init]; return s; }
+ (NSScrubberSelectionStyle *)roundedBackgroundStyle { static NSScrubberSelectionStyle *s; if (!s) s = [[self alloc] init]; return s; }
- (id)initWithCoder:(NSCoder *)c { return [self init]; } - (void)encodeWithCoder:(NSCoder *)c { }
- (NSView *)makeSelectionView { return nil; }
@end
@implementation NSScrubberArrangedView
@synthesize selected = _selected, highlighted = _highlighted;
@end
@implementation NSScrubberSelectionView @end
@implementation NSScrubberItemView @end
@implementation NSScrubberTextItemView
@synthesize textField = _textField;
- (id)initWithFrame:(NSRect)r {
  if (!(self = [super initWithFrame:r])) return nil;
  _textField = [[NSTextField labelWithString:@""] retain]; [_textField setFrame:[self bounds]]; [_textField setAutoresizingMask:NSViewWidthSizable | NSViewHeightSizable]; [self addSubview:_textField]; return self;
}
- (void)dealloc { [_textField release]; [super dealloc]; }
- (NSString *)title { return [_textField stringValue]; } - (void)setTitle:(NSString *)t { [_textField setStringValue:t ? t : @""]; }
@end
@implementation NSScrubberImageItemView
@synthesize imageView = _imageView, imageAlignment = _imageAlignment;
- (id)initWithFrame:(NSRect)r {
  if (!(self = [super initWithFrame:r])) return nil;
  _imageView = [[NSImageView alloc] initWithFrame:[self bounds]]; [_imageView setAutoresizingMask:NSViewWidthSizable | NSViewHeightSizable]; [self addSubview:_imageView]; return self;
}
- (void)dealloc { [_imageView release]; [super dealloc]; }
- (NSImage *)image { return [_imageView image]; } - (void)setImage:(NSImage *)i { [_imageView setImage:i]; }
@end

@implementation NSScrubberLayout { @public __weak NSScrubber *_scrubber; }
- (id)initWithCoder:(NSCoder *)c { return [self init]; } - (void)encodeWithCoder:(NSCoder *)c { }
- (NSScrubber *)scrubber { return _scrubber; } - (NSRect)visibleRect { return [_scrubber bounds]; } - (NSSize)scrubberContentSize { return [_scrubber bounds].size; }
- (void)invalidateLayout { } - (void)prepareLayout { }
@end
@implementation NSScrubberFlowLayout
@synthesize itemSpacing = _itemSpacing, itemSize = _itemSize;
- (id)init { if ((self = [super init])) { _itemSpacing = 0; _itemSize = NSMakeSize(50, 30); } return self; }
- (void)invalidateLayoutForItemsAtIndexes:(NSIndexSet *)i { [self invalidateLayout]; }
@end
@implementation NSScrubberProportionalLayout
@synthesize numberOfVisibleItems = _numberOfVisibleItems;
- (id)init { return [self initWithNumberOfVisibleItems:7]; }
- (id)initWithNumberOfVisibleItems:(NSInteger)n { if ((self = [super init])) _numberOfVisibleItems = n; return self; }
@end

@implementation NSScrubber { __weak id _dataSource, _delegate; NSScrubberLayout *_scrubberLayout; NSMutableDictionary *_kinds; NSInteger _count; }
@synthesize selectedIndex = _selectedIndex, mode = _mode, itemAlignment = _itemAlignment, continuous = _continuous, floatsSelectionViews = _floats, showsArrowButtons = _arrows, showsAdditionalContentIndicators = _more;
@synthesize selectionBackgroundStyle = _behind, selectionOverlayStyle = _above, backgroundColor = _colour, backgroundView = _back;
- (id)initWithFrame:(NSRect)r { if ((self = [super initWithFrame:r])) { _selectedIndex = -1; _kinds = [[NSMutableDictionary alloc] init]; [self setScrubberLayout:[[[NSScrubberFlowLayout alloc] init] autorelease]]; } return self; }
- (void)dealloc { _scrubberLayout->_scrubber = nil; [_scrubberLayout release]; [_kinds release]; [_behind release]; [_above release]; [_colour release]; [_back release]; [super dealloc]; }
- (id)dataSource { return _dataSource; } - (void)setDataSource:(id)d { _dataSource = d; [self reloadData]; } - (id)delegate { return _delegate; } - (void)setDelegate:(id)d { _delegate = d; }
- (NSScrubberLayout *)scrubberLayout { return _scrubberLayout; }
- (void)setScrubberLayout:(NSScrubberLayout *)l { if (l == _scrubberLayout) return; if (_scrubberLayout) _scrubberLayout->_scrubber = nil; [_scrubberLayout release]; _scrubberLayout = [l retain]; if (l) l->_scrubber = self; }
- (NSInteger)numberOfItems { return _count; } - (NSInteger)highlightedIndex { return -1; }
- (void)reloadData { id d = _dataSource; _count = d ? [d numberOfItemsForScrubber:self] : 0; if (_selectedIndex >= _count) _selectedIndex = -1; }
- (void)performSequentialBatchUpdates:(void (^)(void))b { b(); [self reloadData]; }
- (void)insertItemsAtIndexes:(NSIndexSet *)i { [self reloadData]; } - (void)removeItemsAtIndexes:(NSIndexSet *)i { [self reloadData]; } - (void)reloadItemsAtIndexes:(NSIndexSet *)i { } - (void)moveItemAtIndex:(NSInteger)o toIndex:(NSInteger)n { }
- (void)scrollItemAtIndex:(NSInteger)i toAlignment:(NSScrubberAlignment)a { } - (NSScrubberItemView *)itemViewForItemAtIndex:(NSInteger)i { return nil; }
- (void)registerClass:(Class)c forItemIdentifier:(NSString *)i { if (c) [_kinds setObject:c forKey:i]; else [_kinds removeObjectForKey:i]; } - (void)registerNib:(NSNib *)n forItemIdentifier:(NSString *)i { if (n) [_kinds setObject:n forKey:i]; else [_kinds removeObjectForKey:i]; }
- (NSScrubberItemView *)makeItemWithIdentifier:(NSString *)i owner:(id)o {
  id kind = [_kinds objectForKey:i], made = nil;
  if ([kind isKindOfClass:[NSNib class]]) { NSArray *all = nil; [kind instantiateWithOwner:o topLevelObjects:&all]; for (id each in all) if ([each isKindOfClass:[NSScrubberItemView class]]) made = each; }
  else if (kind) made = [[[(Class)kind alloc] initWithFrame:NSMakeRect(0, 0, 50, 30)] autorelease];
  [made setIdentifier:i]; return made;
}
@end
@implementation NSCandidateListTouchBarItem { __weak id _delegate, _client; NSArray *_candidates; }
@synthesize allowsCollapsing = _allowsCollapsing, allowsTextInputContextCandidates = _allowsCandidates, collapsed = _collapsed;
- (void)dealloc { [_candidates release]; [super dealloc]; }
- (id)delegate { return _delegate; } - (void)setDelegate:(id)d { _delegate = d; } - (id)client { return _client; } - (void)setClient:(id)c { _client = c; }
- (BOOL)isCandidateListVisible { return NO; } - (NSArray *)candidates { return _candidates ? _candidates : [NSArray array]; }
- (void)updateWithInsertionPointVisibility:(BOOL)y { } - (void)setCandidates:(NSArray *)c forSelectedRange:(NSRange)r inString:(NSString *)s { [c retain]; [_candidates release]; _candidates = c; }
@end
