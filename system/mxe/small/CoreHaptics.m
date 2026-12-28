// Vibration of controllers. There is no device for it, which each engine reports.
#import <Foundation/Foundation.h>
#define NAME(k) NSString *const k = @#k;
NAME(CHHapticDynamicParameterIDHapticIntensityControl) NAME(CHHapticEventParameterIDHapticIntensity) NAME(CHHapticEventTypeHapticContinuous)
@interface CHHapticEventParameter : NSObject @property (readonly, copy) NSString *parameterID; @property float value; @end
@implementation CHHapticEventParameter - (id)initWithParameterID:(NSString *)p value:(float)v { if ((self = [super init])) { _parameterID = [p copy]; _value = v; } return self; } - (void)dealloc { [_parameterID release]; [super dealloc]; } @end
@interface CHHapticDynamicParameter : NSObject @property (readonly, copy) NSString *parameterID; @property float value; @property double relativeTime; @end
@implementation CHHapticDynamicParameter - (id)initWithParameterID:(NSString *)p value:(float)v relativeTime:(double)t { if ((self = [super init])) { _parameterID = [p copy]; _value = v; _relativeTime = t; } return self; } - (void)dealloc { [_parameterID release]; [super dealloc]; } @end
@interface CHHapticEvent : NSObject @property (readonly, copy) NSString *type; @property (readonly, copy) NSArray *eventParameters; @property double relativeTime, duration; @end
@implementation CHHapticEvent
- (id)initWithEventType:(NSString *)k parameters:(NSArray *)p relativeTime:(double)t duration:(double)d { if ((self = [super init])) { _type = [k copy]; _eventParameters = [p copy]; _relativeTime = t; _duration = d; } return self; }
- (id)initWithEventType:(NSString *)k parameters:(NSArray *)p relativeTime:(double)t { return [self initWithEventType:k parameters:p relativeTime:t duration:0]; } - (void)dealloc { [_type release]; [_eventParameters release]; [super dealloc]; }
@end
static id none(NSError **e) { if (e) *e = [NSError errorWithDomain:@"com.apple.CoreHaptics" code:-4809 userInfo:nil]; return nil; }
@interface CHHapticPattern : NSObject @end
@implementation CHHapticPattern - (id)initWithEvents:(NSArray *)e parameters:(NSArray *)p error:(NSError **)out { return [super init]; } - (double)duration { return 0; } @end
@interface CHHapticEngine : NSObject @end
@implementation CHHapticEngine + (id)capabilitiesForHardware { return nil; } - (id)initAndReturnError:(NSError **)e { [self release]; return none(e); } @end
