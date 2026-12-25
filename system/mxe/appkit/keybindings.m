// The commands that keys give to a view with text, after the keyboard shortcuts
// that Apple documents for macOS and the names of NSStandardKeyBindingResponding.
#import "keybindings.h"

enum { SHIFT = NSEventModifierFlagShift, CONTROL = NSEventModifierFlagControl, OPTION = NSEventModifierFlagOption, COMMAND = NSEventModifierFlagCommand };
typedef struct { unichar key; NSUInteger with; const char *commands; } Binding;

// Movements also exist with the shift key, then they change the selection.
static const Binding movements[] = {
    {NSUpArrowFunctionKey, 0, "moveUp"}, {NSUpArrowFunctionKey, OPTION, "moveBackward moveToBeginningOfParagraph"}, {NSUpArrowFunctionKey, COMMAND, "moveToBeginningOfDocument"},
    {NSDownArrowFunctionKey, 0, "moveDown"}, {NSDownArrowFunctionKey, OPTION, "moveForward moveToEndOfParagraph"}, {NSDownArrowFunctionKey, COMMAND, "moveToEndOfDocument"},
    {NSLeftArrowFunctionKey, 0, "moveLeft"}, {NSLeftArrowFunctionKey, OPTION, "moveWordLeft"}, {NSLeftArrowFunctionKey, COMMAND, "moveToLeftEndOfLine"}, {NSLeftArrowFunctionKey, CONTROL, "moveToLeftEndOfLine"},
    {NSRightArrowFunctionKey, 0, "moveRight"}, {NSRightArrowFunctionKey, OPTION, "moveWordRight"}, {NSRightArrowFunctionKey, COMMAND, "moveToRightEndOfLine"}, {NSRightArrowFunctionKey, CONTROL, "moveToRightEndOfLine"},
    {'a', CONTROL, "moveToBeginningOfParagraph"}, {'e', CONTROL, "moveToEndOfParagraph"}, {'b', CONTROL, "moveBackward"}, {'f', CONTROL, "moveForward"}, {'p', CONTROL, "moveUp"}, {'n', CONTROL, "moveDown"},
    {NSPageUpFunctionKey, OPTION, "pageUp"}, {NSPageDownFunctionKey, OPTION, "pageDown"}, {'v', CONTROL, "pageDown"},
};
static const Binding others[] = {
    {'\r', 0, "insertNewline:"}, {'\r', OPTION, "insertNewlineIgnoringFieldEditor:"}, {'\r', CONTROL, "insertLineBreak:"}, {'\t', 0, "insertTab:"}, {'\t', SHIFT, "insertBacktab:"}, {'\t', OPTION, "insertTabIgnoringFieldEditor:"}, {25, 0, "insertBacktab:"}, {27, 0, "cancelOperation:"},
    {0x7f, 0, "deleteBackward:"}, {0x7f, OPTION, "deleteWordBackward:"}, {0x7f, COMMAND, "deleteToBeginningOfLine:"}, {0x7f, CONTROL, "deleteBackwardByDecomposingPreviousCharacter:"},
    {NSDeleteFunctionKey, 0, "deleteForward:"}, {NSDeleteFunctionKey, OPTION, "deleteWordForward:"},
    {NSHomeFunctionKey, 0, "scrollToBeginningOfDocument:"}, {NSHomeFunctionKey, SHIFT, "moveToBeginningOfDocumentAndModifySelection:"}, {NSEndFunctionKey, 0, "scrollToEndOfDocument:"}, {NSEndFunctionKey, SHIFT, "moveToEndOfDocumentAndModifySelection:"},
    {NSPageUpFunctionKey, 0, "scrollPageUp:"}, {NSPageUpFunctionKey, SHIFT, "pageUpAndModifySelection:"}, {NSPageDownFunctionKey, 0, "scrollPageDown:"}, {NSPageDownFunctionKey, SHIFT, "pageDownAndModifySelection:"},
    {'d', CONTROL, "deleteForward:"}, {'h', CONTROL, "deleteBackward:"}, {'k', CONTROL, "deleteToEndOfParagraph:"}, {'l', CONTROL, "centerSelectionInVisibleArea:"}, {'o', CONTROL, "insertNewlineIgnoringFieldEditor: moveBackward:"}, {'t', CONTROL, "transpose:"}, {'y', CONTROL, "yank:"},
};

static const char *find(const Binding *b, size_t n, unichar key, NSUInteger with) { for (; n; b++, n--) if (b->key == key && b->with == with) return b->commands; return NULL; }
#define FIND(list, key, with) find(list, sizeof list / sizeof *list, key, with)

const char *key_commands(NSEvent *e) {
    static char text[160];
    NSUInteger all = [e modifierFlags] & (SHIFT | CONTROL | OPTION | COMMAND), with = all & ~(NSUInteger)SHIFT;
    NSString *t = with & CONTROL ? [e charactersIgnoringModifiers] : [e characters];
    if (![t length]) return NULL;
    unichar key = [[t lowercaseString] characterAtIndex:0];
    const char *found = FIND(movements, key, with), *p;
    if (!found) { found = FIND(others, key, all); return found ? found : FIND(others, key, with); }
    for (text[0] = 0; *found; found = *p ? p + 1 : p) {
        p = found + strcspn(found, " ");
        snprintf(text + strlen(text), sizeof text - strlen(text), "%.*s%s:%s", (int)(p - found), found, all & SHIFT ? "AndModifySelection" : "", *p ? " " : "");
    }
    return text;
}
