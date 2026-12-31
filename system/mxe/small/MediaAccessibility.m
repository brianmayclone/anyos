// The look of captions. The desktop has no settings for it, so programs get a
// readable one, white on black, and hear that a film may choose its own.
#import <MediaAccessibility/MediaAccessibility.h>

const CFStringRef kMACaptionAppearanceSettingsChangedNotification = CFSTR("kMACaptionAppearanceSettingsChangedNotification");
const CFStringRef MAMediaCharacteristicDescribesMusicAndSoundForAccessibility = CFSTR("public.accessibility.describes-music-and-sound");
const CFStringRef MAMediaCharacteristicTranscribesSpokenDialogForAccessibility = CFSTR("public.accessibility.transcribes-spoken-dialog");
const CFStringRef MAMediaCharacteristicDescribesVideoForAccessibility = CFSTR("public.accessibility.describes-video");

static CFArrayRef nothing(void) { return CFArrayCreate(NULL, NULL, 0, &kCFTypeArrayCallBacks); }
bool MACaptionAppearanceAddSelectedLanguage(MACaptionAppearanceDomain d, CFStringRef language) { return false; }
CFArrayRef MACaptionAppearanceCopySelectedLanguages(MACaptionAppearanceDomain d) { return nothing(); }
CFArrayRef MACaptionAppearanceCopyPreferredCaptioningMediaCharacteristics(MACaptionAppearanceDomain d) { return nothing(); }
CFArrayRef MAAudibleMediaCopyPreferredCharacteristics(void) { return nothing(); }
MACaptionAppearanceDisplayType MACaptionAppearanceGetDisplayType(MACaptionAppearanceDomain d) { return kMACaptionAppearanceDisplayTypeAutomatic; }
void MACaptionAppearanceSetDisplayType(MACaptionAppearanceDomain d, MACaptionAppearanceDisplayType t) {}

static void film_first(MACaptionAppearanceBehavior *b) { if (b) *b = kMACaptionAppearanceBehaviorUseContentIfAvailable; }
#define COLOUR(name, light) CGColorRef MACaptionAppearanceCopy##name(MACaptionAppearanceDomain d, MACaptionAppearanceBehavior *b) { film_first(b); return CGColorCreateSRGB(light, light, light, 1); }
COLOUR(ForegroundColor, 1)
COLOUR(BackgroundColor, 0)
COLOUR(WindowColor, 0)
#define NUMBER(name, value) CGFloat MACaptionAppearanceGet##name(MACaptionAppearanceDomain d, MACaptionAppearanceBehavior *b) { film_first(b); return value; }
NUMBER(ForegroundOpacity, 1)
NUMBER(BackgroundOpacity, .75)
NUMBER(WindowOpacity, 0)
NUMBER(WindowRoundedCornerRadius, 0)
NUMBER(RelativeCharacterSize, 1)
MACaptionAppearanceTextEdgeStyle MACaptionAppearanceGetTextEdgeStyle(MACaptionAppearanceDomain d, MACaptionAppearanceBehavior *b) {
  film_first(b);
  return kMACaptionAppearanceTextEdgeStyleNone;
}

CTFontDescriptorRef MACaptionAppearanceCopyFontDescriptorForStyle(MACaptionAppearanceDomain d, MACaptionAppearanceBehavior *b, MACaptionAppearanceFontStyle s) {
  film_first(b);
  CFStringRef name = CFSTR("Helvetica");
  if (s == kMACaptionAppearanceFontStyleMonospacedWithSerif) name = CFSTR("Courier");
  if (s == kMACaptionAppearanceFontStyleMonospacedWithoutSerif) name = CFSTR("Menlo");
  if (s == kMACaptionAppearanceFontStyleProportionalWithSerif) name = CFSTR("Times");
  return CTFontDescriptorCreateWithNameAndSize(name, 0);
}
