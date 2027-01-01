// SPDX-License-Identifier: MIT
// GDI+ text formats: how a string is laid out, see gdiplus_text.c.
#include "dispatcher.h"
#include "gdiplus_text.h"

void *malloc(size_t);
void free(void *);
enum { NO_FIT_BLACK_BOX = 4, LINE_LIMIT = 0x2000, NO_CLIP = 0x4000, TRIM_CHARACTER = 1, TRIM_LAST = 5 };
const StringFormat gdip_default_format = {.trimming = TRIM_CHARACTER};

static int create(StringFormat value, StringFormat **out) {
    if (!gdip_active()) return UNINITIALIZED;
    if (!out) return INVALID;
    if (!(*out = malloc(sizeof **out))) return NO_MEMORY;
    **out = value;
    return OK;
}
int WIN(GdipCreateStringFormat, 12) GdipCreateStringFormat(int flags, u16 language, StringFormat **out) {
    return create((StringFormat){.flags = flags, .trimming = TRIM_CHARACTER, .language = language}, out);
}
int WIN(GdipStringFormatGetGenericDefault, 4) GdipStringFormatGetGenericDefault(StringFormat **out) {
    return create(gdip_default_format, out);
}
int WIN(GdipStringFormatGetGenericTypographic, 4) GdipStringFormatGetGenericTypographic(StringFormat **out) {
    return create((StringFormat){.flags = NO_FIT_BLACK_BOX | LINE_LIMIT | NO_CLIP, .tight = 1}, out);
}
int WIN(GdipCloneStringFormat, 8) GdipCloneStringFormat(const StringFormat *format, StringFormat **out) {
    return format ? create(*format, out) : INVALID;
}
int WIN(GdipDeleteStringFormat, 4) GdipDeleteStringFormat(StringFormat *format) {
    if (!format) return INVALID;
    free(format);
    return OK;
}
#define PROPERTY(set, get, field, last)                                                                                \
    int WIN(set, 8) set(StringFormat *format, int value) {                                                            \
        if (!format || value < 0 || value > (last)) return INVALID;                                                    \
        format->field = value;                                                                                         \
        return OK;                                                                                                     \
    }                                                                                                                  \
    int WIN(get, 8) get(const StringFormat *format, int *out) {                                                       \
        if (!format || !out) return INVALID;                                                                           \
        *out = format->field;                                                                                          \
        return OK;                                                                                                     \
    }
PROPERTY(GdipSetStringFormatAlign, GdipGetStringFormatAlign, align, FAR)
PROPERTY(GdipSetStringFormatLineAlign, GdipGetStringFormatLineAlign, line_align, FAR)
PROPERTY(GdipSetStringFormatHotkeyPrefix, GdipGetStringFormatHotkeyPrefix, hotkey, 2)
PROPERTY(GdipSetStringFormatTrimming, GdipGetStringFormatTrimming, trimming, TRIM_LAST)
PROPERTY(GdipSetStringFormatFlags, GdipGetStringFormatFlags, flags, 0x7fffffff)
int WIN(GdipSetStringFormatDigitSubstitution, 12)
GdipSetStringFormatDigitSubstitution(StringFormat *format, u16 language, int digits) {
    if (!format || digits < 0 || digits > 3) return INVALID;
    format->digits_language = language;
    format->digits = digits;
    return OK;
}
int WIN(GdipGetStringFormatDigitSubstitution, 12)
GdipGetStringFormatDigitSubstitution(const StringFormat *format, u16 *language, int *digits) {
    if (!format) return INVALID;
    if (language) *language = format->digits_language;
    if (digits) *digits = format->digits;
    return OK;
}
int WIN(GdipSetStringFormatMeasurableCharacterRanges, 12)
GdipSetStringFormatMeasurableCharacterRanges(StringFormat *format, int count, const CharacterRange *ranges) {
    enum { VALUE_OVERFLOW = 11 };
    if (!format || !ranges || count < 0) return INVALID;
    if (count > MOST_RANGES) return VALUE_OVERFLOW;
    for (int i = 0; i < count; ++i) format->ranges[i] = ranges[i];
    format->range_count = count;
    return OK;
}
int WIN(GdipGetStringFormatMeasurableCharacterRangeCount, 8)
GdipGetStringFormatMeasurableCharacterRangeCount(const StringFormat *format, int *count) {
    if (!format || !count) return INVALID;
    *count = format->range_count;
    return OK;
}
