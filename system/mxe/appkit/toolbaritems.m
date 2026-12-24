// Items of a toolbar that open a menu or search.
#import "view.h"
@interface NSToolbarItem (Pressed)
- (void)_pressed:(id)s;
- (NSView *)_control;
@end

@implementation NSMenuToolbarItem { NSMenu *_list; BOOL _plain; }
- (void)dealloc { [_list release]; [super dealloc]; }
- (NSMenu *)menu { return _list; }
- (void)setMenu:(NSMenu *)m { [m retain]; [_list release]; _list = m; }
- (BOOL)showsIndicator { return !_plain; }
- (void)setShowsIndicator:(BOOL)y { _plain = !y; }
- (void)validate { if ([self action]) [super validate]; else [self setEnabled:[_list numberOfItems] != 0]; }
- (void)_pressed:(id)s {
    if ([self action]) { [super _pressed:s]; return; }
    NSView *v = [self _control];
    if ([v window]) popup_below(_list, 0, [v window], [v convertRect:[v bounds] toView:nil].origin);
}
@end

@implementation NSSearchToolbarItem { NSSearchField *_field; BOOL _keeps; CGFloat _wide; }
- (id)initWithItemIdentifier:(NSString *)i {
    if ((self = [super initWithItemIdentifier:i])) {
        _wide = 200;
        [self setSearchField:[[[NSSearchField alloc] initWithFrame:NSMakeRect(0, 0, _wide, 28)] autorelease]];
    }
    return self;
}
- (void)dealloc { [_field release]; [super dealloc]; }
- (NSSearchField *)searchField { return _field; }
- (void)setSearchField:(NSSearchField *)f { [f retain]; [_field release]; _field = f; [self setView:f]; [self setPreferredWidthForSearchField:_wide]; }
- (BOOL)resignsFirstResponderWithCancel { return !_keeps; }
- (void)setResignsFirstResponderWithCancel:(BOOL)y { _keeps = !y; }
- (CGFloat)preferredWidthForSearchField { return _wide; }
- (void)setPreferredWidthForSearchField:(CGFloat)w { _wide = w; [self setMinSize:NSMakeSize(w, 28)]; [self setMaxSize:NSMakeSize(w, 28)]; }
- (void)beginSearchInteraction { [[_field window] makeFirstResponder:_field]; }
- (void)endSearchInteraction { if ([[_field window] firstResponder] == _field) [[_field window] makeFirstResponder:nil]; }
@end
