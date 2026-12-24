// Trees of objects, and the controller between one and an outline view.
#import "view.h"
#import <AppKit/NSTrees.h>

@implementation NSTreeNode {
@public
  id _object;
  NSTreeNode *_parent; // not kept: it owns this node
  NSMutableArray *_children;
  BOOL _leaf;
}
+ (instancetype)treeNodeWithRepresentedObject:(id)o { return [[[self alloc] initWithRepresentedObject:o] autorelease]; }
- (instancetype)initWithRepresentedObject:(id)o {
  if ((self = [super init])) {
    _object = [o retain];
    _children = [[NSMutableArray alloc] init];
  }
  return self;
}
- (void)dealloc {
  for (NSTreeNode *n in _children) n->_parent = nil;
  [_children release];
  [_object release];
  [super dealloc];
}
- (id)representedObject { return _object; }
- (NSTreeNode *)parentNode { return _parent; }
- (BOOL)isLeaf { return _leaf || ![_children count]; }

// Programs change the list itself, so parents are set when somebody looks.
- (NSArray *)childNodes {
  for (NSTreeNode *n in _children) n->_parent = self;
  return [[_children copy] autorelease];
}
- (NSMutableArray *)mutableChildNodes { return _children; }

- (NSIndexPath *)indexPath {
  if (!_parent) return [[[NSIndexPath alloc] init] autorelease];
  return [[_parent indexPath] indexPathByAddingIndex:[_parent->_children indexOfObjectIdenticalTo:self]];
}
- (NSTreeNode *)descendantNodeAtIndexPath:(NSIndexPath *)p {
  NSTreeNode *n = self;
  for (NSUInteger i = 0; n && i < [p length]; i++) {
    NSUInteger at = [p indexAtPosition:i];
    n = at < [n->_children count] ? [[n childNodes] objectAtIndex:at] : nil;
  }
  return n;
}
- (void)sortWithSortDescriptors:(NSArray *)order recursively:(BOOL)y {
  [_children sortUsingDescriptors:order];
  if (y) for (NSTreeNode *n in _children) [n sortWithSortDescriptors:order recursively:YES];
}
@end

@implementation NSTreeController {
  NSTreeNode *_root;
  NSArray *_order, *_paths;       // what is selected, as nodes
  NSMutableArray *_watched;       // objects whose children are observed
  BOOL _mayBeEmpty, _forgets, _leavesInserted, _changing;
}
@synthesize childrenKeyPath, countKeyPath, leafKeyPath;

- (id)initWithContent:(id)x {
  if ((self = [super initWithContent:nil])) {
    _root = [[NSTreeNode alloc] initWithRepresentedObject:nil];
    _paths = [[NSArray alloc] init];
    _watched = [[NSMutableArray alloc] init];
    if (x) [self setContent:x];
  }
  return self;
}
- (id)initWithCoder:(NSCoder *)c {
  if (!(self = [super initWithCoder:c])) return nil;
  childrenKeyPath = [[c decodeObjectForKey:@"NSTreeContentChildrenKey"] copy];
  countKeyPath = [[c decodeObjectForKey:@"NSTreeContentCountKey"] copy];
  leafKeyPath = [[c decodeObjectForKey:@"NSTreeContentLeafKey"] copy];
  if ([c containsValueForKey:@"NSAvoidsEmptySelection"]) _mayBeEmpty = ![c decodeBoolForKey:@"NSAvoidsEmptySelection"];
  if ([c containsValueForKey:@"NSPreservesSelection"]) _forgets = ![c decodeBoolForKey:@"NSPreservesSelection"];
  if ([c containsValueForKey:@"NSSelectsInsertedObjects"]) _leavesInserted = ![c decodeBoolForKey:@"NSSelectsInsertedObjects"];
  return self;
}
- (void)dealloc {
  [self _unwatch];
  [_watched release];
  [_root release];
  [_order release];
  [_paths release];
  [childrenKeyPath release];
  [countKeyPath release];
  [leafKeyPath release];
  [super dealloc];
}

// ---- From the objects to the nodes

+ (BOOL)automaticallyNotifiesObserversForKey:(NSString *)k {
  static NSSet *own;
  if (!own) own = [[NSSet alloc] initWithObjects:@"selectionIndexPaths", @"selectionIndexPath", @"selectedNodes", nil];
  return ![own containsObject:k] && [super automaticallyNotifiesObserversForKey:k];
}
- (void)_unwatch {
  for (id o in _watched) [o removeObserver:self forKeyPath:childrenKeyPath];
  [_watched removeAllObjects];
}
- (void)observeValueForKeyPath:(NSString *)k ofObject:(id)o change:(NSDictionary *)c context:(void *)x {
  if (!_changing) [self rearrangeObjects];
}
static NSArray *listed(id x) {
  return !x ? nil : [x isKindOfClass:[NSArray class]] ? x : [x isKindOfClass:[NSSet class]] ? [x allObjects] : [NSArray arrayWithObject:x];
}
// An object keeps its node, so that views remember what is open.
- (void)_fill:(NSTreeNode *)n with:(NSArray *)objects known:(NSMapTable *)known depth:(int)depth {
  NSMutableArray *children = [NSMutableArray array];
  for (id o in objects) {
    NSTreeNode *c = [[[known objectForKey:o] retain] autorelease];
    if (c) [known removeObjectForKey:o];
    else c = [NSTreeNode treeNodeWithRepresentedObject:o];
    c->_leaf = leafKeyPath && [[o valueForKeyPath:leafKeyPath] boolValue];
    if (childrenKeyPath && !c->_leaf && depth < 64) {
      [o addObserver:self forKeyPath:childrenKeyPath options:0 context:NULL];
      [_watched addObject:o];
    }
    NSArray *below = childrenKeyPath && !c->_leaf && depth < 64 ? listed([o valueForKeyPath:childrenKeyPath]) : nil;
    [self _fill:c with:below known:known depth:depth + 1];
    [children addObject:c];
  }
  if ([_order count]) children = [[[self _sorted:children] mutableCopy] autorelease];
  [n->_children setArray:children];
  [n childNodes];
}
- (NSArray *)_sorted:(NSArray *)nodes {
  NSArray *order = _order;
  return [nodes sortedArrayUsingComparator:^NSComparisonResult(NSTreeNode *a, NSTreeNode *b) {
    for (NSSortDescriptor *d in order) {
      NSComparisonResult r = [d compareObject:a->_object toObject:b->_object];
      if (r != NSOrderedSame) return r;
    }
    return NSOrderedSame;
  }];
}
static void collect(NSTreeNode *n, NSMapTable *known) {
  for (NSTreeNode *c in n->_children) {
    [known setObject:c forKey:c->_object];
    collect(c, known);
  }
}
static BOOL holds(NSTreeNode *root, NSTreeNode *n) {
  while (n && n != root) {
    if (n->_parent && [n->_parent->_children indexOfObjectIdenticalTo:n] == NSNotFound) return NO;
    n = n->_parent;
  }
  return n == root;
}
- (void)rearrangeObjects {
  [self _selecting:YES];
  [self willChangeValueForKey:@"arrangedObjects"];
  NSMapTable *known = [NSMapTable mapTableWithKeyOptions:NSPointerFunctionsObjectPointerPersonality valueOptions:0];
  collect(_root, known);
  [self _unwatch];
  [self _fill:_root with:listed([self content]) known:known depth:0];
  [self didChangeValueForKey:@"arrangedObjects"];
  [self _choose:_forgets ? nil : _paths];
  [self _selecting:NO];
}
- (void)setContent:(id)x {
  [self willChangeValueForKey:@"content"];
  [self _replace:[x isKindOfClass:[NSArray class]] ? [[x mutableCopy] autorelease] : x];
  [self didChangeValueForKey:@"content"];
  [self rearrangeObjects];
}
- (void)setChildrenKeyPath:(NSString *)k {
  [self _unwatch];
  [childrenKeyPath autorelease];
  childrenKeyPath = [k copy];
  if ([self content]) [self rearrangeObjects];
}
- (id)contentArray { return listed([self content]); }
- (void)setContentArray:(id)x { [self setContent:x]; }
- (NSTreeNode *)arrangedObjects { return _root; }
- (NSArray *)sortDescriptors { return _order; }
- (void)setSortDescriptors:(NSArray *)a {
  [_order autorelease];
  _order = [a copy];
  [self rearrangeObjects];
}

// ---- The selection

static NSString *const following[] = {@"selectionIndexPaths", @"selectionIndexPath", @"selectedNodes", @"selectedObjects", @"selection"};
- (void)_selecting:(BOOL)begins {
  for (int i = 0; i < 5; i++) {
    if (begins) [self willChangeValueForKey:following[i]];
    else [self didChangeValueForKey:following[4 - i]];
  }
}
- (void)_choose:(NSArray *)nodes {
  NSMutableArray *a = [NSMutableArray array];
  for (NSTreeNode *n in nodes) if (n != _root && holds(_root, n)) [a addObject:n];
  if (![a count] && !_mayBeEmpty && [_root->_children count]) [a addObject:[_root->_children objectAtIndex:0]];
  [_paths autorelease];
  _paths = [a copy];
}
- (NSArray *)selectedNodes { return _paths; }
- (NSArray *)selectedObjects {
  NSMutableArray *a = [NSMutableArray array];
  for (NSTreeNode *n in _paths) [a addObject:n->_object];
  return a;
}
- (NSArray *)selectionIndexPaths {
  NSMutableArray *a = [NSMutableArray array];
  for (NSTreeNode *n in _paths) [a addObject:[n indexPath]];
  return a;
}
- (NSIndexPath *)selectionIndexPath { return [[_paths firstObject] indexPath]; }
- (BOOL)setSelectionIndexPaths:(NSArray *)all {
  NSMutableArray *nodes = [NSMutableArray array];
  for (NSIndexPath *p in all) {
    NSTreeNode *n = [_root descendantNodeAtIndexPath:p];
    if (n) [nodes addObject:n];
  }
  if ([nodes isEqual:_paths]) return NO;
  [self _selecting:YES];
  [self _choose:nodes];
  [self _selecting:NO];
  return YES;
}
- (BOOL)setSelectionIndexPath:(NSIndexPath *)p { return [self setSelectionIndexPaths:p ? [NSArray arrayWithObject:p] : [NSArray array]]; }
- (BOOL)addSelectionIndexPaths:(NSArray *)all { return [self setSelectionIndexPaths:[[self selectionIndexPaths] arrayByAddingObjectsFromArray:all]]; }
- (BOOL)removeSelectionIndexPaths:(NSArray *)all {
  NSMutableArray *a = [[[self selectionIndexPaths] mutableCopy] autorelease];
  [a removeObjectsInArray:all];
  return [self setSelectionIndexPaths:a];
}
- (BOOL)avoidsEmptySelection { return !_mayBeEmpty; }
- (void)setAvoidsEmptySelection:(BOOL)y { _mayBeEmpty = !y; }
- (BOOL)preservesSelection { return !_forgets; }
- (void)setPreservesSelection:(BOOL)y { _forgets = !y; }
- (BOOL)selectsInsertedObjects { return !_leavesInserted; }
- (void)setSelectsInsertedObjects:(BOOL)y { _leavesInserted = !y; }

// ---- Changes go to the objects, the nodes follow

- (NSMutableArray *)_listOf:(NSTreeNode *)n {
  if (n == _root) return [[self content] isKindOfClass:[NSMutableArray class]] ? [self content] : nil;
  return childrenKeyPath ? [n->_object mutableArrayValueForKeyPath:childrenKeyPath] : nil;
}
- (void)_put:(id)o at:(NSIndexPath *)p {
  NSUInteger last = [p length];
  if (!o || !last) return;
  NSTreeNode *over = [_root descendantNodeAtIndexPath:[p indexPathByRemovingLastIndex]];
  if (!over) [NSException raise:NSRangeException format:@"%@: nothing at %@", self, p];
  if (over == _root && ![[self content] isKindOfClass:[NSMutableArray class]]) [self _replace:[NSMutableArray arrayWithArray:listed([self content])]];
  NSMutableArray *list = [self _listOf:over];
  [list insertObject:o atIndex:MIN([p indexAtPosition:last - 1], [list count])];
}
- (void)_take:(NSTreeNode *)n {
  NSTreeNode *over = n->_parent;
  if (!over) return;
  NSMutableArray *list = [self _listOf:over];
  NSUInteger at = [list indexOfObjectIdenticalTo:n->_object];
  if (at != NSNotFound) [list removeObjectAtIndex:at];
}
// Several changes, after which the nodes are put in order once.
- (void)_change:(void (^)(void))work {
  _changing = YES;
  @try { work(); } @finally { _changing = NO; }
  [self rearrangeObjects];
}
static NSTreeNode *node_of(NSTreeNode *n, id o) {
  for (NSTreeNode *c in n->_children) {
    if (c->_object == o) return c;
    NSTreeNode *d = node_of(c, o);
    if (d) return d;
  }
  return nil;
}
- (void)insertObject:(id)o atArrangedObjectIndexPath:(NSIndexPath *)p {
  if (o) [self insertObjects:[NSArray arrayWithObject:o] atArrangedObjectIndexPaths:[NSArray arrayWithObject:p]];
}
- (void)insertObjects:(NSArray *)all atArrangedObjectIndexPaths:(NSArray *)places {
  for (NSUInteger i = 0; i < MIN([all count], [places count]); i++)
    [self _change:^{ [self _put:[all objectAtIndex:i] at:[places objectAtIndex:i]]; }];
  if (_leavesInserted) return;
  NSMutableArray *nodes = [NSMutableArray array];
  for (id o in all) {
    NSTreeNode *n = node_of(_root, o);
    if (n) [nodes addObject:n];
  }
  [self _selecting:YES];
  [self _choose:nodes];
  [self _selecting:NO];
}
- (void)removeObjectsAtArrangedObjectIndexPaths:(NSArray *)all {
  NSMutableArray *nodes = [NSMutableArray array];
  for (NSIndexPath *p in all) {
    NSTreeNode *n = [_root descendantNodeAtIndexPath:p];
    if (n && n != _root) [nodes addObject:n];
  }
  [self _change:^{ for (NSTreeNode *n in nodes) [self _take:n]; }];
}
- (void)removeObjectAtArrangedObjectIndexPath:(NSIndexPath *)p { [self removeObjectsAtArrangedObjectIndexPaths:[NSArray arrayWithObject:p]]; }
- (void)moveNodes:(NSArray *)all toIndexPath:(NSIndexPath *)p {
  if (![p length]) return;
  NSTreeNode *over = [_root descendantNodeAtIndexPath:[p indexPathByRemovingLastIndex]];
  if (!over) return;
  [self _change:^{
    NSUInteger at = [p indexAtPosition:[p length] - 1];
    for (NSTreeNode *n in all) {
      id o = [[n->_object retain] autorelease];
      // One that comes from before the place leaves a gap there.
      if (n->_parent == over && [over->_children indexOfObjectIdenticalTo:n] < at) at--;
      [self _take:n];
      NSMutableArray *list = [self _listOf:over];
      [list insertObject:o atIndex:MIN(at, [list count])];
      at++;
    }
  }];
}
- (void)moveNode:(NSTreeNode *)n toIndexPath:(NSIndexPath *)p { [self moveNodes:[NSArray arrayWithObject:n] toIndexPath:p]; }

- (BOOL)canInsert { return [self canAdd]; }
- (BOOL)canAddChild { return [self canAdd] && [_paths count]; }
- (BOOL)canInsertChild { return [self canAddChild]; }
- (void)_new:(NSIndexPath *)p {
  id o = [self newObject];
  [self insertObject:o atArrangedObjectIndexPath:p];
  [o release];
}
- (void)addObject:(id)o { [self insertObject:o atArrangedObjectIndexPath:[NSIndexPath indexPathWithIndex:[_root->_children count]]]; }
- (void)add:(id)s {
  id o = [self newObject];
  [self addObject:o];
  [o release];
}
- (void)insert:(id)s { [self _new:[self selectionIndexPath] ?: [NSIndexPath indexPathWithIndex:0]]; }
- (void)addChild:(id)s {
  NSTreeNode *n = [_paths firstObject];
  if (n) [self _new:[[n indexPath] indexPathByAddingIndex:[n->_children count]]];
}
- (void)insertChild:(id)s {
  NSTreeNode *n = [_paths firstObject];
  if (n) [self _new:[[n indexPath] indexPathByAddingIndex:0]];
}
- (void)remove:(id)s { [self removeObjectsAtArrangedObjectIndexPaths:[self selectionIndexPaths]]; }
@end
