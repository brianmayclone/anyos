// Controllers of a view: they load it, follow it in the chain of responders
// and hear when it comes into sight.
#import "nib.h"

@interface NSViewController (MXEStages) - (void)_willShow:(BOOL)y; - (void)_didShow:(BOOL)y; @end

// Tells the controllers in a tree of views, those outside first.
void controllers_will_show(NSView *v, BOOL y) { if (!v) return; if (v->_controller) [v->_controller _willShow:y]; for (NSView *s in [v subviews]) controllers_will_show(s, y); }
void controllers_did_show(NSView *v, BOOL y) { if (!v) return; if (v->_controller) [v->_controller _didShow:y]; for (NSView *s in [v subviews]) controllers_did_show(s, y); }

@implementation NSView (MXEControllers)
// The controller of a view stands between it and the next responder.
- (void)_follow:(NSResponder *)r { if (_controller) { _next = _controller; _controller->_next = r; } else _next = r; }
@end

@implementation NSViewController { NSView *_view; NSString *_nib, *_title; NSBundle *_bundle; NSString *_folder; NSDictionary *_outside; id _object; NSSize _size; NSMutableArray *_children, *_shown; NSViewController *_parent, *_presenting; id _frame; int _stage; }
- (id)initWithNibName:(NSString *)n bundle:(NSBundle *)b { if ((self = [super init])) { _nib = [n copy]; _bundle = [b retain]; } return self; } - (id)init { return [self initWithNibName:nil bundle:nil]; }
- (id)initWithCoder:(NSCoder *)c {
  if (!(self = [super initWithCoder:c])) return nil;
  _nib = [[c decodeObjectForKey:@"NSNibName"] copy];
  _title = [[c decodeObjectForKey:@"NSTitle"] copy];
  // Objects of the scene that its view refers to. This one is among them and must not keep itself.
  NSMutableDictionary *d = [NSMutableDictionary dictionary];
  NSDictionary *named = [c decodeObjectForKey:@"NSExternalObjectsTableForViewLoading"];
  for (NSString *k in named) { id o = [named objectForKey:k]; [d setObject:o == self ? (id)[NSNull null] : o forKey:k]; }
  _outside = [d copy];
  return self;
}
- (void)_from:(NSStoryboard *)s { [_folder release]; _folder = [[s _folder] copy]; if (!_bundle) _bundle = [[s _bundle] retain]; }
- (void)dealloc {
  if (_view && _view->_controller == self) { _view->_controller = nil; if (_view->_next == self) _view->_next = _next; }
  for (NSViewController *c in _children) c->_parent = nil;
  for (NSViewController *c in _shown) c->_presenting = nil;
  [_children release]; [_shown release]; [_folder release]; [_outside release]; [_frame release]; [_view release]; [_nib release]; [_title release]; [_bundle release]; [_object release]; [super dealloc]; }
- (NSString *)nibName { return _nib; } - (NSBundle *)nibBundle { return _bundle; } - (NSString *)title { return _title; } - (void)setTitle:(NSString *)t { [_title autorelease]; _title = [t copy]; } - (id)representedObject { return _object; } - (void)setRepresentedObject:(id)o { [_object autorelease]; _object = [o retain]; } - (BOOL)isViewLoaded { return _view != nil; }
- (NSNib *)_viewNib {
  if (_folder) return _nib ? [[[NSNib alloc] initWithNibNamed:[_folder stringByAppendingPathComponent:_nib] bundle:_bundle] autorelease] : nil;
  return [[[NSNib alloc] initWithNibNamed:_nib ? _nib : NSStringFromClass([self class]) bundle:_bundle ? _bundle : [NSBundle bundleForClass:[self class]]] autorelease];
}
- (void)loadView {
  NSMutableDictionary *d = [NSMutableDictionary dictionary];
  for (NSString *k in _outside) { id o = [_outside objectForKey:k]; [d setObject:o == [NSNull null] ? self : o forKey:k]; }
  [[self _viewNib] _instantiateWithOwner:self objects:NULL outside:d];
  if (!_view) [self setView:[[[NSView alloc] initWithFrame:NSZeroRect] autorelease]];
}
- (NSView *)view { if (!_view) { [self loadView]; [self viewDidLoad]; } return _view; } - (void)setView:(NSView *)v {
  if (v == _view) return;
  if (_view && _view->_controller == self) { _view->_controller = nil; if (_view->_next == self) _view->_next = _next; }
  [v retain]; [_view release]; _view = v; if (!v) return;
  NSResponder *next = v->_next; v->_controller = self; [v _follow:next == self ? nil : next];
}
- (void)viewDidLoad { } - (void)viewWillAppear { } - (void)viewDidAppear { } - (void)viewWillDisappear { } - (void)viewDidDisappear { } - (void)viewWillLayout { } - (void)viewDidLayout { }
- (void)loadViewIfNeeded { [self view]; } - (void)updateViewConstraints { [_view updateConstraints]; }
- (NSSize)preferredContentSize { return _size; } - (void)setPreferredContentSize:(NSSize)s { _size = s; }

// ---- Coming into sight and leaving it: 0 is out of sight, 1 on the way, 2 seen

- (void)_willShow:(BOOL)y {
  if (y ? _stage != 0 : _stage != 2) return;
  _stage = 1; y ? [self viewWillAppear] : [self viewWillDisappear];
}
- (void)_didShow:(BOOL)y {
  if (_stage != 1) return;
  _stage = y ? 2 : 0; y ? [self viewDidAppear] : [self viewDidDisappear];
}

// ---- Controllers inside others

- (NSViewController *)parentViewController { return _parent; }
- (NSArray *)childViewControllers { return _children ? [NSArray arrayWithArray:_children] : [NSArray array]; }
- (void)setChildViewControllers:(NSArray *)a {
  for (NSViewController *c in [self childViewControllers]) if (![a containsObject:c]) [c removeFromParentViewController];
  for (NSViewController *c in a) if (c->_parent != self) [self addChildViewController:c];
}
- (void)addChildViewController:(NSViewController *)c { [self insertChildViewController:c atIndex:(NSInteger)[_children count]]; }
- (void)insertChildViewController:(NSViewController *)c atIndex:(NSInteger)i {
  [[c retain] autorelease]; [c removeFromParentViewController];
  if (!_children) _children = [[NSMutableArray alloc] init];
  [_children insertObject:c atIndex:MIN((NSUInteger)i, [_children count])]; c->_parent = self;
}
- (void)removeChildViewControllerAtIndex:(NSInteger)i { NSViewController *c = [_children objectAtIndex:(NSUInteger)i]; c->_parent = nil; [_children removeObjectAtIndex:(NSUInteger)i]; }
- (void)removeFromParentViewController { NSUInteger i = _parent ? [_parent->_children indexOfObjectIdenticalTo:self] : NSNotFound; if (i != NSNotFound) [_parent removeChildViewControllerAtIndex:(NSInteger)i]; }
- (void)transitionFromViewController:(NSViewController *)a toViewController:(NSViewController *)b options:(NSUInteger)o completionHandler:(void (^)(void))done {
  NSView *old = [a view], *into = [old superview]; [[b view] setFrame:[old frame]];
  if (into) { [into addSubview:[b view]]; [old removeFromSuperview]; }
  if (done) done();
}

// ---- Controllers shown by others: in a sheet, a window or a popover

- (NSViewController *)presentingViewController { return _presenting; }
- (NSArray *)presentedViewControllers { return _shown ? [NSArray arrayWithArray:_shown] : [NSArray array]; }
- (void)_present:(NSViewController *)c in:(id)frame { if (!_shown) _shown = [[NSMutableArray alloc] init]; [_shown addObject:c]; c->_presenting = self; [c->_frame release]; c->_frame = [frame retain]; }
- (NSWindow *)_windowFor:(NSViewController *)c {
  NSView *v = [c view]; NSSize s = c->_size.width > 0 && c->_size.height > 0 ? c->_size : [v frame].size;
  if (s.width <= 0 || s.height <= 0) s = [v fittingSize];
  NSWindow *w = [[[NSPanel alloc] initWithContentRect:NSMakeRect(0, 0, s.width, s.height) styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable backing:NSBackingStoreBuffered defer:YES] autorelease];
  [w setReleasedWhenClosed:NO]; [w setContentViewController:c]; [w setContentSize:s]; [w setTitle:[c title] ? [c title] : @""]; return w;
}
- (void)presentViewControllerAsSheet:(NSViewController *)c {
  if (c->_presenting) return;
  NSWindow *w = [self _windowFor:c], *over = [_view window]; [self _present:c in:w];
  if (over) [over beginSheet:w completionHandler:nil]; else [w makeKeyAndOrderFront:nil];
}
- (void)presentViewControllerAsModalWindow:(NSViewController *)c { if (c->_presenting) return; NSWindow *w = [self _windowFor:c]; [self _present:c in:w]; [w center]; [w makeKeyAndOrderFront:nil]; }
- (void)presentViewController:(NSViewController *)c asPopoverRelativeToRect:(NSRect)r ofView:(NSView *)v preferredEdge:(NSRectEdge)e behavior:(NSInteger)b {
  if (c->_presenting) return;
  NSPopover *p = [[[NSPopover alloc] init] autorelease]; [p setBehavior:(NSPopoverBehavior)b]; [p setContentViewController:c];
  NSSize s = c->_size.width > 0 && c->_size.height > 0 ? c->_size : [[c view] frame].size; if (s.width > 0 && s.height > 0) [p setContentSize:s];
  [self _present:c in:p]; [p showRelativeToRect:r ofView:v preferredEdge:e];
}
- (void)dismissViewController:(NSViewController *)c {
  if (c->_presenting != self) return;
  [[c retain] autorelease]; id frame = [c->_frame autorelease]; c->_frame = nil; c->_presenting = nil; [_shown removeObjectIdenticalTo:c];
  NSWindow *over = [frame isKindOfClass:[NSWindow class]] ? [(NSWindow *)frame sheetParent] : nil;
  if (over) [over endSheet:frame]; else [frame close];
}
- (void)dismissController:(id)s { if (_presenting) [_presenting dismissViewController:self]; else [[_view window] close]; }
@end
