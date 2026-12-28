#import <AppKit/AppKit.h>
#include <stdio.h>
#include <string.h>

@interface AmountTarget : NSObject
@property NSInteger calls;
@property (strong) NSMutableArray *changes;
@property (strong) NSNumber *amount;
@property (weak) NSTextField *field;
@end
@implementation AmountTarget
- (void)controlTextDidChange:(NSNotification *)note {
    [self.changes addObject:self.field.stringValue];
}
- (void)controlTextDidEndEditing:(NSNotification *)note {
    if ([self.field.objectValue isEqual:@12] && self.field.undoManager == self.field.window.undoManager) {
        puts("amount cancelled");
        fflush(stdout);
    }
}
// Model-level undo covers committed values, not the field editor's partial input.
- (void)applyAmount:(NSNumber *)next {
    NSNumber *before = self.amount;
    [self.field.undoManager registerUndoWithTarget:self handler:^(AmountTarget *target) {
        [target applyAmount:before];
    }];
    self.amount = next;
    self.field.objectValue = next;
}
- (void)accept:(NSTextField *)sender {
    self.calls++;
    [self applyAmount:sender.objectValue];
}
@end

// Locally feed the same change and submission events as the desktop.
typedef struct { int32_t kind; uint32_t window; int32_t v[6]; } FieldEvent;
@interface NSTextField (TestDesktop)
- (void)_used:(const FieldEvent *)event text:(NSString *)text;
@end

static void submit(NSTextField *field, NSString *value) {
    FieldEvent event = {11, 0, {2}};
    [field _used:&event text:value];
    event.v[0] = 3;
    [field _used:&event text:value];
}

static BOOL awaitAmount(AmountTarget *target, NSInteger value, const char *marker) {
    puts(marker);
    fflush(stdout);
    NSDate *end = [NSDate dateWithTimeIntervalSinceNow:15];
    while (![target.amount isEqual:@(value)] && end.timeIntervalSinceNow > 0) {
        NSEvent *event = [NSApp nextEventMatchingMask:NSEventMaskAny
            untilDate:[NSDate dateWithTimeIntervalSinceNow:.1] inMode:NSDefaultRunLoopMode dequeue:YES];
        if (event) [NSApp sendEvent:event];
    }
    return [target.amount isEqual:@(value)];
}

static int amount(BOOL interactive) {
    char *end = NULL;
    if (strtod_l("1.5x", &end, NULL) != 1.5 || !end || *end != 'x' ||
        strtof_l("2.25", NULL, NULL) != 2.25f || strtold_l("-3.5", NULL, NULL) != -3.5L) return 189;
    NSWindow *window = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 320, 100)
        styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO];
    window.releasedWhenClosed = NO;
    NSTextField *field = [[NSTextField alloc] initWithFrame:NSMakeRect(20, 32, 280, 36)];
    NSNumberFormatter *formatter = [NSNumberFormatter new];
    formatter.locale = [[NSLocale alloc] initWithLocaleIdentifier:@"en_US"];
    formatter.numberStyle = NSNumberFormatterDecimalStyle;
    formatter.minimumFractionDigits = formatter.maximumFractionDigits = 2;
    field.formatter = formatter;
    AmountTarget *target = [AmountTarget new];
    field.target = target;
    field.action = @selector(accept:);
    target.field = field;
    target.changes = [NSMutableArray array];
    field.delegate = target;
    target.amount = @12;
    field.objectValue = target.amount;
    if (![field.stringValue isEqual:@"12.00"]) return 190;
    NSMenu *bar = [[NSMenu alloc] initWithTitle:@""];
    NSMenu *edit = [[NSMenu alloc] initWithTitle:@"Edit"];
    [bar addItemWithTitle:@"Edit" action:NULL keyEquivalent:@""].submenu = edit;
    [edit addItemWithTitle:@"Undo" action:@selector(undo:) keyEquivalent:@"z"];
    [edit addItemWithTitle:@"Redo" action:@selector(redo:) keyEquivalent:@"Z"];
    NSApp.mainMenu = bar;
    [window.contentView addSubview:field];
    window.initialFirstResponder = field;
    NSRect screen = NSScreen.mainScreen.frame;
    [window setFrameTopLeftPoint:NSMakePoint(NSMidX(screen) - 160, NSMidY(screen) + 78)];
    [window makeKeyAndOrderFront:nil];
    [window display];
    if (interactive) {
        if (!awaitAmount(target, 42, "amount ready")) return 191;
        NSUInteger n = target.changes.count;
        if (n < 4 || ![[target.changes subarrayWithRange:NSMakeRange(n - 4, 4)]
                isEqual:@[@"423", @"42", @"4", @"42"]]) return 197;
    } else {
        submit(field, @"bad");
        if (target.calls) return 191;
        if (field.undoManager == window.undoManager || !field.undoManager.canUndo) return 198;
        [field.undoManager undo];
        if (![field.objectValue isEqual:@12]) return 199;
        [field.undoManager redo];
        if (![field.objectValue isEqual:@"bad"]) return 200;
        submit(field, @"42");
    }
    if (target.calls != 1 || ![field.objectValue isEqual:@42] || ![field.stringValue isEqual:@"42.00"]) return 192;
    if (interactive) {
        if (!awaitAmount(target, 12, "amount undo")) return 193;
    } else [window.undoManager undo];
    if (![field.stringValue isEqual:@"12.00"] || !window.undoManager.canRedo) return 194;
    if (interactive) {
        if (!awaitAmount(target, 42, "amount redo")) return 195;
    } else [window.undoManager redo];
    if (![field.stringValue isEqual:@"42.00"] || target.calls != 1) return 196;
    [window.undoManager removeAllActionsWithTarget:target];
    [window close];
    return 0;
}

static void typeValue(NSTextField *field, NSString *value) {
    FieldEvent change = {11, 0, {2}};
    [field _used:&change text:value];
}

static int fieldLifetime(void) {
    // Deliberately keep managers alive after their non-retained targets go away.
    NSUndoManager *first, *second, *closing, *detached;
    __weak NSTextField *released = nil;
    @autoreleasepool {
        NSWindow *window = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 320, 120)
            styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO];
        window.releasedWhenClosed = NO;
        NSTextField *a = [[NSTextField alloc] initWithFrame:NSMakeRect(10, 70, 300, 30)];
        NSTextField *b = [[NSTextField alloc] initWithFrame:NSMakeRect(10, 20, 300, 30)];
        [window.contentView addSubview:a];
        [window.contentView addSubview:b];
        a.formatter = [NSNumberFormatter new];
        a.objectValue = @12;
        b.stringValue = @"seed";
        [window makeKeyAndOrderFront:nil];
        [window makeFirstResponder:a];
        typeValue(a, @"x");
        first = a.undoManager;
        FieldEvent blur = {11, 0, {5}};
        [a _used:&blur text:@"x"]; // rejected, still editable
        [window makeFirstResponder:b];
        typeValue(b, @"seed1");
        second = b.undoManager;
        if (first == second || first == window.undoManager || second == window.undoManager) return 201;
        [second undo];
        if (![a.stringValue isEqual:@"x"] || ![b.stringValue isEqual:@"seed"] || !first.canUndo) return 202;
        [second redo];
        [b _used:&blur text:@"seed1"];
        if (second.canUndo || second.canRedo || b.undoManager != window.undoManager) return 203;
        [window makeFirstResponder:a];
        [a doCommandBySelector:@selector(cancelOperation:)];
        if (![a.objectValue isEqual:@12] || ![b.stringValue isEqual:@"seed1"] ||
            first.canUndo || first.canRedo || a.undoManager != window.undoManager) return 204;
        typeValue(a, @"123");
        closing = a.undoManager;
        [window close];
        if (closing.canUndo || closing.canRedo || a.undoManager != window.undoManager ||
            ![a.stringValue isEqual:@"123"]) return 205;
        [window makeKeyAndOrderFront:nil];
        [window makeFirstResponder:a];
        typeValue(a, @"124");
        if (a.undoManager == closing || !a.undoManager.canUndo || window.undoManager.canUndo) return 206;
        [window close];
        NSTextField *orphan = [[NSTextField alloc] initWithFrame:NSZeroRect];
        released = orphan;
        typeValue(orphan, @"temp");
        detached = orphan.undoManager;
        if (!detached.canUndo) return 207;
    }
    if (released || detached.canUndo || detached.canRedo) return 208;
    return 0;
}

static BOOL awaitField(const char *marker, BOOL (^ready)(void)) {
    puts(marker);
    fflush(stdout);
    NSDate *end = [NSDate dateWithTimeIntervalSinceNow:10];
    while (!ready() && end.timeIntervalSinceNow > 0) {
        NSEvent *event = [NSApp nextEventMatchingMask:NSEventMaskAny
            untilDate:[NSDate dateWithTimeIntervalSinceNow:.1] inMode:NSDefaultRunLoopMode dequeue:YES];
        if (event) [NSApp sendEvent:event];
    }
    return ready();
}

static int tabInput(void) {
    NSWindow *window = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 320, 120)
        styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO];
    window.releasedWhenClosed = NO;
    NSTextField *number = [[NSTextField alloc] initWithFrame:NSMakeRect(10, 70, 300, 30)];
    NSTextField *name = [[NSTextField alloc] initWithFrame:NSMakeRect(10, 20, 300, 30)];
    [window.contentView addSubview:number];
    [window.contentView addSubview:name];
    number.formatter = [NSNumberFormatter new];
    number.objectValue = @12;
    name.stringValue = @"seed";
    window.initialFirstResponder = number;
    [window makeKeyAndOrderFront:nil];
    [window display];
    if (!awaitField("tab ready", ^BOOL{ return window.firstResponder == name; }) ||
        ![number.objectValue isEqual:@42] || number.undoManager != window.undoManager) return 210;
    if (!awaitField("tab reverse", ^BOOL{ return window.firstResponder == number; }) ||
        ![name.stringValue isEqual:@"a"] || name.undoManager != window.undoManager) return 211;
    for (int pass = 0; pass < 2; pass++) {
        if (pass && !awaitField("tab again", ^BOOL{ return window.firstResponder == number; })) return 215;
        if (!awaitField("tab invalid", ^BOOL{ return [number.stringValue isEqual:@"x"]; })) return 212;
        NSUndoManager *editing = number.undoManager;
        // The next character proves that desktop focus agrees with AppKit.
        if (!awaitField("tab reject", ^BOOL{
            return [number.stringValue isEqual:@"7"] || [name.stringValue isEqual:@"7"];
        }) || window.firstResponder != number || ![name.stringValue isEqual:@"a"] ||
            number.undoManager != editing || !editing.canUndo) return 213;
        if (!awaitField("tab corrected", ^BOOL{ return window.firstResponder == name; }) ||
            ![number.objectValue isEqual:@7] || editing.canUndo) return 214;
    }
    [window close];
    return 0;
}

@interface FormTarget : NSObject
@property NSInteger saves, cancels, submissions;
@end
@implementation FormTarget
- (void)submit:(id)sender { self.submissions++; }
- (void)save:(id)sender { self.saves++; }
- (void)cancel:(id)sender { self.cancels++; }
@end

static int formInput(const char *mode) {
    NSWindow *window = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 360, 240)
        styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO];
    window.releasedWhenClosed = NO;
    NSTextField *number = [[NSTextField alloc] initWithFrame:NSMakeRect(20, 175, 320, 30)];
    NSTextField *name = [[NSTextField alloc] initWithFrame:NSMakeRect(20, 105, 320, 30)];
    number.formatter = [NSNumberFormatter new];
    number.objectValue = @12;
    name.stringValue = @"seed";
    NSTextField *disabled = [[NSTextField alloc] initWithFrame:NSMakeRect(20, 140, 150, 30)];
    NSTextField *hidden = [[NSTextField alloc] initWithFrame:NSMakeRect(190, 140, 150, 30)];
    disabled.enabled = NO;
    hidden.hidden = YES;
    FormTarget *target = [FormTarget new];
    NSButton *save = [NSButton buttonWithTitle:@"Save" target:target action:@selector(save:)];
    NSButton *cancel = [NSButton buttonWithTitle:@"Cancel" target:target action:@selector(cancel:)];
    save.frame = NSMakeRect(120, 35, 120, 30);
    cancel.frame = NSMakeRect(245, 35, 100, 30);
    BOOL local = !strcmp(mode, "form-local");
    BOOL cell = local || !strcmp(mode, "form-cell");
    BOOL nested = !strcmp(mode, "form-nested");
    if (!cell) save.keyEquivalent = @"\r";
    cancel.keyEquivalent = @"\033";
    if (nested) {
        NSView *upper = [[NSView alloc] initWithFrame:NSMakeRect(0, 100, 360, 140)];
        NSView *lower = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, 360, 100)];
        NSView *buttons = [[NSView alloc] initWithFrame:lower.bounds];
        [window.contentView addSubview:upper];
        [window.contentView addSubview:lower];
        [lower addSubview:buttons];
        for (NSView *v in @[number, name, disabled, hidden]) {
            v.frame = NSOffsetRect(v.frame, 0, -100);
            [upper addSubview:v];
        }
        [buttons addSubview:cancel];
        [buttons addSubview:save];
    } else {
        for (NSView *v in @[number, disabled, hidden, name, save, cancel]) [window.contentView addSubview:v];
    }
    if (cell) window.defaultButtonCell = (NSButtonCell *)save.cell;
    if (nested || !strcmp(mode, "form-order")) {
        number.nextKeyView = disabled;
        disabled.nextKeyView = hidden;
        hidden.nextKeyView = save;
        save.nextKeyView = name;
        name.nextKeyView = cancel;
        cancel.nextKeyView = number;
    }
    window.initialFirstResponder = number;
    NSRect screen = NSScreen.mainScreen.frame;
    [window setFrameTopLeftPoint:NSMakePoint(NSMidX(screen) - 180, NSMidY(screen) + 148)];
    [window makeKeyAndOrderFront:nil];
    [window display];
    if (!strcmp(mode, "form-mouse")) {
        if (!awaitField("form mouse", ^BOOL{ return [number.stringValue isEqual:@"x"]; })) return 220;
        if (!awaitField("form reject", ^BOOL{ return [number.stringValue isEqual:@"8"] ||
            [name.stringValue isEqual:@"8"]; }) || window.firstResponder != number ||
            ![name.stringValue isEqual:@"seed"]) return 221;
        if (!awaitField("form change", ^BOOL{ return [name.stringValue isEqual:@"n"]; }) ||
            window.firstResponder != name || ![number.objectValue isEqual:@8]) return 222;
        if (!awaitField("form previous", ^BOOL{ return [number.stringValue isEqual:@"x"]; })) return 223;
        if (!awaitField("form block", ^BOOL{ return target.saves || [number.stringValue isEqual:@"7"]; }) ||
            window.firstResponder != number || target.saves) return 224;
        if (!awaitField("form click", ^BOOL{ return target.saves == 1; }) ||
            window.firstResponder != save || ![number.objectValue isEqual:@7]) return 225;
    } else if (nested || !strcmp(mode, "form-order")) {
        if (!awaitField("form order", ^BOOL{ return window.firstResponder == save; })) return 226;
        if (!awaitField("form space", ^BOOL{ return target.saves == 1; })) return 227;
        if (!awaitField("form next", ^BOOL{ return window.firstResponder == name; })) return 228;
        if (!awaitField("form back", ^BOOL{ return window.firstResponder == save; })) return 229;
        if (!awaitField("form skip", ^BOOL{ return window.firstResponder == number; })) return 230;
        if (nested) {
            if (!awaitField("form last", ^BOOL{ return window.firstResponder == cancel; })) return 241;
            if (!awaitField("form wrap", ^BOOL{ return window.firstResponder == number; })) return 242;
        }
    } else if (cell) {
        if (window.defaultButtonCell != save.cell || ![save.keyEquivalent isEqual:@"\r"]) return 233;
        number.target = target;
        number.action = @selector(submit:);
        if (local) submit(number, @"42");
        else if (!awaitField("form own", ^BOOL{ return target.submissions == 1; })) return 234;
        if (target.saves || target.submissions != 1 || ![number.objectValue isEqual:@42]) return 235;
        number.action = NULL;
        if (local) submit(number, @"7");
        else if (!awaitField("form cell", ^BOOL{ return target.saves == 1; })) return 236;
        if (target.saves != 1 || target.submissions != 1 || ![number.objectValue isEqual:@7]) return 237;
        window.defaultButtonCell = (NSButtonCell *)cancel.cell;
        if (save.keyEquivalent.length || ![cancel.keyEquivalent isEqual:@"\r"]) return 238;
        if (local) submit(number, @"8");
        else if (!awaitField("form swap", ^BOOL{ return target.cancels == 1; })) return 239;
        window.defaultButtonCell = nil;
        if (local) submit(number, @"8");
        if (cancel.keyEquivalent.length || target.cancels != 1 || target.saves != 1 ||
            target.submissions != 1 || ![number.objectValue isEqual:@8]) return 240;
    } else {
        if (!awaitField("form default", ^BOOL{ return target.saves == 1; }) ||
            ![number.objectValue isEqual:@42]) return 231;
        if (!awaitField("form cancel", ^BOOL{ return target.cancels == 1; }) ||
            target.saves != 1) return 232;
    }
    [window close];
    return 0;
}

static int zoom(void) {
    NSScrollView *scroll = [[NSScrollView alloc] initWithFrame:NSMakeRect(0, 0, 240, 120)];
    NSView *page = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, 600, 400)];
    scroll.documentView = page;
    if (![scroll respondsToSelector:@selector(setMagnification:centeredAtPoint:)]) return 193;
    scroll.allowsMagnification = YES;
    scroll.minMagnification = .5;
    scroll.maxMagnification = 3;
    [scroll setMagnification:2 centeredAtPoint:NSMakePoint(200, 150)];
    if (!NSEqualRects(scroll.documentVisibleRect, NSMakeRect(140, 120, 120, 60))) return 194;
    scroll.magnification = 10;
    if (scroll.magnification != 3 || NSWidth(scroll.documentVisibleRect) != 80) return 195;
    [scroll magnifyToFitRect:NSMakeRect(40, 50, 240, 120)];
    if (!NSEqualRects(scroll.documentVisibleRect, NSMakeRect(40, 50, 240, 120))) return 196;
    scroll.magnification = .1;
    if (scroll.magnification != .5 || NSWidth(scroll.documentVisibleRect) != 480) return 197;
    scroll.magnification = 1;
    if (!NSEqualRects(page.frame, NSMakeRect(0, 0, 600, 400))) return 198;
    return 0;
}

int main(int argc, char **argv) {
    @autoreleasepool {
        if (argc != 2) return 2;
        [NSApplication sharedApplication];
        int result = !strncmp(argv[1], "form-", 5) ? formInput(argv[1]) :
                     !strcmp(argv[1], "tab-input") ? tabInput() :
                     !strcmp(argv[1], "field-lifetime") ? fieldLifetime() :
                     !strcmp(argv[1], "scroll-zoom") ? zoom() : amount(!strcmp(argv[1], "amount-input"));
        if (!result) printf("PASS %s\n", argv[1]);
        return result;
    }
}
