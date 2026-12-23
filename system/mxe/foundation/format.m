// `CFStringAppendFormatAndArguments`. The open CoreFoundation does not contain
// it. Follows the String Format Specifiers of Apple's String Programming Guide.
#include "private.h"
#include <ctype.h>
#include <stdio.h>

typedef struct {
  CFIndex start, end;            // literal text before it, and where the text after it begins
  int argument, width, precision; // indexes of arguments; -1 none
  int width_value, precision_value; // -1 none
  char flags[8], length, conversion; // length: H hh, h, l, q (ll, q, j), L, z (z, t)
  Boolean group;
} Spec;
typedef enum { NONE, INT, LONG, DOUBLE, LONG_DOUBLE, POINTER } Kind;
typedef union { int64_t i; double d; long double l; void *p; } Value;

static Kind kind_of(const Spec *s) {
  switch (s->conversion) {
  case 'd': case 'i': case 'D': case 'o': case 'O': case 'u': case 'U': case 'x': case 'X': return s->length == 'l' || s->length == 'q' || s->length == 'z' ? LONG : INT;
  case 'c': case 'C': return INT;
  case 'a': case 'A': case 'e': case 'E': case 'f': case 'F': case 'g': case 'G': return s->length == 'L' ? LONG_DOUBLE : DOUBLE;
  case '@': case 's': case 'S': case 'p': case 'n': return POINTER;
  }
  return NONE;
}

static CFStringRef separator(CFTypeRef options, CFStringRef key) {
  if (!options) return NULL;
  CFTypeRef v = CFGetTypeID(options) == CFLocaleGetTypeID() ? CFLocaleGetValue(options, key) : CFGetTypeID(options) == CFDictionaryGetTypeID() ? CFDictionaryGetValue(options, CFEqual(key, kCFLocaleDecimalSeparator) ? CFSTR("NSDecimalSeparator") : CFSTR("NSThousandsSeparator")) : NULL;
  return v && CFGetTypeID(v) == CFStringGetTypeID() ? v : NULL;
}

// Text with the width and precision of `s`. A character counts, not a byte.
static void append_text(CFMutableStringRef out, CFStringRef text, int width, int precision, Boolean left) {
  CFIndex n = CFStringGetLength(text);
  if (precision >= 0 && n > precision) { n = precision; if (n) { CFRange r = CFStringGetRangeOfComposedCharactersAtIndex(text, n - 1); if (r.location + r.length > n) n = r.location; } }
  if (!left) for (CFIndex i = n; i < width; i++) CFStringAppend(out, CFSTR(" "));
  if (n == CFStringGetLength(text)) CFStringAppend(out, text);
  else { CFStringRef part = CFStringCreateWithSubstring(kCFAllocatorSystemDefault, text, CFRangeMake(0, n)); CFStringAppend(out, part); CFRelease(part); }
  if (left) for (CFIndex i = n; i < width; i++) CFStringAppend(out, CFSTR(" "));
}

static void append_number(CFMutableStringRef out, const Spec *s, Value v, int width, int precision, CFTypeRef options) {
  char format[32], small[128], *text = small; char *f = format; *f++ = '%';
  Kind kind = kind_of(s); Boolean real = kind == DOUBLE || kind == LONG_DOUBLE; CFStringRef point = real ? separator(options, kCFLocaleDecimalSeparator) : NULL;
  CFStringRef group = s->group ? separator(options, kCFLocaleGroupingSeparator) : NULL;
  Boolean left = strchr(s->flags, '-') != NULL || width < 0; if (width < 0) width = -width;
  // Separators change the length; then the width is applied afterwards.
  Boolean plain = !group && (!point || CFEqual(point, CFSTR(".")));
  for (const char *c = s->flags; *c; c++) *f++ = *c;
  if (left && !strchr(s->flags, '-')) *f++ = '-';
  if (plain) *f++ = '*';
  if (precision >= 0) { *f++ = '.'; *f++ = '*'; }
  char c = s->conversion; if (c == 'D' || c == 'U' || c == 'O') c = (char)tolower(c);
  if (kind == LONG) { *f++ = 'l'; *f++ = 'l'; } else if (kind == LONG_DOUBLE) *f++ = 'L'; else if (kind == INT && s->length == 'h') *f++ = 'h'; else if (kind == INT && s->length == 'H') { *f++ = 'h'; *f++ = 'h'; }
  *f++ = c; *f = 0;
#define PRINT(to, room, x) (plain ? precision >= 0 ? snprintf(to, room, format, width, precision, x) : snprintf(to, room, format, width, x) : precision >= 0 ? snprintf(to, room, format, precision, x) : snprintf(to, room, format, x))
#define ANY(to, room) (kind == LONG ? PRINT(to, room, (long long)v.i) : kind == INT ? PRINT(to, room, (int)v.i) : kind == DOUBLE ? PRINT(to, room, v.d) : kind == LONG_DOUBLE ? PRINT(to, room, v.l) : PRINT(to, room, v.p))
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wformat-nonliteral"
  int n = ANY(small, sizeof small);
  if (n >= (int)sizeof small) { text = malloc((size_t)n + 1); ANY(text, (size_t)n + 1); }
#pragma clang diagnostic pop
  if (n < 0) return;
  if (plain) CFStringAppendCString(out, text, kCFStringEncodingASCII);
  else {
    CFMutableStringRef t = CFStringCreateMutable(kCFAllocatorSystemDefault, 0); const char *p = text;
    while (*p && !isdigit((unsigned char)*p)) { UniChar u = (UniChar)*p++; CFStringAppendCharacters(t, &u, 1); }
    size_t whole = strspn(p, "0123456789");
    for (size_t i = 0; i < whole; i++) { if (group && i && (whole - i) % 3 == 0) CFStringAppend(t, group); UniChar u = (UniChar)p[i]; CFStringAppendCharacters(t, &u, 1); }
    for (p += whole; *p; p++) { if (*p == '.' && point) { CFStringAppend(t, point); continue; } UniChar u = (UniChar)*p; CFStringAppendCharacters(t, &u, 1); }
    append_text(out, t, width, -1, left); CFRelease(t);
  }
  if (text != small) free(text);
}

static void append_object(CFMutableStringRef out, CFTypeRef o, int width, int precision, Boolean left, CFTypeRef options) {
  if (!o) { append_text(out, CFSTR("(null)"), width, precision, left); return; }
  id object = (id)o, text;
  if (options && [object respondsToSelector:@selector(descriptionWithLocale:)]) text = [object descriptionWithLocale:(id)options]; else text = [object description];
  append_text(out, text ? (CFStringRef)text : CFSTR("(null)"), width, precision, left);
}

void CFStringAppendFormatAndArguments(CFMutableStringRef out, CFDictionaryRef options, CFStringRef format, va_list arguments) {
  CFIndex n = CFStringGetLength(format), at = 0, count = 0, room = 0, literal = 0; Spec *specs = NULL; int next = 0, most = 0;
  CFStringInlineBuffer b; CFStringInitInlineBuffer(format, &b, CFRangeMake(0, n));
#define CHAR(i) CFStringGetCharacterFromInlineBuffer(&b, i)
#define DIGIT(i) (CHAR(i) >= '0' && CHAR(i) <= '9')
  while (at < n) {
    if (CHAR(at) != '%') { at++; continue; }
    Spec s; memset(&s, 0, sizeof s); s.start = at++; s.argument = s.width = s.precision = s.width_value = s.precision_value = -1; int flags = 0;
    CFIndex d = at; int number = 0; while (DIGIT(d) && number < 100000) number = number * 10 + CHAR(d++) - '0';
    if (d > at && CHAR(d) == '$') { s.argument = number - 1; at = d + 1; }
    for (;; at++) { UniChar c = CHAR(at); if (c == '\'') s.group = true; else if (c && c < 128 && strchr("-+ #0", c)) { if (flags < 6 && !strchr(s.flags, c)) s.flags[flags++] = (char)c; } else break; }
    for (int part = 0; part < 2; part++) {
      if (part) { if (CHAR(at) != '.') break; at++; }
      int *value = part ? &s.precision_value : &s.width_value, *index = part ? &s.precision : &s.width;
      if (CHAR(at) == '*') { at++; number = 0; d = at; while (DIGIT(d) && number < 100000) number = number * 10 + CHAR(d++) - '0'; if (d > at && CHAR(d) == '$') { *index = number - 1; at = d + 1; } else *index = next++; }
      else { number = 0; Boolean any = part; while (DIGIT(at)) { any = true; if (number < 1000000) number = number * 10 + CHAR(at) - '0'; at++; } if (any) *value = number; }
    }
    for (;; at++) { UniChar c = CHAR(at); if (c == 'h') s.length = s.length == 'h' ? 'H' : 'h'; else if (c == 'l') s.length = s.length == 'l' ? 'q' : 'l'; else if (c == 'q' || c == 'j') s.length = 'q'; else if (c == 'L') s.length = 'L'; else if (c == 'z' || c == 't') s.length = 'z'; else break; }
    if (at < n) s.conversion = CHAR(at) < 128 ? (char)CHAR(at) : 0;
    at++; s.end = at < n ? at : n;
    if (s.conversion == 'D' || s.conversion == 'U' || s.conversion == 'O') s.length = 'l';
    if (kind_of(&s) != NONE && s.argument < 0) s.argument = next++;
    if (s.argument > 255 || s.width > 255 || s.precision > 255) { s.conversion = 0; s.argument = s.width = s.precision = -1; }
    if (count == room) specs = realloc(specs, (size_t)(room = room * 2 + 8) * sizeof *specs);
    specs[count++] = s; if (s.argument >= most) most = s.argument + 1; if (s.width >= most) most = s.width + 1; if (s.precision >= most) most = s.precision + 1;
  }
  Kind *kinds = calloc((size_t)most + 1, sizeof *kinds); Value *values = calloc((size_t)most + 1, sizeof *values);
  for (CFIndex i = 0; i < count; i++) { if (specs[i].width >= 0) kinds[specs[i].width] = INT; if (specs[i].precision >= 0) kinds[specs[i].precision] = INT; if (specs[i].argument >= 0) kinds[specs[i].argument] = kind_of(&specs[i]); }
  va_list a; va_copy(a, arguments);
  for (int i = 0; i < most; i++) switch (kinds[i]) {
    case NONE: case INT: values[i].i = va_arg(a, int); break;
    case LONG: values[i].i = va_arg(a, long long); break;
    case DOUBLE: values[i].d = va_arg(a, double); break;
    case LONG_DOUBLE: values[i].l = va_arg(a, long double); break;
    case POINTER: values[i].p = va_arg(a, void *); break;
  }
  va_end(a);
#define LITERAL(from, to) do { if ((to) > (from)) { CFStringRef l_ = CFStringCreateWithSubstring(kCFAllocatorSystemDefault, format, CFRangeMake(from, (to) - (from))); CFStringAppend(out, l_); CFRelease(l_); } } while (0)
  for (CFIndex i = 0; i < count; i++) {
    Spec *s = &specs[i]; LITERAL(literal, s->start); literal = s->end;
    int width = s->width >= 0 ? (int)values[s->width].i : s->width_value < 0 ? 0 : s->width_value, precision = s->precision >= 0 ? (int)values[s->precision].i : s->precision_value;
    Boolean left = strchr(s->flags, '-') != NULL || width < 0; int space = width < 0 ? -width : width; Value v = s->argument >= 0 ? values[s->argument] : (Value){0};
    switch (s->conversion) {
    case '%': CFStringAppend(out, CFSTR("%")); break;
    case '@': append_object(out, v.p, space, precision, left, options); break;
    case 'n': break;
    case 'c': if (s->length != 'l') { char c = (char)v.i; CFStringRef t = CFStringCreateWithBytes(kCFAllocatorSystemDefault, (UInt8 *)&c, 1, (unsigned char)c < 128 ? kCFStringEncodingASCII : kCFStringEncodingMacRoman, false); if (t) { append_text(out, t, space, -1, left); CFRelease(t); } break; } // fall through
    case 'C': { UTF32Char c = (UTF32Char)v.i; UniChar u[2] = {(UniChar)c}; CFIndex k = 1; if (c > 0xffff && c < 0x110000) { CFStringGetSurrogatePairForLongCharacter(c, u); k = 2; } CFStringRef t = CFStringCreateWithCharacters(kCFAllocatorSystemDefault, u, k); append_text(out, t, space, -1, left); CFRelease(t); break; }
    case 's': case 'S':
      if (!v.p) { append_text(out, CFSTR("(null)"), space, precision, left); break; }
      if (s->conversion == 'S' || s->length == 'l') { const UniChar *u = v.p; CFIndex k = 0; while ((precision < 0 || k < precision) && u[k]) k++; CFStringRef t = CFStringCreateWithCharacters(kCFAllocatorSystemDefault, u, k); append_text(out, t, space, -1, left); CFRelease(t); break; }
      { size_t k = precision < 0 ? strlen(v.p) : strnlen(v.p, (size_t)precision); CFStringRef t = CFStringCreateWithBytes(kCFAllocatorSystemDefault, v.p, (CFIndex)k, kCFStringEncodingUTF8, false); if (!t) t = CFStringCreateWithBytes(kCFAllocatorSystemDefault, v.p, (CFIndex)k, kCFStringEncodingMacRoman, false); if (t) { append_text(out, t, space, -1, left); CFRelease(t); } } break;
    case 'p': { char t[24]; snprintf(t, sizeof t, "0x%lx", (unsigned long)v.p); CFStringRef x = CFStringCreateWithCString(kCFAllocatorSystemDefault, t, kCFStringEncodingASCII); append_text(out, x, space, -1, left); CFRelease(x); break; }
    default: if (s->argument >= 0) append_number(out, s, v, width, precision, options); else LITERAL(s->start + 1, s->end);
    }
  }
  LITERAL(literal, n);
  free(specs); free(kinds); free(values);
}
CFStringRef CFStringCreateWithFormatAndArguments(CFAllocatorRef allocator, CFDictionaryRef options, CFStringRef format, va_list arguments) {
  CFMutableStringRef m = CFStringCreateMutable(kCFAllocatorSystemDefault, 0); CFStringAppendFormatAndArguments(m, options, format, arguments);
  CFStringRef s = CFStringCreateCopy(allocator, m); CFRelease(m); return s;
}
