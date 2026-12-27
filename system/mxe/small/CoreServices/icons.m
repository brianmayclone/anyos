// Icons of the system by the four letters of Carbon. Qt takes the signs of its
// messages from here. An icon is a picture of AppKit.
#import "../../appkit/signs.h"

enum { NO_SUCH_ICON = -2580, BAD_ICON = -2582 };

OSStatus GetIconRef(SInt16 disk, UInt32 creator, UInt32 letters, void **out) {
  if (!out) return NO_SUCH_ICON;
  *out = [MXESign(letters) retain];
  return *out ? 0 : NO_SUCH_ICON;
}
OSStatus AcquireIconRef(void *icon) {
  if (!icon) return BAD_ICON;
  [(id)icon retain];
  return 0;
}
OSStatus ReleaseIconRef(void *icon) {
  if (!icon) return BAD_ICON;
  [(id)icon release];
  return 0;
}
Boolean IsValidIconRef(void *icon) { return icon != NULL; }
