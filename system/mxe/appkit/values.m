// Controls that show a value in their own way: an amount, a path, several words.
#import "view.h"
#define SHOWN(type, get, set, field) - (type)get { return field; } - (void)set:(type)v { field = v; [self _show]; }
#define KEPT(type, get, set, field) - (type)get { return field; } - (void)set:(type)v { [field autorelease]; field = [v copy]; }

// The desktop has one control for amounts, the bar of a progress.
@implementation NSLevelIndicator {
    NSLevelIndicatorStyle _style;
    double _least, _most, _warn, _bad;
    NSInteger _ticks, _bigTicks;
    NSUInteger _position;
    BOOL _edits;
    NSColor *_fill, *_warnFill, *_badFill;
}
+ (Class)cellClass { return [NSLevelIndicatorCell class]; }
- (id)initWithFrame:(NSRect)r { if ((self = [super initWithFrame:r])) _most = 5; return self; }
- (void)dealloc { [_fill release]; [_warnFill release]; [_badFill release]; [super dealloc]; }
- (void)_adopt:(NSCell *)c {
    [super _adopt:c];
    if (![c isKindOfClass:[NSLevelIndicatorCell class]]) return;
    NSLevelIndicatorCell *l = (NSLevelIndicatorCell *)c;
    _style = [l levelIndicatorStyle]; _least = [l minValue]; _most = [l maxValue]; _warn = [l warningValue]; _bad = [l criticalValue];
}
SHOWN(double, minValue, setMinValue, _least)
SHOWN(double, maxValue, setMaxValue, _most)
SHOWN(double, warningValue, setWarningValue, _warn)
SHOWN(double, criticalValue, setCriticalValue, _bad)
SHOWN(NSLevelIndicatorStyle, levelIndicatorStyle, setLevelIndicatorStyle, _style)
SHOWN(NSInteger, numberOfTickMarks, setNumberOfTickMarks, _ticks)
SHOWN(NSInteger, numberOfMajorTickMarks, setNumberOfMajorTickMarks, _bigTicks)
SHOWN(NSUInteger, tickMarkPosition, setTickMarkPosition, _position)
SHOWN(BOOL, isEditable, setEditable, _edits)
KEPT(NSColor *, fillColor, setFillColor, _fill)
KEPT(NSColor *, warningFillColor, setWarningFillColor, _warnFill)
KEPT(NSColor *, criticalFillColor, setCriticalFillColor, _badFill)
- (int)_part { return KIND_PROGRESS; }
- (void)_show {
    const double part = _most > _least ? ([self doubleValue] - _least) / (_most - _least) : 0;
    control_set(self, SET_STATE, lround(fmax(0, fmin(1, part)) * 100));
}
- (NSSize)intrinsicContentSize { return NSMakeSize(NSViewNoIntrinsicMetric, 18); }
@end

@implementation NSPathControl { NSURL *_url; NSPathStyle _style; BOOL _edits; NSArray *_types; NSString *_hint; NSColor *_back; __weak id _delegate; SEL _double; }
- (void)dealloc { [_url release]; [_types release]; [_hint release]; [_back release]; [super dealloc]; }
- (NSURL *)URL { return _url; }
- (void)setURL:(NSURL *)u { [_url autorelease]; _url = [u copy]; [self _show]; [self invalidateIntrinsicContentSize]; }
- (id)objectValue { return _url; }
- (void)setObjectValue:(id)v { [self setURL:[v isKindOfClass:[NSString class]] ? [NSURL fileURLWithPath:v] : v]; }
KEPT(NSArray *, allowedTypes, setAllowedTypes, _types)
KEPT(NSString *, placeholderString, setPlaceholderString, _hint)
KEPT(NSColor *, backgroundColor, setBackgroundColor, _back)
SHOWN(NSPathStyle, pathStyle, setPathStyle, _style)
SHOWN(BOOL, isEditable, setEditable, _edits)
SHOWN(id, delegate, setDelegate, _delegate)
SHOWN(SEL, doubleAction, setDoubleAction, _double)
- (int)_part { return KIND_LABEL; }
- (NSString *)_startText {
    if (!_url) return _hint ? _hint : @"";
    if (_style == NSPathStylePopUp) return [_url lastPathComponent];
    NSMutableArray *a = [NSMutableArray array];
    for (NSString *s in [[_url path] pathComponents]) if (![s isEqual:@"/"]) [a addObject:s];
    return [a count] ? [a componentsJoinedByString:@" \u203a "] : @"/";
}
- (void)_show { control_text(self, TEXT_TEXT, [self _startText]); }
- (NSSize)intrinsicContentSize {
    NSDictionary *look = [NSDictionary dictionaryWithObject:[self font] forKey:NSFontAttributeName];
    return NSMakeSize(ceil([[self _startText] sizeWithAttributes:look].width) + 4, 20);
}
@end

// The desktop shows the words as one text with commas.
@implementation NSTokenField { NSCharacterSet *_ends; NSUInteger _look; NSTimeInterval _delay; }
+ (NSCharacterSet *)defaultTokenizingCharacterSet { return [NSCharacterSet characterSetWithCharactersInString:@","]; }
+ (NSTimeInterval)defaultCompletionDelay { return 0; }
- (void)dealloc { [_ends release]; [super dealloc]; }
- (NSCharacterSet *)tokenizingCharacterSet { return _ends ? _ends : [NSTokenField defaultTokenizingCharacterSet]; }
- (void)setTokenizingCharacterSet:(NSCharacterSet *)s { [_ends autorelease]; _ends = [s copy]; }
SHOWN(NSUInteger, tokenStyle, setTokenStyle, _look)
SHOWN(NSTimeInterval, completionDelay, setCompletionDelay, _delay)
- (NSArray *)_words:(NSString *)s {
    NSMutableArray *a = [NSMutableArray array];
    for (NSString *w in [s componentsSeparatedByCharactersInSet:[self tokenizingCharacterSet]]) {
        w = [w stringByTrimmingCharactersInSet:[NSCharacterSet whitespaceAndNewlineCharacterSet]];
        if (![w length]) continue;
        id o = nil;
        if ([[self delegate] respondsToSelector:@selector(tokenField:representedObjectForEditingString:)])
            o = [[self delegate] performSelector:@selector(tokenField:representedObjectForEditingString:) withObject:self withObject:w];
        [a addObject:o ? o : w];
    }
    return a;
}
- (NSString *)_word:(id)o {
    NSString *s = nil;
    if ([[self delegate] respondsToSelector:@selector(tokenField:displayStringForRepresentedObject:)])
        s = [[self delegate] performSelector:@selector(tokenField:displayStringForRepresentedObject:) withObject:self withObject:o];
    return s ? s : [o description];
}
- (id)objectValue { return [self _words:[self stringValue]]; }
- (void)setObjectValue:(id)v {
    if ([v isKindOfClass:[NSArray class]]) {
        NSMutableArray *a = [NSMutableArray array];
        for (id o in v) [a addObject:[self _word:o]];
        v = [a componentsJoinedByString:@", "];
    }
    [super setObjectValue:v];
}
@end
