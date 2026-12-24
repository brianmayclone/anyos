// Commands of AppleScript that programs define. Nothing sends them yet.
#import "../private.h"
#import <Foundation/NSScripts.h>

static __thread NSScriptCommand *running;

@implementation NSScriptCommand
@synthesize directParameter = _direct, arguments = _arguments, scriptErrorNumber = _error, scriptErrorString = _errorText;
+ (NSScriptCommand *)currentCommand { return running; }
- (NSDictionary *)evaluatedArguments { return _arguments; }
- (id)performDefaultImplementation { return nil; }
- (id)executeCommand {
    NSScriptCommand *before = running;
    running = self;
    @try { return [self performDefaultImplementation]; } @finally { running = before; }
}
- (void)dealloc { [_direct release]; [_arguments release]; [_errorText release]; [super dealloc]; }
@end
