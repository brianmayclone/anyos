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
#ifndef WXE_HOST_TEST
IMPORT unsigned GetLogicalDrives(void);
#include "win32/drive_strings.h"
EXPORT unsigned GetLogicalDriveStringsA(unsigned cap, char *out) {
    return drive_strings(cap, out, 0);
}
EXPORT unsigned GetLogicalDriveStringsW(unsigned cap, Unit *out) {
    return drive_strings(cap, out, 1);
}
#endif
#include "win32/product_info.h"
IMPORT uintptr_t LoadLibraryA(const char *);
IMPORT int RtlGetVersion(unsigned *);
IMPORT int QueryPerformanceCounter(uint64_t *);

// Registered window messages and clipboard formats share anyOS USER
// atoms. Decode ANSI names before interning them in the kernel.
IMPORT unsigned RegisterWindowMessageW(const Unit *);
IMPORT int MultiByteToWideChar(unsigned, unsigned, const char *, int, Unit *, int);
EXPORT unsigned RegisterWindowMessageA(const char *name) {
  Unit text[256];
  if (!name || !MultiByteToWideChar(0, 0, name, -1, text, 256)) {
    SetLastError(87);
    return 0;
  }
  return RegisterWindowMessageW(text);
}

// Keep the Win32 profile consistent with the NT version and the PEB.
EXPORT int GetVersionExW(unsigned *info) {
  if (RtlGetVersion(info) == 0)
    return 1;
  SetLastError(87);
  return 0;
}

// SHLWAPI ordinal 437 reports the existing Win64 NT compatibility level.
// WXE has no Windows edition, Windows domain membership or terminal server.
EXPORT int IsOS(unsigned feature) {
  unsigned info[69] = {sizeof info};
  if (!GetVersionExW(info) || info[4] != 2)
    return 0;
  switch (feature) {
  case 1: return 1;            // OS_NT
  case 3: return info[1] >= 4; // OS_NT4ORGREATER
  case 7: return info[1] >= 5; // OS_WIN2000ORGREATER
  default: return 0;
  }
}

EXPORT unsigned GetVersion(void) {
  unsigned info[69] = {sizeof info};
  if (!GetVersionExW(info))
    return 0;
  return (info[1] & 255) | ((info[2] & 255) << 8) | ((info[3] & 0x7fff) << 16);
}

// OSVERSIONINFOA stores a 128-byte CSD string instead of 128 UTF-16 units.
// The EX suffix follows that buffer, so it must move too.
IMPORT int WideCharToMultiByte(unsigned, unsigned, const Unit *, int, char *, int,
                               const char *, int *);
EXPORT int GetVersionExA(unsigned *info) {
  if (!info || (info[0] != 148 && info[0] != 156)) {
    SetLastError(87);
    return 0;
  }
  unsigned wide[71] = {0};
  wide[0] = info[0] + 128;
  if (!GetVersionExW(wide))
    return 0;
  char *csd = (char *)(info + 5);
  __builtin_memset(csd, 0, 128);
  if (wide[5] && !WideCharToMultiByte(0, 0, (const Unit *)(wide + 5), -1,
                                      csd, 128, NULL, NULL))
    return 0;
  __builtin_memcpy(info + 1, wide + 1, 16);
  if (info[0] == 156)
    __builtin_memcpy(info + 37, wide + 69, 8);
  return 1;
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

EXPORT int IsWow64Process2(uintptr_t process, uint16_t *machine, uint16_t *native) {
  int wow;
  if (!IsWow64Process(process, machine ? &wow : NULL))
    return 0;
  *machine = wow ? 0x014c : 0;
  if (native)
    *native = 0x8664;
  return 1;
}

// Use the WXE loader including its TLS and DllMain callbacks. Do not treat
// unsupported data-file or resource mappings as executable code.
EXPORT uintptr_t LoadLibraryExA(const char *name, uintptr_t file, unsigned flags) {
  static const char prefix[] = "C:\\Windows\\System32\\";
  enum { ALTERED_SEARCH_PATH = 8, SEARCH_SYSTEM32 = 0x800, SEARCH_DEFAULT_DIRS = 0x1000 };
  if (!name || !*name || file ||
      (flags != ALTERED_SEARCH_PATH && (flags & ~(SEARCH_SYSTEM32 | SEARCH_DEFAULT_DIRS)))) {
    SetLastError(87);
    return 0;
  }
  if (flags == ALTERED_SEARCH_PATH) {
    // WXE already resolves dependencies in System32 first. The altered
    // order is equivalent only for modules directly in that directory.
    for (size_t i = 0; i < sizeof prefix - 1; ++i) {
      unsigned char c = *name++, expected = prefix[i];
      if (c >= 'A' && c <= 'Z') c += 'a' - 'A';
      if (expected >= 'A' && expected <= 'Z') expected += 'a' - 'A';
      if (c != expected) {
        SetLastError(87);
        return 0;
      }
    }
    if (!*name || *name == '.') {
      SetLastError(87);
      return 0;
    }
  } else if (flags != SEARCH_SYSTEM32) {
    return LoadLibraryA(name);
  }
  char path[260];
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
static unsigned profile_integer(const Unit *section, const Unit *key,
                                unsigned fallback, const Unit *path, int system) {
  if (!section || !key || !path || !*path)
    return fallback;
  // WXE exposes its Windows directory at C:\Windows. A relative profile
  // name is resolved there, even when an app changes its working directory.
  Unit absolute[512] = L"C:\\Windows\\";
  if (path[0] != '\\' && path[0] != '/' && path[1] != ':') {
    if (wcscat_s(absolute, 512, path))
      return fallback;
    path = absolute;
  }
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
        return negative ? (system ? 0 : 0 - value) : value;
      }
    }
    if (!n)
      break;
  }
  CloseHandle(f);
  return fallback;
}

EXPORT unsigned GetPrivateProfileIntW(const Unit *section, const Unit *key,
                                      unsigned fallback, const Unit *path) {
  return profile_integer(section, key, fallback, path, 0);
}

EXPORT unsigned GetProfileIntW(const Unit *section, const Unit *key, unsigned fallback) {
  return profile_integer(section, key, fallback, L"win.ini", 1);
}

static unsigned profile_ansi(const char *section, const char *key,
                             unsigned fallback, const char *path, int system) {
  Unit s[512], k[512], p[512];
  if (!section || !key || !path ||
      !MultiByteToWideChar(0, 0, section, -1, s, 512) ||
      !MultiByteToWideChar(0, 0, key, -1, k, 512) ||
      !MultiByteToWideChar(0, 0, path, -1, p, 512))
    return fallback;
  return profile_integer(s, k, fallback, p, system);
}

EXPORT unsigned GetPrivateProfileIntA(const char *section, const char *key,
                                      unsigned fallback, const char *path) {
  return profile_ansi(section, key, fallback, path, 0);
}

EXPORT unsigned GetProfileIntA(const char *section, const char *key, unsigned fallback) {
  return profile_ansi(section, key, fallback, "win.ini", 1);
}

// Per-process registration state. Console input delivery is separate from
// registration. A NULL handler changes only the process Ctrl+C ignore flag.
typedef int (*CtrlHandler)(unsigned);
static CtrlHandler ctrl_handlers[128];
static unsigned ctrl_count, ctrl_lock, ctrl_ignore;

EXPORT int SetConsoleCtrlHandler(CtrlHandler handler, int add) {
  if (!handler) {
    __atomic_store_n(&ctrl_ignore, add != 0, __ATOMIC_RELEASE);
    return 1;
  }
  unsigned error = 0;
  while (__atomic_exchange_n(&ctrl_lock, 1, __ATOMIC_ACQUIRE))
    __asm__ volatile ("pause");
  if (add) {
    if (ctrl_count == sizeof(ctrl_handlers) / sizeof(ctrl_handlers[0]))
      error = 8; // ERROR_NOT_ENOUGH_MEMORY
    else
      ctrl_handlers[ctrl_count++] = handler;
  } else {
    unsigned i = ctrl_count;
    while (i && ctrl_handlers[i - 1] != handler)
      --i;
    if (!i) {
      error = 87; // ERROR_INVALID_PARAMETER
    } else {
      for (; i < ctrl_count; ++i)
        ctrl_handlers[i - 1] = ctrl_handlers[i];
      ctrl_handlers[--ctrl_count] = NULL;
    }
  }
  __atomic_store_n(&ctrl_lock, 0, __ATOMIC_RELEASE);
  if (error)
    SetLastError(error);
  return !error;
}

// Convert 100 ns performance-counter units to the Win32 millisecond clock.
EXPORT uint64_t GetTickCount64(void) {
  uint64_t ticks = 0;
  QueryPerformanceCounter(&ticks);
  return ticks / 10000;
}
EXPORT unsigned GetTickCount(void) { return (unsigned)GetTickCount64(); }

#include "win32/muldiv.h"
#include "system_parameters.h"
#include "dos_path.h"
#ifndef WXE_HOST_TEST
#include "qi_search.h"
#endif

// Convert into a separate buffer before writing so an aliased source is safe.
EXPORT int PathCanonicalizeA(char *out, const char *src) {
  Unit path[PATH_CAP];
  if (!out || !src || !MultiByteToWideChar(0, 0, src, -1, path, PATH_CAP) ||
      !PathCanonicalizeW(path, path))
    return 0;
  return WideCharToMultiByte(0, 0, path, -1, out, PATH_CAP, NULL, NULL) > 0;
}

#include "keyboard.h"
#include "shell_folders.h"

// Reuse the WXE shell view so KERNEL32 and SHELL32 always report the
// same system directories. On a size query the terminating NUL counts.
static unsigned directory_path(unsigned id, void *out, unsigned cap, int wide) {
  const Unit *path = folder_path(id);
  unsigned length = 0;
  while (path[length])
    ++length;
  if (cap <= length)
    return length + 1;
  if (!out) {
    SetLastError(87);
    return 0;
  }
  for (unsigned i = 0; i <= length; ++i) {
    if (wide)
      ((Unit *)out)[i] = path[i];
    else
      ((char *)out)[i] = (char)path[i];
  }
  return length;
}

EXPORT unsigned GetSystemDirectoryW(Unit *out, unsigned cap) {
  return directory_path(37, out, cap, 1);
}
EXPORT unsigned GetSystemDirectoryA(char *out, unsigned cap) {
  return directory_path(37, out, cap, 0);
}
EXPORT unsigned GetWindowsDirectoryW(Unit *out, unsigned cap) {
  return directory_path(36, out, cap, 1);
}
EXPORT unsigned GetWindowsDirectoryA(char *out, unsigned cap) {
  return directory_path(36, out, cap, 0);
}
EXPORT unsigned GetSystemWow64DirectoryW(Unit *out, unsigned cap) {
  return directory_path(41, out, cap, 1);
}
EXPORT unsigned GetSystemWow64DirectoryA(char *out, unsigned cap) {
  return directory_path(41, out, cap, 0);
}

#ifndef WXE_HOST_TEST
#include "win32/global_atoms.h"
#include "win32/net_join.h"
#endif
