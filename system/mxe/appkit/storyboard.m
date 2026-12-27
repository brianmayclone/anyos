// Storyboards: a folder with an interface file for each scene and one for each
// view of a controller, and a list that leads from identifiers to files.
#import <objc/runtime.h>
#import "nib.h"
#import "storyboard.h"

static NSString *const SELF = @"NSStoryboardPlaceholder";

// The owner of the file of a scene, which receives its controller.
@interface MXEScene : NSObject
@property (retain) id sceneController;
@end
@implementation MXEScene
@synthesize sceneController = _controller;
- (void)dealloc { [_controller release]; [super dealloc]; }
- (void)setValue:(id)v forUndefinedKey:(NSString *)k { }
@end

static NSStoryboard *main_storyboard;

@implementation NSStoryboard { NSString *_folder; NSBundle *_bundle; NSDictionary *_info; }
+ (NSStoryboard *)mainStoryboard {
  if (!main_storyboard) {
    NSString *n = [[[NSBundle mainBundle] infoDictionary] objectForKey:@"NSMainStoryboardFile"];
    if ([n length]) main_storyboard = [[self alloc] _initWithName:n bundle:nil];
  }
  return main_storyboard;
}
- (id)_initWithName:(NSString *)n bundle:(NSBundle *)b {
  if (!(self = [super init])) return nil;
  _bundle = [b ? b : [NSBundle mainBundle] retain];
  if ([[n pathExtension] isEqual:@"storyboard"]) n = [n stringByDeletingPathExtension];
  _folder = [[_bundle pathForResource:n ofType:@"storyboardc"] copy];
  _info = [[NSDictionary alloc] initWithContentsOfFile:[_folder stringByAppendingPathComponent:@"Info.plist"]];
  if (!_info) { [self release]; return nil; }
  return self;
}
+ (id)storyboardWithName:(NSString *)n bundle:(NSBundle *)b {
  NSStoryboard *s = [[[self alloc] _initWithName:n bundle:b] autorelease];
  if (!s) [NSException raise:NSInvalidArgumentException format:@"Could not find a storyboard named '%@' in bundle %@", n, b ? b : [NSBundle mainBundle]];
  return s;
}
- (void)dealloc { [_folder release]; [_bundle release]; [_info release]; [super dealloc]; }

- (NSString *)_folder { return _folder; }
- (NSBundle *)_bundle { return _bundle; }
- (NSNib *)_nib:(NSString *)n {
  return n ? [[[NSNib alloc] initWithNibNamed:[_folder stringByAppendingPathComponent:n] bundle:_bundle] autorelease] : nil;
}
- (id)_scene:(NSString *)identifier {
  NSNib *nib = [self _nib:[[_info objectForKey:@"NSViewControllerIdentifiersToNibNames"] objectForKey:identifier]];
  MXEScene *scene = [[[MXEScene alloc] init] autorelease];
  NSArray *top = nil;
  if (!nib || ![nib _instantiateWithOwner:scene objects:&top outside:[NSDictionary dictionaryWithObject:self forKey:SELF]]) return nil;
  id c = [[[scene sceneController] retain] autorelease];
  if ([c isKindOfClass:[NSWindowController class]]) [c _settle];
  // Further objects of the scene live as long as its controller.
  NSMutableArray *others = [NSMutableArray arrayWithArray:top];
  [others removeObjectIdenticalTo:c];
  if (c && [others count]) objc_setAssociatedObject(c, @selector(sceneController), others, OBJC_ASSOCIATION_RETAIN);
  return c;
}
- (id)instantiateInitialController {
  NSString *n = [_info objectForKey:@"NSStoryboardDesignatedEntryPointIdentifier"];
  return n ? [self _scene:n] : nil;
}
- (id)instantiateControllerWithIdentifier:(NSString *)n {
  id c = [self _scene:n];
  if (!c) [NSException raise:NSInvalidArgumentException format:@"Storyboard (%@) doesn't contain a controller with identifier '%@'", self, n];
  return c;
}
// The controllers come from the file. A function that makes them is not asked.
- (id)instantiateInitialControllerWithCreator:(NSStoryboardControllerCreator)f { return [self instantiateInitialController]; }
- (id)instantiateControllerWithIdentifier:(NSString *)n creator:(NSStoryboardControllerCreator)f { return [self instantiateControllerWithIdentifier:n]; }

- (void)_loadMenu {
  [[self _nib:[_info objectForKey:@"NSStoryboardMainMenu"]] _instantiateWithOwner:NSApp objects:NULL outside:[NSDictionary dictionaryWithObject:self forKey:SELF]];
}
@end

// ---- Going from one scene to another

@implementation NSStoryboardSegue { NSString *_identifier; id _source, _destination; void (^_handler)(void); }
- (id)initWithIdentifier:(NSString *)n source:(id)a destination:(id)b {
  if ((self = [super init])) { _identifier = [n copy]; _source = [a retain]; _destination = [b retain]; }
  return self;
}
+ (id)segueWithIdentifier:(NSString *)n source:(id)a destination:(id)b performHandler:(void (^)(void))f {
  NSStoryboardSegue *s = [[[self alloc] initWithIdentifier:n source:a destination:b] autorelease];
  s->_handler = [f copy];
  return s;
}
- (void)dealloc { [_identifier release]; [_source release]; [_destination release]; [_handler release]; [super dealloc]; }
- (NSString *)identifier { return _identifier; }
- (id)sourceController { return _source; }
- (id)destinationController { return _destination; }
- (void)perform { if (_handler) _handler(); }
@end

#define SEGUES \
  - (void)prepareForSegue:(NSStoryboardSegue *)s sender:(id)x { } \
  - (BOOL)shouldPerformSegueWithIdentifier:(NSString *)n sender:(id)x { return YES; } \
  - (void)performSegueWithIdentifier:(NSString *)n sender:(id)x { NSLog(@"MXE cannot go from one scene to another yet (%@).", n); }
#define STORYBOARD(more) \
  - (NSStoryboard *)storyboard { return objc_getAssociatedObject(self, @selector(storyboard)); } \
  - (void)setStoryboard:(NSStoryboard *)s { objc_setAssociatedObject(self, @selector(storyboard), s, OBJC_ASSOCIATION_RETAIN); more }

@implementation NSViewController (NSStoryboard)
SEGUES STORYBOARD([self _from:s];)
@end
@implementation NSWindowController (NSStoryboard)
SEGUES STORYBOARD(;)
- (NSViewController *)contentViewController { return [[self window] contentViewController]; }
- (void)setContentViewController:(NSViewController *)c { [[self window] setContentViewController:c]; }
@end

BOOL storyboard_start(void) {
  NSStoryboard *s = [NSStoryboard mainStoryboard];
  if (!s) return NO;
  [s _loadMenu];
  id c = [s instantiateInitialController];
  if ([c isKindOfClass:[NSViewController class]]) {
    NSWindow *w = [[[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 480, 270) styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable | NSWindowStyleMaskMiniaturizable | NSWindowStyleMaskResizable backing:NSBackingStoreBuffered defer:YES] autorelease];
    [w setContentViewController:c];
    [w center];
    c = [[[NSWindowController alloc] initWithWindow:w] autorelease];
  }
  // It stays for as long as the program runs, or until the program replaces it.
  [[c retain] showWindow:nil];
  return YES;
}
