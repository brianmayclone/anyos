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
IMPORT void SetLastError(unsigned);
IMPORT uintptr_t LoadLibraryA(const char *);
IMPORT int RtlGetVersion(unsigned *);
IMPORT int QueryPerformanceCounter(uint64_t *);
IMPORT uintptr_t CreateEventW(const void *, int, int, const Unit *);

// WXE anonymous events support waiting and changing the signal state.
// Do not grant a handle with broader permissions than the caller requested.
EXPORT uintptr_t CreateEventExW(const void *attrs, const Unit *name,
                               unsigned flags, unsigned access) {
  const unsigned wait_modify = 0x100002;
  const unsigned all = 0x1f0003;
  if ((flags & ~3u) || (access & ~all)) {
    SetLastError(87);
    return 0;
  }
  if (attrs || name || (access & wait_modify) != wait_modify) {
    SetLastError(50); // ERROR_NOT_SUPPORTED
    return 0;
  }
  uintptr_t event = CreateEventW(NULL, flags & 1, (flags >> 1) & 1, NULL);
  if (!event) SetLastError(8);
  return event;
}

// Keep the Win32 profile consistent with the NT version and the PEB.
EXPORT int GetVersionExW(unsigned *info) {
  if (RtlGetVersion(info) == 0)
    return 1;
  SetLastError(87);
  return 0;
}

// This module is emitted for AMD64 images only. WXE has no API to query
// the architecture of another process, so accept only GetCurrentProcess().
EXPORT int IsWow64Process(uintptr_t process, int *wow64) {
  if (process != UINTPTR_MAX || !wow64) {
    SetLastError(process != UINTPTR_MAX ? 6 : 87);
    return 0;
  }
  *wow64 = 0;
  return 1;
}

// Use the WXE loader including its TLS and DllMain callbacks. Do not treat
// unsupported data-file or resource mappings as executable code.
EXPORT uintptr_t LoadLibraryExA(const char *name, uintptr_t file, unsigned flags) {
  enum { SEARCH_SYSTEM32 = 0x800, SEARCH_DEFAULT_DIRS = 0x1000 };
  if (!name || !*name || file || (flags & ~(SEARCH_SYSTEM32 | SEARCH_DEFAULT_DIRS))) {
    SetLastError(87);
    return 0;
  }
  if (flags != SEARCH_SYSTEM32)
    return LoadLibraryA(name);
  char path[260];
  static const char prefix[] = "C:\\Windows\\System32\\";
  size_t i = 0;
  for (; i < sizeof prefix - 1; i++)
    path[i] = prefix[i];
  for (; *name; name++) {
    if (*name == '/' || *name == '\\' || *name == ':') {
      SetLastError(87);
      return 0;
    }
    if (i == sizeof path - 1) {
      SetLastError(206);
      return 0;
    }
    path[i++] = *name;
  }
  path[i] = 0;
  return LoadLibraryA(path);
}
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

// Read-only HKLM view of the existing WXE version profile. There is no
// persistent application hive yet. Never leave outputs uninitialized on
// success or report a missing installation key as present.
EXPORT long RegGetValueW(uintptr_t key, const Unit *path, const Unit *name,
                         unsigned flags, unsigned *type, void *data, unsigned *bytes) {
  enum { RT_SZ = 2, RT_DWORD = 16, VIEW64 = 0x10000, VIEW32 = 0x20000,
         NOEXPAND = 0x10000000, ZERO_ON_FAILURE = 0x20000000 };
  unsigned capacity = data && bytes ? *bytes : 0;
  unsigned version[71];
  unsigned number;
  Unit digits[11];
  const void *value = NULL;
  unsigned required = 0, kind = 0;
  long error = 2; // ERROR_FILE_NOT_FOUND
  if ((data && !bytes) || (flags & ~(0xffff | VIEW64 | VIEW32 | NOEXPAND | ZERO_ON_FAILURE)) ||
      ((flags & VIEW64) && (flags & VIEW32))) {
    error = 87;
    goto failed;
  }
  if (key != (uintptr_t)(int32_t)0x80000002 && key != 0x80000002u) {
    if ((uint32_t)key < 0x80000000u || (uint32_t)key > 0x80000006u)
      error = 6; // ERROR_INVALID_HANDLE
    goto failed;
  }
  if (!name || !path ||
      _wcsicmp(path, L"SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion"))
    goto failed;
  version[0] = sizeof version;
  if (!GetVersionExW(version)) {
    error = 87;
    goto failed;
  }
  if (!_wcsicmp(name, L"CurrentMajorVersionNumber") ||
      !_wcsicmp(name, L"CurrentMinorVersionNumber")) {
    number = version[!_wcsicmp(name, L"CurrentMajorVersionNumber") ? 1 : 2];
    value = &number;
    required = sizeof number;
    kind = 4; // REG_DWORD
  } else if (!_wcsicmp(name, L"CurrentBuild") || !_wcsicmp(name, L"CurrentBuildNumber")) {
    unsigned n = version[3], i = 10;
    digits[i] = 0;
    do {
      digits[--i] = '0' + n % 10;
      n /= 10;
    } while (n);
    value = digits + i;
    required = (11 - i) * sizeof(Unit);
    kind = 1; // REG_SZ
  } else {
    goto failed;
  }
  if ((flags & 0xffff) && !(flags & (kind == 1 ? RT_SZ : RT_DWORD))) {
    error = 1630; // ERROR_UNSUPPORTED_TYPE
    goto failed;
  }
  if (type) *type = kind;
  if (bytes) *bytes = required;
  if (data) {
    if (capacity < required) {
      error = 234; // ERROR_MORE_DATA
      goto failed;
    }
    for (unsigned i = 0; i != required; i++)
      ((uint8_t *)data)[i] = ((const uint8_t *)value)[i];
  }
  return 0;
failed:
  if (flags & ZERO_ON_FAILURE)
    for (unsigned i = 0; i != capacity; i++)
      ((uint8_t *)data)[i] = 0;
  return error;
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

// WXE provisions these folders in its private drive C. Use the same heap
// for the UTF-16 result and CoTaskMemFree. Unknown IDs must fail with a
// null result so the caller can try its documented fallback.
IMPORT uintptr_t GetProcessHeap(void);
IMPORT void *HeapAlloc(uintptr_t, unsigned, size_t);

EXPORT uint32_t SHGetKnownFolderPath(const uint8_t *id, uint32_t flags,
                                     uintptr_t token, Unit **out) {
  static const struct {
    uint8_t guid[16];
    const char *path;
  } folders[] = {
      {{0xdb, 0x85, 0xb6, 0x3e, 0xf9, 0x65, 0xf6, 0x4c, 0xa0, 0x3a, 0xe3, 0xef, 0x65, 0x72, 0x9f, 0x3d},
       "C:\\Users\\Default\\AppData\\Roaming"},
      {{0x85, 0x27, 0xb3, 0xf1, 0xba, 0x6f, 0xcf, 0x4f, 0x9d, 0x55, 0x7b, 0x8e, 0x7f, 0x15, 0x70, 0x91},
       "C:\\Users\\Default\\AppData\\Local"},
      {{0xa4, 0xa1, 0x20, 0xa5, 0x80, 0x17, 0xf6, 0x4f, 0xbd, 0x18, 0x16, 0x73, 0x43, 0xc5, 0xaf, 0x16},
       "C:\\Users\\Default\\AppData\\LocalLow"},
      {{0x8f, 0x85, 0x6c, 0x5e, 0x22, 0x0e, 0x60, 0x47, 0x9a, 0xfe, 0xea, 0x33, 0x17, 0xb6, 0x71, 0x73},
       "C:\\Users\\Default"},
      {{0x82, 0x5d, 0xab, 0x62, 0xc1, 0xfd, 0xc3, 0x4d, 0xa9, 0xdd, 0x07, 0x0d, 0x1d, 0x49, 0x5d, 0x97},
       "C:\\ProgramData"},
      {{0x3a, 0xcc, 0xbf, 0xb4, 0x2c, 0xdb, 0x4c, 0x42, 0xb0, 0x29, 0x7f, 0xe9, 0x9a, 0x87, 0xc6, 0x41},
       "C:\\Users\\Default\\Desktop"},
      {{0xd0, 0x9a, 0xd3, 0xfd, 0x8f, 0x23, 0xaf, 0x46, 0xad, 0xb4, 0x6c, 0x85, 0x48, 0x03, 0x69, 0xc7},
       "C:\\Users\\Default\\Documents"},
  };
  if (!out)
    return 0x80070057u;
  *out = NULL;
  if (!id || (token && token != UINTPTR_MAX) || (flags & ~0xcc00u))
    return 0x80070057u;
  for (size_t i = 0; i < sizeof(folders) / sizeof(folders[0]); ++i) {
    size_t j = 0;
    while (j < 16 && id[j] == folders[i].guid[j])
      ++j;
    if (j != 16)
      continue;
    const char *path = folders[i].path;
    size_t len = 0;
    while (path[len])
      ++len;
    Unit *copy = HeapAlloc(GetProcessHeap(), 0, (len + 1) * sizeof(Unit));
    if (!copy)
      return 0x8007000eu;
    for (j = 0; j <= len; ++j)
      copy[j] = (uint8_t)path[j];
    *out = copy;
    return 0;
  }
  return 0x80070002u;
}

// WXE exposes a 1 kHz monotonic performance counter backed by sys_uptime_ms.
EXPORT unsigned GetTickCount(void) {
  uint64_t ticks = 0;
  QueryPerformanceCounter(&ticks);
  return (unsigned)ticks;
}

IMPORT unsigned WxeKeyboardLayout(void);
IMPORT unsigned GetCurrentThreadId(void);

// anyOS has one active global layout. The other compiled layouts are
// available for selection but are not simultaneously active input locales.
EXPORT uintptr_t GetKeyboardLayout(unsigned thread) {
  if (thread && thread != GetCurrentThreadId()) {
    SetLastError(50);
    return 0;
  }
  // LayoutId in kernel/src/drivers/input/layout. HKL carries LANGID in
  // its low word. Use that same ID as the device for a standard layout.
  static const unsigned ids[] = {0x0409, 0x0407, 0x0807, 0x040c, 0x0415};
  unsigned index = WxeKeyboardLayout();
  if (index >= sizeof ids / sizeof ids[0]) {
    SetLastError(50);
    return 0;
  }
  return ids[index] * 0x10001u;
}

EXPORT int GetKeyboardLayoutList(int count, uintptr_t *layouts) {
  if (count < 0 || (count && !layouts)) {
    SetLastError(87);
    return 0;
  }
  uintptr_t layout = GetKeyboardLayout(0);
  if (!layout) return 0;
  if (count) layouts[0] = layout;
  return 1;
}
