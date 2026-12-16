// SPDX-License-Identifier: MIT
// Win64 application settings and wide path helpers. The deployed module
// imports real file operations from WXE, never the build host's C runtime.
#include <stddef.h>
#include <stdint.h>
#ifndef WXE_HOST_TEST
#define EXPORT __declspec(dllexport)
#define IMPORT __declspec(dllimport)
#else
#define EXPORT
#define IMPORT
#endif
typedef uint16_t Unit;
IMPORT uintptr_t CreateFileW(const Unit *, unsigned, unsigned, void *, unsigned,
                             unsigned, uintptr_t);
IMPORT int ReadFile(uintptr_t, void *, unsigned, unsigned *, void *);
IMPORT int CloseHandle(uintptr_t);
EXPORT const Unit *wcsrchr(const Unit *s, Unit c) {
  const Unit *last = NULL;
  if (s)
    do {
      if (*s == c)
        last = s;
    } while (*s++);
  return last;
}
static int copy_string(Unit *out, size_t cap, const Unit *s, int append) {
  if (!out || !cap)
    return 22;
  if (!s) {
    out[0] = 0;
    return 22;
  }
  size_t i = 0;
  if (append)
    while (i < cap && out[i])
      i++;
  while (i < cap) {
    out[i++] = *s;
    if (!*s++)
      return 0;
  }
  out[0] = 0;
  return 34;
}
EXPORT int wcscpy_s(Unit *out, size_t cap, const Unit *s) {
  return copy_string(out, cap, s, 0);
}
EXPORT int wcscat_s(Unit *out, size_t cap, const Unit *s) {
  return copy_string(out, cap, s, 1);
}
static unsigned lower(unsigned c) { return c >= 'A' && c <= 'Z' ? c + 32 : c; }
EXPORT int _wcsicmp(const Unit *a, const Unit *b) {
  while (*a && lower(*a) == lower(*b)) {
    a++;
    b++;
  }
  return (int)lower(*a) - (int)lower(*b);
}
static int matches(const uint8_t *s, const uint8_t *end, const Unit *key) {
  while (s < end && (*s == ' ' || *s == '\t'))
    s++;
  while (s < end && (end[-1] == ' ' || end[-1] == '\t'))
    end--;
  while (s < end && *key && lower(*s) == lower(*key)) {
    s++;
    key++;
  }
  return s == end && !*key;
}
// Read a small ANSI INI file. Oversized lines are discarded whole.
EXPORT unsigned GetPrivateProfileIntW(const Unit *section, const Unit *key,
                                      unsigned fallback, const Unit *path) {
  if (!section || !key || !path)
    return fallback;
  uintptr_t f = CreateFileW(path, 0x80000000u, 3, NULL, 3, 0, 0);
  if (!f || f == UINTPTR_MAX)
    return fallback;
  uint8_t line[1024], block[1024];
  unsigned used = 0, total = 0, n;
  int active = 0;
  while (total < 65536 && ReadFile(f, block, sizeof block, &n, NULL) &&
         n <= sizeof block) {
    total += n;
    for (unsigned i = 0; i < n || (!n && !i); i++) {
      uint8_t ch = n ? block[i] : '\n';
      // A binary or UTF-16 file is not an ANSI profile.
      if (!ch) {
        CloseHandle(f);
        return fallback;
      }
      if (ch != '\n' && ch != '\r') {
        if (used < sizeof line)
          line[used] = ch;
        used++;
        continue;
      }
      if (used >= sizeof line) {
        used = 0;
        active = 0;
        continue;
      }
      line[used] = 0;
      uint8_t *p = line;
      used = 0;
      while (*p == ' ' || *p == '\t')
        p++;
      if (*p == '[') {
        uint8_t *end = ++p;
        while (*end && *end != ']')
          end++;
        active = *end && matches(p, end, section);
      } else if (active && *p != ';') {
        uint8_t *end = p;
        while (*end && *end != '=')
          end++;
        if (!*end || !matches(p, end, key))
          continue;
        p = end + 1;
        while (*p == ' ' || *p == '\t')
          p++;
        int negative = *p == '-';
        if (negative || *p == '+')
          p++;
        unsigned base = 10, value = 0;
        if (*p == '0' && lower(p[1]) == 'x') {
          base = 16;
          p += 2;
        }
        while (*p) {
          unsigned v = (*p >= '0' && *p <= '9') ? (unsigned)(*p - '0')
                                                : lower(*p) - 'a' + 10;
          if (v >= base)
            break;
          value = value * base + v;
          p++;
        }
        CloseHandle(f);
        return negative ? 0 - value : value;
      }
    }
    if (!n)
      break;
  }
  CloseHandle(f);
  return fallback;
}
