// Time zones from the data of ICU, in the format that CFTimeZone.c reads.
// anyOS has no folder with zone files.
#import "private.h"
#include <_foundation_unicode/ucal.h>
#include <_foundation_unicode/uenum.h>
#define EN "en_US"

static void put(uint8_t *to, int32_t v) { for (int i = 0; i < 4; i++) to[i] = (uint8_t)((uint32_t)v >> (24 - 8 * i)); }

// NULL if ICU does not know the zone.
PRIVATE CFDataRef _MXEZoneCreateData(CFStringRef name) {
  enum { TIMES = 1000, TYPES = 32, LETTERS = 120 };
  UChar id[128]; CFIndex n = CFStringGetLength(name); if (!n || n >= 128) return NULL;
  CFStringGetCharacters(name, CFRangeMake(0, n), id);
  UErrorCode e = U_ZERO_ERROR; UBool known = false; UChar canonical[128];
  ucal_getCanonicalTimeZoneID(id, (int32_t)n, canonical, 128, &known, &e); if (U_FAILURE(e) || !known) return NULL;
  UCalendar *c = ucal_open(id, (int32_t)n, EN, UCAL_GREGORIAN, &e); if (U_FAILURE(e)) return NULL;
  struct Type { int32_t offset, dst; int text; } types[TYPES]; char letters[LETTERS]; int32_t times[TIMES]; uint8_t which[TIMES];
  int type_count = 0, used = 0, count = 0; BOOL good = YES;
  // The times that 32 bits hold, from December 1901 to January 2038.
  double at = -2147483648.0 * 1000; const double end = 2147483647.0 * 1000;
  while (good && count < TIMES) {
    ucal_setMillis(c, at, &e); int32_t zone = ucal_get(c, UCAL_ZONE_OFFSET, &e), dst = ucal_get(c, UCAL_DST_OFFSET, &e);
    UChar wide[32]; char text[32]; int32_t size = ucal_getTimeZoneDisplayName(c, dst ? UCAL_SHORT_DST : UCAL_SHORT_STANDARD, EN, wide, 31, &e);
    if (U_FAILURE(e)) { good = NO; break; }
    for (int i = 0; i < size; i++) text[i] = wide[i] < 128 ? (char)wide[i] : '-'; text[size] = 0;
    struct Type t = {(zone + dst) / 1000, dst != 0, -1};
    for (int i = 0; i < used; i += (int)strlen(letters + i) + 1) if (!strcmp(letters + i, text)) t.text = i;
    if (t.text < 0) { if (used + size + 1 > LETTERS) { good = NO; break; } t.text = used; memcpy(letters + used, text, (size_t)size + 1); used += size + 1; }
    int k = 0; while (k < type_count && memcmp(&types[k], &t, sizeof t)) k++;
    if (k == type_count) { if (k == TYPES) { good = NO; break; } types[type_count++] = t; }
    times[count] = (int32_t)(at / 1000); which[count++] = (uint8_t)k;
    if (!ucal_getTimeZoneTransitionDate(c, UCAL_TZ_TRANSITION_NEXT, &at, &e) || U_FAILURE(e) || at > end) break;
  }
  ucal_close(c); if (!good) return NULL;
  CFIndex size = 44 + 5 * count + 6 * type_count + used; uint8_t *b = calloc(1, (size_t)size), *p = b + 44; if (!b) return NULL;
  memcpy(b, "TZif", 4); put(b + 32, count); put(b + 36, type_count); put(b + 40, used);
  for (int i = 0; i < count; i++) { put(p, times[i]); p += 4; }
  memcpy(p, which, (size_t)count); p += count;
  for (int i = 0; i < type_count; i++) { put(p, types[i].offset); p[4] = (uint8_t)types[i].dst; p[5] = (uint8_t)types[i].text; p += 6; }
  memcpy(p, letters, (size_t)used);
  CFDataRef d = CFDataCreate(DEFAULT, b, size); free(b); return d;
}
PRIVATE CFMutableArrayRef _MXEZoneCreateNames(void) {
  CFMutableArrayRef a = CFArrayCreateMutable(DEFAULT, 0, &kCFTypeArrayCallBacks); UErrorCode e = U_ZERO_ERROR; int32_t n; const UChar *s;
  UEnumeration *all = ucal_openTimeZoneIDEnumeration(UCAL_ZONE_TYPE_CANONICAL, NULL, NULL, &e);
  while (U_SUCCESS(e) && (s = uenum_unext(all, &n, &e))) { CFStringRef name = CFStringCreateWithCharacters(DEFAULT, s, n); CFArrayAppendValue(a, name); CFRelease(name); }
  if (all) uenum_close(all);
  return a;
}
