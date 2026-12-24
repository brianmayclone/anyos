// Reading aloud. anyOS has no voices yet: the list is empty and a text ends at
// once, as if it had been cancelled.
#import <Foundation/Foundation.h>
@interface AVSpeechSynthesisVoice : NSObject
@end
@implementation AVSpeechSynthesisVoice
+ (NSArray *)speechVoices { return @[]; }
+ (id)voiceWithIdentifier:(NSString *)i { return nil; }
+ (id)voiceWithLanguage:(NSString *)l { return nil; }
+ (NSString *)currentLanguageCode { return [[NSLocale preferredLanguages] firstObject]; }
@end
@interface AVSpeechUtterance : NSObject { NSString *_text; }
@property float rate, pitchMultiplier, volume;
@property (retain) id voice;
@end
@implementation AVSpeechUtterance
@synthesize rate = _rate, pitchMultiplier = _pitchMultiplier, volume = _volume, voice = _voice;
+ (id)speechUtteranceWithString:(NSString *)s { return [[[self alloc] initWithString:s] autorelease]; }
- (id)initWithString:(NSString *)s { if ((self = [super init])) { _text = [s copy]; _rate = 0.5; _pitchMultiplier = _volume = 1; } return self; }
- (NSString *)speechString { return _text; }
- (void)dealloc { [_text release]; [_voice release]; [super dealloc]; }
@end
@interface NSObject (MXESpeechDelegate)
- (void)speechSynthesizer:(id)s didCancelSpeechUtterance:(id)u;
@end
@interface AVSpeechSynthesizer : NSObject
@property (assign) id delegate;
@end
@implementation AVSpeechSynthesizer
@synthesize delegate = _delegate;
- (void)cancel:(id)u { if ([_delegate respondsToSelector:@selector(speechSynthesizer:didCancelSpeechUtterance:)]) [_delegate speechSynthesizer:self didCancelSpeechUtterance:u]; }
- (void)speakUtterance:(id)u { [self performSelector:@selector(cancel:) withObject:u afterDelay:0]; }
- (BOOL)isSpeaking { return NO; }
- (BOOL)isPaused { return NO; }
- (BOOL)stopSpeakingAtBoundary:(NSInteger)b { return NO; }
- (BOOL)pauseSpeakingAtBoundary:(NSInteger)b { return NO; }
- (BOOL)continueSpeaking { return NO; }
- (void)dealloc { [NSObject cancelPreviousPerformRequestsWithTarget:self]; [super dealloc]; }
@end
