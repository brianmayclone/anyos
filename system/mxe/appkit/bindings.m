// Bindings: a value of a control follows a value of the program, and back.
#import "view.h"
#import <AppKit/NSTrees.h>
NAMED(NSValueBinding, "value") NAMED(NSEnabledBinding, "enabled") NAMED(NSHiddenBinding, "hidden") NAMED(NSSelectedTagBinding, "selectedTag") NAMED(NSSelectedIndexBinding, "selectedIndex") NAMED(NSTitleBinding, "title") NAMED(NSValueTransformerNameBindingOption, "NSValueTransformerName")

@interface MXEDefaults : NSObject // the preferences as an object with values
@end
@implementation MXEDefaults
- (id)valueForKey:(NSString *)k { return [[NSUserDefaults standardUserDefaults] objectForKey:k]; }
- (void)setValue:(id)v forKey:(NSString *)k { [self willChangeValueForKey:k]; if (v) [[NSUserDefaults standardUserDefaults] setObject:v forKey:k]; else [[NSUserDefaults standardUserDefaults] removeObjectForKey:k]; [self didChangeValueForKey:k]; }
@end
@implementation NSUserDefaultsController { MXEDefaults *_values; }
+ (NSUserDefaultsController *)sharedUserDefaultsController { static NSUserDefaultsController *c; static dispatch_once_t o; dispatch_once(&o, ^{ c = [[NSUserDefaultsController alloc] init]; }); return c; }
- (id)init { if ((self = [super init])) _values = [[MXEDefaults alloc] init]; return self; } - (void)dealloc { [_values release]; [super dealloc]; }
- (id)initWithCoder:(NSCoder *)c { [self release]; return [[NSUserDefaultsController sharedUserDefaultsController] retain]; } - (void)encodeWithCoder:(NSCoder *)c { } - (NSUserDefaults *)defaults { return [NSUserDefaults standardUserDefaults]; } - (id)values { return _values; } - (void)save:(id)s { } - (BOOL)appliesImmediately { return YES; } - (void)setAppliesImmediately:(BOOL)y { }
@end

static NSString *combined(NSString *name); static void show_combined(id o, NSString *key), show_font(id o, NSString *name, id v);
static NSArray *chosen_paths(NSOutlineView *o); static void choose_paths(NSOutlineView *o, NSArray *paths);
@interface MXEBinding : NSObject { @public id _owner, _object; NSString *_name, *_path; NSString *_watched; NSDictionary *_options; id _transformer; BOOL _busy; }
@end
@implementation MXEBinding
// Of a column: the rows, and what to ask each of them.
- (NSArray *)rows { NSRange d = [_path rangeOfString:@"."]; id a = [_object valueForKeyPath:d.location == NSNotFound ? _path : [_path substringToIndex:d.location]]; return [a isKindOfClass:[NSArray class]] ? a : nil; }
- (NSString *)watched { NSRange d = [_owner isKindOfClass:[NSTableColumn class]] ? [_path rangeOfString:@"."] : NSMakeRange(NSNotFound, 0); return d.location == NSNotFound ? _path : [_path substringToIndex:d.location]; }
- (id)valueOfRow:(NSInteger)r { NSArray *a = [self rows]; if (r < 0 || r >= (NSInteger)[a count]) return nil; id o = [a objectAtIndex:(NSUInteger)r]; NSRange d = [_path rangeOfString:@"."]; if (d.location != NSNotFound) o = [o valueForKeyPath:[_path substringFromIndex:d.location + 1]]; return _transformer ? [_transformer transformedValue:o] : o; }
- (void)setValue:(id)v ofRow:(NSInteger)r { NSArray *a = [self rows]; NSRange d = [_path rangeOfString:@"."]; if (r < 0 || r >= (NSInteger)[a count] || d.location == NSNotFound) return; if (_transformer) { if (![[_transformer class] allowsReverseTransformation]) return; v = [_transformer reverseTransformedValue:v]; } [[a objectAtIndex:(NSUInteger)r] setValue:v forKeyPath:[_path substringFromIndex:d.location + 1]]; }
// The owner may be gone by now.
- (void)dealloc { [_object removeObserver:self forKeyPath:_watched]; [_watched release]; [_object release]; [_name release]; [_path release]; [_options release]; [_transformer release]; [super dealloc]; }
- (void)show {
  if ([_owner isKindOfClass:[NSTableColumn class]]) { [[_owner tableView] reloadData]; return; }
  if ([_owner isKindOfClass:[NSTableView class]] && [_name isEqual:@"content"]) { [_owner reloadData]; return; }
  if (_busy) return; _busy = YES; @try { if ([_owner isKindOfClass:[NSOutlineView class]] && [_name isEqual:@"selectionIndexPaths"]) { choose_paths(_owner, [_object valueForKeyPath:_path]); return; } if ([_owner isKindOfClass:[NSTableView class]] && [_name isEqual:@"selectionIndexes"]) { NSIndexSet *s = [_object valueForKeyPath:_path]; if (s && ![s isEqual:[_owner selectedRowIndexes]]) [_owner selectRowIndexes:s byExtendingSelection:NO]; return; } id v = [_object valueForKeyPath:_path]; if (_transformer) v = [_transformer transformedValue:v];
    if ([_name isEqual:NSValueBinding]) { if ([_owner isKindOfClass:[NSButton class]] && ![_owner isKindOfClass:[NSPopUpButton class]]) [_owner setState:[v integerValue]]; else [_owner setObjectValue:v]; }
    else if ([_owner isKindOfClass:[NSPopUpButton class]] && [_name hasPrefix:@"content"]) [_owner _offer:v as:_name]; else if ([_owner isKindOfClass:[NSPopUpButton class]] && [_name isEqual:@"selectedValue"]) [_owner selectItemWithTitle:[v description]]; else if ([_owner isKindOfClass:[NSPopUpButton class]] && [_name isEqual:@"selectedObject"]) [(NSPopUpButton *)_owner selectItemAtIndex:v ? [(NSPopUpButton *)_owner indexOfItemWithRepresentedObject:v] : -1];
    else if ([_name isEqual:NSSelectedTagBinding] && [_owner respondsToSelector:@selector(selectItemWithTag:)]) [_owner selectItemWithTag:[v integerValue]]; else if ([_name isEqual:NSSelectedIndexBinding] && [_owner respondsToSelector:@selector(selectItemAtIndex:)]) [_owner selectItemAtIndex:[v integerValue]]; else if (combined(_name)) show_combined(_owner, combined(_name)); else if ([_name hasPrefix:@"font"] && ![_name isEqual:@"font"]) show_font(_owner, _name, v); else [_owner setValue:v forKey:_name];
  } @catch (NSException *x) { if (getenv("MXE_DEBUG")) NSLog(@"binding %@: %@", _name, x); } @finally { _busy = NO; }
}
- (void)store { if (_busy || [_owner isKindOfClass:[NSTableView class]] != [_name hasPrefix:@"selectionIndex"]) return; id v; if ([_name isEqual:@"selectionIndexPaths"]) v = chosen_paths(_owner); else if ([_name isEqual:NSValueBinding]) { v = [_owner objectValue]; if ([_owner isKindOfClass:[NSTextField class]] && [[_object valueForKeyPath:_path] isKindOfClass:[NSNumber class]]) v = [NSNumber numberWithDouble:[_owner doubleValue]]; } else if ([_name isEqual:@"selectionIndexes"]) v = [_owner selectedRowIndexes]; else if ([_name isEqual:@"selectedValue"]) v = [(NSPopUpButton *)_owner titleOfSelectedItem]; else if ([_name isEqual:@"selectedObject"]) v = [[(NSPopUpButton *)_owner selectedItem] representedObject]; else if ([_name isEqual:NSSelectedTagBinding]) v = [NSNumber numberWithInteger:[(NSPopUpButton *)_owner selectedTag]]; else if ([_name isEqual:NSSelectedIndexBinding]) v = [NSNumber numberWithInteger:[(NSPopUpButton *)_owner indexOfSelectedItem]]; else return; if (_transformer) { if (![[_transformer class] allowsReverseTransformation]) return; v = [_transformer reverseTransformedValue:v]; } _busy = YES; @try { [_object setValue:v forKeyPath:_path]; } @finally { _busy = NO; } }
- (void)observeValueForKeyPath:(NSString *)k ofObject:(id)o change:(NSDictionary *)c context:(void *)x { [self show]; }
@end
static char bindings_key;
@implementation NSObject (NSKeyValueBindingCreation)
- (void)bind:(NSString *)b toObject:(id)o withKeyPath:(NSString *)k options:(NSDictionary *)d {
  if (!o || !k) return; [self unbind:b]; NSMutableDictionary *all = objc_getAssociatedObject(self, &bindings_key); if (!all) { all = [NSMutableDictionary dictionary]; objc_setAssociatedObject(self, &bindings_key, all, OBJC_ASSOCIATION_RETAIN); } MXEBinding *n = [[[MXEBinding alloc] init] autorelease]; n->_owner = self; n->_object = [o retain]; n->_name = [b copy]; n->_path = [k copy]; n->_options = [d copy];
  NSString *t = [d objectForKey:NSValueTransformerNameBindingOption]; Class c = NSClassFromString(@"NSValueTransformer"); if (t && [c respondsToSelector:@selector(valueTransformerForName:)]) n->_transformer = [[c performSelector:@selector(valueTransformerForName:) withObject:t] retain]; n->_watched = [[n watched] copy]; [o addObserver:n forKeyPath:n->_watched options:0 context:NULL]; [all setObject:n forKey:b]; [n show];
}
- (void)unbind:(NSString *)b { [(NSMutableDictionary *)objc_getAssociatedObject(self, &bindings_key) removeObjectForKey:b]; }
- (NSDictionary *)infoForBinding:(NSString *)b { MXEBinding *n = [(NSDictionary *)objc_getAssociatedObject(self, &bindings_key) objectForKey:b]; return n ? [NSDictionary dictionaryWithObjectsAndKeys:n->_object, @"NSObservedObject", n->_path, @"NSObservedKeyPath", n->_options, @"NSOptions", nil] : nil; }
@end
// What a table shows without a source.
static MXEBinding *binding_of(id o, NSString *name) { return [(NSDictionary *)objc_getAssociatedObject(o, &bindings_key) objectForKey:name]; }

// Several conditions for one property are called enabled, enabled2, enabled3 …:
// a view is enabled or editable if all of them hold, and hidden if one does.
static NSString *combined(NSString *name) {
  for (NSString *k in [NSArray arrayWithObjects:NSEnabledBinding, NSHiddenBinding, @"editable", nil])
    if ([name hasPrefix:k] && [[name substringFromIndex:[k length]] integerValue] >= 0 && [name length] <= [k length] + 2) return k;
  return nil;
}
static void show_combined(id o, NSString *key) {
  BOOL any = [key isEqual:NSHiddenBinding], result = !any;
  NSDictionary *all = objc_getAssociatedObject(o, &bindings_key);
  for (NSString *name in all) {
    if (![combined(name) isEqual:key]) continue;
    MXEBinding *b = [all objectForKey:name];
    id v = [b->_object valueForKeyPath:b->_path];
    if (b->_transformer) v = [b->_transformer transformedValue:v];
    if ([v boolValue] == any) result = any;
  }
  [o setValue:[NSNumber numberWithBool:result] forKey:key];
}
// Parts of a font: fontBold, fontItalic, fontSize, fontName.
static void show_font(id o, NSString *name, id v) {
  NSFont *f = [o font];
  NSFontManager *m = [NSFontManager sharedFontManager];
  if (!f || !v) return;
  if ([name isEqual:@"fontBold"]) f = [v boolValue] ? [m convertFont:f toHaveTrait:NSBoldFontMask] : [m convertFont:f toNotHaveTrait:NSBoldFontMask];
  else if ([name isEqual:@"fontItalic"]) f = [v boolValue] ? [m convertFont:f toHaveTrait:NSItalicFontMask] : [m convertFont:f toNotHaveTrait:NSItalicFontMask];
  else if ([name isEqual:@"fontSize"]) f = [m convertFont:f toSize:[v doubleValue]];
  else if ([name isEqual:@"fontName"]) f = [NSFont fontWithName:v size:[f pointSize]];
  if (f) [o setFont:f];
}
MXEBinding *table_binding(NSTableView *t) { MXEBinding *b = binding_of(t, @"content"); if (b) return b; for (NSTableColumn *c in [t tableColumns]) if ((b = binding_of(c, NSValueBinding))) return b; return nil; }
NSInteger bound_rows(NSTableView *t) { return (NSInteger)[[table_binding(t) rows] count]; }
// The uppermost node of the tree that an outline view shows.
id bound_tree(NSTableView *t) { MXEBinding *b = binding_of(t, @"content"); id v = b ? [b->_object valueForKeyPath:b->_path] : nil; return [v isKindOfClass:[NSTreeNode class]] ? v : nil; }
// What a column shows of an object: the whole one unless it is bound itself.
id bound_member(NSTableColumn *c, id o) {
  MXEBinding *b = binding_of(c, NSValueBinding);
  if (!b) return o;
  NSRange d = [b->_path rangeOfString:@"."];
  if (d.location != NSNotFound) o = [o valueForKeyPath:[b->_path substringFromIndex:d.location + 1]];
  return b->_transformer ? [b->_transformer transformedValue:o] : o;
}
static NSArray *chosen_paths(NSOutlineView *o) {
  NSMutableArray *a = [NSMutableArray array];
  [[o selectedRowIndexes] enumerateIndexesUsingBlock:^(NSUInteger r, BOOL *stop) {
    id n = [o itemAtRow:(NSInteger)r];
    if ([n isKindOfClass:[NSTreeNode class]]) [a addObject:[n indexPath]];
  }];
  return a;
}
static void choose_paths(NSOutlineView *o, NSArray *paths) {
  NSMutableIndexSet *rows = [NSMutableIndexSet indexSet];
  for (NSIndexPath *p in paths) {
    NSTreeNode *n = [bound_tree(o) descendantNodeAtIndexPath:p];
    NSInteger r = n ? [o rowForItem:n] : -1;
    if (r >= 0) [rows addIndex:(NSUInteger)r];
  }
  if (![rows isEqual:[o selectedRowIndexes]]) [o selectRowIndexes:rows byExtendingSelection:NO];
}
BOOL is_bound(NSTableColumn *c) { return binding_of(c, NSValueBinding) != nil; }
id bound_value(NSTableView *t, NSTableColumn *c, NSInteger r) { MXEBinding *b = binding_of(c, NSValueBinding); if (b) return [b valueOfRow:r]; NSArray *a = [binding_of(t, @"content") rows]; return r >= 0 && r < (NSInteger)[a count] ? [a objectAtIndex:(NSUInteger)r] : nil; }
void store_bound(NSTableColumn *c, NSInteger r, id v) { [binding_of(c, NSValueBinding) setValue:v ofRow:r]; }
@implementation NSControl (MXEBindings)
- (void)_store { for (MXEBinding *b in [(NSDictionary *)objc_getAssociatedObject(self, &bindings_key) allValues]) [b store]; }
@end
@interface NSNibBindingConnector : NSObject { id _source, _destination; NSString *_binding, *_path; NSDictionary *_options; }
@end
@implementation NSNibBindingConnector
- (id)initWithCoder:(NSCoder *)c { if ((self = [super init])) { _source = [[c decodeObjectForKey:@"NSSource"] retain]; _destination = [[c decodeObjectForKey:@"NSDestination"] retain]; _binding = [[c decodeObjectForKey:@"NSBinding"] copy]; _path = [[c decodeObjectForKey:@"NSKeyPath"] copy]; _options = [[c decodeObjectForKey:@"NSOptions"] copy]; } return self; }
- (void)dealloc { [_source release]; [_destination release]; [_binding release]; [_path release]; [_options release]; [super dealloc]; }
- (void)_connect { [_source bind:_binding toObject:_destination withKeyPath:_path options:_options]; }
@end
