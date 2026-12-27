// The text that control-K takes away and control-Y brings back. Pieces that are
// cut one after another belong together.
#import "kit.h"

static NSMutableString *kept;
static BOOL going;

void _NSInitializeKillRing(void) { if (!kept) kept = [[NSMutableString alloc] init]; }
void _NSNewKillRingSequence(void) { going = NO; }
void _NSSetKillRingToYankedState(void) { going = NO; }
static void begin(void) { _NSInitializeKillRing(); if (!going) [kept setString:@""]; going = YES; }
void _NSAppendToKillRing(NSString *s) { begin(); if (s) [kept appendString:s]; }
void _NSPrependToKillRing(NSString *s) { begin(); if (s) [kept insertString:s atIndex:0]; }
NSString *_NSYankFromKillRing(void) { _NSInitializeKillRing(); return [[kept copy] autorelease]; }
