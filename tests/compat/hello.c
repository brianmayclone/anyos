// Freestanding PE32+ test for anyOS WXE. No Windows SDK or runtime required.
// The host test checks the final marker, process ID and exit code.
typedef unsigned int DWORD;
typedef unsigned short Unit;
typedef void *HANDLE;
#define IMPORT __declspec(dllimport)

IMPORT int CryptAcquireContextA(HANDLE *, const char *, const char *, DWORD, DWORD);
IMPORT int CryptAcquireContextW(HANDLE *, const Unit *, const Unit *, DWORD, DWORD);
IMPORT int CryptGenRandom(HANDLE, DWORD, void *);
IMPORT int CryptReleaseContext(HANDLE, DWORD);
IMPORT int CryptCreateHash(HANDLE, DWORD, HANDLE, DWORD, HANDLE *);
IMPORT int CryptHashData(HANDLE, const void *, DWORD, DWORD);
IMPORT int CryptGetHashParam(HANDLE, DWORD, void *, DWORD *, DWORD);
IMPORT int CryptDestroyHash(HANDLE);
IMPORT HANDLE LoadLibraryA(const char *);
IMPORT void *GetProcAddress(HANDLE, const char *);
IMPORT HANDLE GetStdHandle(DWORD);
IMPORT int WriteFile(HANDLE, const void *, DWORD, DWORD *, void *);
IMPORT int ReadFile(HANDLE, void *, DWORD, DWORD *, void *);
IMPORT HANDLE CreateFileA(const char *, DWORD, DWORD, void *, DWORD, DWORD,
                          HANDLE);
IMPORT HANDLE CreateFileMappingA(HANDLE, void *, DWORD, DWORD, DWORD, const char *);
IMPORT const char *MapViewOfFile(HANDLE, DWORD, DWORD, DWORD, unsigned long long);
IMPORT int FlushViewOfFile(const void *, unsigned long long);
IMPORT int UnmapViewOfFile(const void *);
IMPORT int CloseHandle(HANDLE);
IMPORT DWORD GetCurrentProcessId(void);
IMPORT DWORD GetCurrentThreadId(void);
IMPORT void SetLastError(DWORD);
IMPORT DWORD GetLastError(void);
#include "windows_once.h"
IMPORT int CompareStringW(DWORD, DWORD, const Unit *, int, const Unit *, int);
IMPORT int CompareStringEx(const Unit *, DWORD, const Unit *, int, const Unit *, int,
                           const void *, const void *, long long);
IMPORT int CompareStringOrdinal(const Unit *, int, const Unit *, int, int);
IMPORT int wcsncpy_s(Unit *, unsigned long long, const Unit *, unsigned long long);
IMPORT const Unit *_get_wide_winmain_command_line(void);
IMPORT const char *_get_narrow_winmain_command_line(void);
IMPORT const Unit **_get_initial_wide_environment(void);
IMPORT int *_errno(void);
IMPORT int _wtol(const Unit *);
IMPORT HANDLE LoadLibraryExA(const char *, HANDLE, DWORD);
IMPORT DWORD RegisterWindowMessageW(const Unit *);
IMPORT DWORD RegisterWindowMessageA(const char *);
IMPORT DWORD RegisterClipboardFormatA(const char *);
IMPORT DWORD RegisterClipboardFormatW(const Unit *);
IMPORT int GetClipboardFormatNameW(DWORD, Unit *, int);
IMPORT int InitOnceBeginInitialize(HANDLE *, DWORD, int *, HANDLE *);
IMPORT int InitOnceComplete(HANDLE *, DWORD, HANDLE);
IMPORT HANDLE GetProcessHeap(void);
IMPORT void *HeapAlloc(HANDLE, DWORD, unsigned long long);
IMPORT int HeapFree(HANDLE, DWORD, void *);
IMPORT __declspec(noreturn) void ExitProcess(DWORD);
void test_runtime(void);
void test_winsock(void);
void test_msi(void);

#include <stdint.h>
#include <stddef.h>
#include "windows_winhttp.h"
#include "windows_crack_url.h"
#include "windows_stream.h"
#include "windows_marshal.h"

IMPORT int _crt_atexit(void (*)(void));
IMPORT __declspec(noreturn) void exit(int);
IMPORT __declspec(noreturn) void _exit(int);

static void at_child_exit(void) { ExitProcess(88); }

int run_service_probe(void);
int test_notify_click(void);
int test_visible_window_data(void);
int test_d2d(int);
int test_wait_all(void);
int test_swap(unsigned);
int test_link_window(int);
int test_raw_window(void);
int test_section_child(const Unit *);
void test_section_inheritance(HANDLE);
#include "windows_session_key.h"
#include "windows_msvcrt_wgl.h"
static int publish_once(HANDLE *control, HANDLE value, HANDLE *context) {
  if (!control || !value) return 0;
  *context = value;
  return 1;
}

void mainCRTStartup(void) {
  int (*cmp)(const Unit *, const Unit *) = GetProcAddress(LoadLibraryA("kernel32.dll"), "lstrcmpW");
  if (!cmp || cmp(NULL, NULL) || cmp(NULL, L"") >= 0 || cmp(L"", NULL) <= 0 ||
      cmp(L"ab", L"abc") >= 0 || cmp(L"Z", L"a") <= 0 || cmp(L"é", L"é")) ExitProcess(3550);
  if (!test_session_keys()) ExitProcess(2337);
  const Unit *mode = _get_wide_winmain_command_line();
  if (mode && mode[0] == 'M' && mode[1] == ':')
    ExitProcess(test_section_child(mode + 2));
  if (mode && CompareStringOrdinal(mode, -1, L"qsvc", -1, 0) == 2)
    ExitProcess(80);
  if (mode && CompareStringOrdinal(mode, -1, L"zsvc", -1, 0) == 2)
    ExitProcess(run_service_probe());
  if (mode && CompareStringOrdinal(mode, -1, L"tray", -1, 0) == 2)
    ExitProcess(test_notify_click() ? 77 : 78);
  if (mode && CompareStringOrdinal(mode, -1, L"swap", -1, 0) == 2) ExitProcess(test_swap(5));
  if (mode && CompareStringOrdinal(mode, -1, L"swapgpu", -1, 0) == 2) ExitProcess(test_swap(1));
  if (mode && CompareStringOrdinal(mode, -1, L"wdata", -1, 0) == 2)
    ExitProcess(test_visible_window_data() ? 75 : 76);
  if (mode && CompareStringOrdinal(mode, -1, L"waitall", -1, 0) == 2)
    ExitProcess(test_wait_all());
  if (mode && CompareStringOrdinal(mode, -1, L"d2d", -1, 0) == 2)
    ExitProcess(test_d2d(1));
  if (mode && CompareStringOrdinal(mode, -1, L"link", -1, 0) == 2)
    ExitProcess(test_link_window(1));
  if (mode && CompareStringOrdinal(mode, -1, L"labels", -1, 0) == 2)
    ExitProcess(test_link_window(0));
  if (mode && CompareStringOrdinal(mode, -1, L"lraw", -1, 0) == 2)
    ExitProcess(test_raw_window());
  if (mode && CompareStringOrdinal(mode, -1, L"crt", -1, 0) == 2) {
    if (_crt_atexit(at_child_exit))
      ExitProcess(1);
    exit(2);
  }
  if (mode && CompareStringOrdinal(mode, -1, L"fast", -1, 0) == 2) {
    if (_crt_atexit(at_child_exit))
      ExitProcess(1);
    _exit(89);
  }
  if (!test_crack_url())
    ExitProcess(193);
  if (mode && CompareStringOrdinal(mode, -1, L"http", -1, 0) == 2)
    ExitProcess(test_winhttp());
  const char path[] = "C:\\compat.txt";
  const char data[] = "anyOS";
  DWORD count = 0;
  DWORD pid = GetCurrentProcessId();
  if (pid <= 1 || pid != GetCurrentThreadId())
    ExitProcess(10);
  HANDLE shell_util = LoadLibraryA("shlwapi.dll");
  int (*is_os)(unsigned) = GetProcAddress(shell_util, "IsOS");
  MemoryStream *(*make_stream)(const void *, unsigned) = GetProcAddress(shell_util, "SHCreateMemStream");
  if (!is_os || (void *)is_os != GetProcAddress(shell_util, (const char *)437) ||
      !is_os(1) || !is_os(3) || !is_os(7) || is_os(0) || is_os(23) || is_os(28) || is_os(30))
    ExitProcess(3522);
  if (!make_stream || (void *)make_stream != GetProcAddress(shell_util, (const char *)12))
    ExitProcess(3523);
  char initial[3] = {'x','y','z'}, copied[3];
  unsigned read_count = 0;
  MemoryStream *mem_stream = make_stream(initial, 3);
  initial[0] = 'a';
  if (!mem_stream || mem_stream->v->read(mem_stream, copied, 3, &read_count) ||
      read_count != 3 || copied[0] != 'x' || copied[2] != 'z' || mem_stream->v->release(mem_stream))
    ExitProcess(3524);
  int stream_error = test_memory_stream();
  if (stream_error)
    ExitProcess(stream_error);
  test_free_marshaler();
  test_runtime();
  test_winsock();
  test_msi();
  SetLastError(1234);
  if (GetLastError() != 1234)
    ExitProcess(11);
  if (CompareStringOrdinal(L"Äpfel", -1, L"äPFEL", 5, 1) != 2 ||
      CompareStringOrdinal(L"x\0a", 3, L"x\0b", 3, 0) != 1 ||
      CompareStringOrdinal(L"Z", 1, L"a", 1, 0) != 1 ||
      CompareStringOrdinal(L"", 0, L"", -1, 0) != 2)
    ExitProcess(25);
  if (CompareStringW(0x409, 1, L"Test", -1, L"test!", 4) != 2 ||
      CompareStringW(0x400, 0, L"Z", 1, L"a", 1) != 3 ||
      CompareStringW(0x7f, 0, L"a", 1, L"b", 1) != 1 ||
      CompareStringW(0xffff, 0, L"Z", 1, L"a", 1) || GetLastError() != 87 ||
      CompareStringW(0, 0x80000000, L"A", 1, L"a", 1) || GetLastError() != 1004)
    ExitProcess(181);
  if (CompareStringEx(L"", 1, L"Native", -1, L"NATIVE!", 6, 0, 0, 0) != 2 ||
      CompareStringEx(0, 0, L"Z", 1, L"a", 1, 0, 0, 0) != 3 ||
      CompareStringEx(0, 0x80000000, L"a", 1, L"a", 1, 0, 0, 0) ||
      GetLastError() != 1004)
    ExitProcess(26);
  Unit wide[4];
  if (wcsncpy_s(wide, 4, L"abcdef", 2) || wide[0] != 'a' || wide[1] != 'b' || wide[2] ||
      wcsncpy_s(wide, 4, L"abcdef", -1) != 80 || wide[2] != 'c' || wide[3] ||
      wcsncpy_s(wide, 4, L"abcd", 4) != 34 || wide[0])
    ExitProcess(27);
  const Unit *wargs = _get_wide_winmain_command_line();
  const char *args = _get_narrow_winmain_command_line();
  if (!wargs || !args || *wargs || *args)
    ExitProcess(28);
  const Unit **env = _get_initial_wide_environment();
  if (!env || !*env || !**env || _wtol(L"\t -42suffix") != -42 ||
      _wtol(L"2147483648") != 2147483647 || *_errno() != 34 ||
      _wtol(L"-2147483648") != (-2147483647 - 1))
    ExitProcess(29);
  if (!LoadLibraryExA("kernel32.dll", 0, 0x800) ||
      !LoadLibraryExA("C:\\Windows\\System32\\kernel32.dll", 0, 8) ||
      LoadLibraryExA("kernel32.dll", 0, 8) || GetLastError() != 87 ||
      LoadLibraryExA("C:\\Windows\\System32\\..\\kernel32.dll", 0, 8) || GetLastError() != 87 ||
      LoadLibraryExA("C:\\Windows\\System32\\kernel32.dll", 0, 0x808) || GetLastError() != 87 ||
      LoadLibraryExA("missing-data.dll", 0, 2) || GetLastError() != 2 ||
      LoadLibraryExA("plugin.dll", 0, 0x800))
    ExitProcess(30);
  // DbgHelp queries its own image via downlevel API-set imports.
  HANDLE memory = LoadLibraryA("api-ms-win-core-memory-l1-1-0.dll");
  HANDLE loader = LoadLibraryA("api-ms-win-core-libraryloader-l1-1-0.dll");
  HANDLE strings = LoadLibraryA("api-ms-win-crt-string-l1-1-0.dll");
  if (!memory || !loader || !strings) ExitProcess(2301);
  HANDLE (*module)(const char *) = GetProcAddress(loader, "GetModuleHandleA");
  size_t (*query)(HANDLE, void *, size_t) = GetProcAddress(memory, "VirtualQuery");
  size_t (*wide_length)(const Unit *) = GetProcAddress(strings, "wcslen");
  uintptr_t region[6];
  if (!module || !query || !wide_length || !module(0) ||
      query(module(0), region, sizeof region) != sizeof region ||
      region[1] != (uintptr_t)module(0) || wide_length(L"test") != 4)
    ExitProcess(2302);

  // Distinct qualified paths can deliberately name different providers.
  int (*copy_dll)(const Unit *, const Unit *, int) =
      GetProcAddress(module("kernel32.dll"), "CopyFileW");
  int (*remove_dll)(const Unit *) = GetProcAddress(module("kernel32.dll"), "DeleteFileW");
  const Unit *duplicate = L"C:\\Windows\\Temp\\api-ms-win-crt-string-l1-1-0.dll";
  if (!copy_dll || !remove_dll ||
      !copy_dll(L"C:\\Windows\\System32\\api-ms-win-crt-string-l1-1-0.dll", duplicate, 1))
    ExitProcess(2311);
  HANDLE local = LoadLibraryA("C:\\Windows\\Temp\\api-ms-win-crt-string-l1-1-0.dll");
  if (!remove_dll(duplicate) || !local || local == strings ||
      module("c:/WINDOWS/TEMP/./api-ms-win-crt-string-l1-1-0.dll") != local ||
      LoadLibraryA("C:/Windows/System32/api-ms-win-crt-string-l1-1-0.dll") != strings ||
      LoadLibraryA("C:/Absent/api-ms-win-crt-string-l1-1-0.dll") ||
      module("api-ms-win-crt-string-l1-1-0.dll") != strings)
    ExitProcess(2312);
  size_t (*local_length)(const Unit *) = GetProcAddress(local, "wcslen");
  if (!local_length || local_length(L"local") != 5) ExitProcess(2313);

  HANDLE filesystem = LoadLibraryA("api-ms-win-crt-filesystem-l1-1-0.dll");
  int (*wstat64)(const Unit *, void *) = GetProcAddress(filesystem, "_wstat64");
  uint64_t metadata[8];
  metadata[7] = 1234;
  if (!wstat64 || wstat64(L"C:\\Windows\\System32", metadata) ||
      (metadata[0] >> 48 & 0xf000) != 0x4000 || metadata[3] ||
      wstat64(L"C:\\Windows\\System32\\kernel32.dll", metadata) ||
      (metadata[0] >> 48 & 0xf000) != 0x8000 || !metadata[3] || metadata[7] != 1234 ||
      wstat64(L"C:\\Windows\\Temp\\WXE.absent", metadata) != -1 || *_errno() != 2)
    ExitProcess(2303);

  DWORD fmt = RegisterClipboardFormatW(L"AnyOS");
  if (fmt < 0xc000 || fmt > 0xffff || RegisterClipboardFormatW(L"anyos") != fmt ||
      GetClipboardFormatNameW(fmt, wide, 4) != 3 || wide[0] != 'A' || wide[3] ||
      GetClipboardFormatNameW(1, wide, 4) || RegisterClipboardFormatW(L"") ||
      GetLastError() != 87)
    ExitProcess(31);
  DWORD message_id = RegisterWindowMessageW(L"AnyOS.TestMessage");
  DWORD other_id = RegisterWindowMessageA("AnyOS.OtherMessage");
  if (message_id < 0xc000 || message_id > 0xffff || other_id < 0xc000 ||
      other_id > 0xffff || other_id == message_id ||
      RegisterWindowMessageA("anyos.testmessage") != message_id ||
      RegisterClipboardFormatA("anyos") != fmt || RegisterWindowMessageW(L"") ||
      GetLastError() != 87 || RegisterWindowMessageA(0) || GetLastError() != 87)
    ExitProcess(186);
  HANDLE once = 0, context = 0;
  int pending;
  if (InitOnceBeginInitialize(&once, 1, &pending, 0) || !pending ||
      !InitOnceBeginInitialize(&once, 0, &pending, 0) || !pending ||
      InitOnceComplete(&once, 0, (HANDLE)3) || GetLastError() != 87 ||
      !InitOnceComplete(&once, 4, 0) ||
      !InitOnceBeginInitialize(&once, 0, &pending, 0) || !pending ||
      !InitOnceComplete(&once, 0, &count) ||
      !InitOnceBeginInitialize(&once, 1, &pending, &context) || pending ||
      context != &count || InitOnceComplete(&once, 0, 0))
    ExitProcess(32);
  HANDLE parallel = 0;
  if (!test_once_callback())
    ExitProcess(188);
  if (!InitOnceBeginInitialize(&parallel, 2, &pending, 0) || !pending ||
      InitOnceBeginInitialize(&parallel, 0, &pending, 0) ||
      InitOnceComplete(&parallel, 0, 0) || !InitOnceComplete(&parallel, 2, &count) ||
      InitOnceComplete(&parallel, 2, 0))
    ExitProcess(33);

  HANDLE heap = GetProcessHeap();
  char *buf = HeapAlloc(heap, 0, 64);
  if (!buf)
    ExitProcess(12);
  HANDLE file = CreateFileA(path, 0x40000000, 0, 0, 2, 0, 0);
  if (file == (HANDLE)-1)
    ExitProcess(13);
  if (!WriteFile(file, data, sizeof(data), &count, 0) || count != sizeof(data))
    ExitProcess(14);
  if (!CloseHandle(file))
    ExitProcess(15);
  file = CreateFileA(path, 0x80000000, 0, 0, 3, 0, 0);
  if (file == (HANDLE)-1)
    ExitProcess(16);
  count = 0;
  if (!ReadFile(file, buf, 64, &count, 0) || count != sizeof(data))
    ExitProcess(17);
  for (DWORD i = 0; i < count; ++i)
    if (buf[i] != data[i])
      ExitProcess(18);
  // The file position is at EOF. The section starts at byte zero, and
  // the view must survive closing both the file and section handles.
  if (CreateFileMappingA(file, 0, 4, 0, 0, 0) || GetLastError() != 5) ExitProcess(81);
  HANDLE section = CreateFileMappingA(file, 0, 2, 0, 0, 0);
  if (!section || MapViewOfFile(section, 2, 0, 0, 0)
      || MapViewOfFile(section, 4, 0, 1, 0)
      || MapViewOfFile(section, 4, 0, 0, sizeof(data) + 1))
    ExitProcess(21);
  if (!CloseHandle(file) || !HeapFree(heap, 0, buf))
    ExitProcess(19);
  const char *view = MapViewOfFile(section, 4, 0, 0, 0);
  if (!view || ((unsigned long long)view & 65535) || !CloseHandle(section))
    ExitProcess(22);
  for (DWORD i = 0; i < sizeof(data); ++i)
    if (view[i] != data[i])
      ExitProcess(23);
  if (UnmapViewOfFile(view + 1) || !UnmapViewOfFile(view) || UnmapViewOfFile(view))
    ExitProcess(24);

  file = CreateFileA(path, 0xc0000000, 0, 0, 3, 0, 0);
  struct { DWORD size; void *descriptor; int inherit; } sa = {sizeof sa, 0, 1};
  // Self-relative descriptor with one GENERIC_READ allow ACE for Everyone.
  static DWORD section_sd[] = {0x80040001, 0, 0, 0, 20, 0x001c0002, 1,
                             0x00140000, 0x80000000, 0x0101, 0x01000000, 0};
  sa.descriptor = section_sd;
  section = CreateFileMappingA(file, &sa, 4, 0, 0, 0);
  // The creator can map its own writable file. A DACL controls later
  // opens, not views through an already granted handle.
  if (!section || !(view = MapViewOfFile(section, 2, 0, 0, 0)) ||
      !UnmapViewOfFile(view) || !CloseHandle(section)) ExitProcess(244);
  section_sd[8] = 0x10000000;
  section = CreateFileMappingA(file, &sa, 2, 0, 0, 0);
  if (!section || MapViewOfFile(section, 2, 0, 0, 0) || GetLastError() != 5 ||
      !CloseHandle(section)) ExitProcess(246);
  static struct { DWORD header; void *owner, *group, *sacl, *dacl; } absolute = {
      0x40001, 0, 0, 0, section_sd + 5
  };
  sa.descriptor = &absolute;
  section_sd[5] = 0x00040002;
  if (CreateFileMappingA(file, &sa, 4, 0, 0, 0) || GetLastError() != 1336)
    ExitProcess(245);
  section_sd[5] = 0x001c0002;
  section = CreateFileMappingA(file, &sa, 4, 0, 0, 0);
  char *edit = (char *)MapViewOfFile(section, 2, 0, 0, 0);
  view = MapViewOfFile(section, 4, 0, 0, 0);
  if (!section || !edit || !view) ExitProcess(82);
  // A view consists of whole pages, also behind the end of a short file.
  if (!FlushViewOfFile(edit, 4096) || FlushViewOfFile(edit + 1, 4096) || GetLastError() != 87)
    ExitProcess(87);
  edit[0] = 'Z';
  test_section_inheritance(section);
  char first;
  if (view[0] != 'Z' || !FlushViewOfFile(edit, 1)
      || !ReadFile(file, &first, 1, &count, 0) || count != 1 || first != 'Z')
    ExitProcess(83);
  if (!CloseHandle(section) || !CloseHandle(file)) ExitProcess(84);
  edit[0] = 'Y';
  if (!UnmapViewOfFile(edit) || view[0] != 'Y' || !UnmapViewOfFile(view))
    ExitProcess(85);
  file = CreateFileA(path, 0x80000000, 0, 0, 3, 0, 0);
  if (!ReadFile(file, &first, 1, &count, 0) || count != 1 || first != 'Y'
      || !CloseHandle(file)) ExitProcess(86);

  HANDLE provider, hash;
  unsigned char digest[32];
  unsigned char random_first[32], random_second[32];
  static const unsigned char expected_sha256[] = {
    0xba,0x78,0x16,0xbf,0x8f,0x01,0xcf,0xea,0x41,0x41,0x40,0xde,0x5d,0xae,0x22,0x23,
    0xb0,0x03,0x61,0xa3,0x96,0x17,0x7a,0x9c,0xb4,0x10,0xff,0x61,0xf2,0x00,0x15,0xad
  };
  if (CryptAcquireContextA(&provider, 0, "unknown", 24, 0xf0000040) || provider
      || !CryptAcquireContextA(&provider, 0, "Microsoft Enhanced RSA and AES Cryptographic Provider", 24, 0xf0000040)
      || !CryptReleaseContext(provider, 0)
      || CryptAcquireContextW(&provider, 0, L"unknown", 24, 0xf0000040)
      || !CryptAcquireContextW(&provider, 0, L"Microsoft Enhanced RSA and AES Cryptographic Provider", 24, 0xf0000040)
      || !CryptGenRandom(provider, 32, random_first) || !CryptGenRandom(provider, 32, random_second)
      || CryptGenRandom(provider, 1, 0) || GetLastError() != 87
      || !CryptCreateHash(provider, 0x800c, 0, 0, &hash)
      || !CryptHashData(hash, "a", 1, 0) || !CryptHashData(hash, "bc", 2, 0))
    ExitProcess(88);
  unsigned different = 0;
  for (DWORD i = 0; i < 32; ++i) different |= random_first[i] ^ random_second[i];
  if (!different) ExitProcess(315);
  count = 0;
  if (!CryptGetHashParam(hash, 2, 0, &count, 0) || count != 32) ExitProcess(89);
  count = 31;
  if (CryptGetHashParam(hash, 2, digest, &count, 0) || GetLastError() != 234
      || count != 32 || !CryptGetHashParam(hash, 2, digest, &count, 0))
    ExitProcess(90);
  for (DWORD i = 0; i < 32; ++i)
    if (digest[i] != expected_sha256[i]) ExitProcess(91);
  if (CryptHashData(hash, "z", 1, 0) || !CryptDestroyHash(hash)
      || CryptDestroyHash(hash) || !CryptReleaseContext(provider, 0))
    ExitProcess(92);
  if (CryptGenRandom(provider, 32, random_first) || GetLastError() != 6) ExitProcess(316);

  static const unsigned char expected_md5[] = {
    0x90,0x01,0x50,0x98,0x3c,0xd2,0x4f,0xb0,0xd6,0x96,0x3f,0x7d,0x28,0xe1,0x7f,0x72
  };
  if (CryptAcquireContextW(&provider, 0, L"Microsoft Base Cryptographic Provider v1.0", 24, 0xf0000040)
      || !CryptAcquireContextW(&provider, 0, L"Microsoft Base Cryptographic Provider v1.0", 1, 0xf0000040)
      || CryptCreateHash(provider, 0x800c, 0, 0, &hash)
      || !CryptCreateHash(provider, 0x8003, 0, 0, &hash)
      || !CryptHashData(hash, "ab", 2, 0) || !CryptHashData(hash, "c", 1, 0))
    ExitProcess(591);
  DWORD info;
  count = sizeof info;
  if (!CryptGetHashParam(hash, 1, &info, &count, 0) || info != 0x8003 ||
      !CryptGetHashParam(hash, 4, &info, &count, 0) || info != 16)
    ExitProcess(592);
  count = 15;
  if (CryptGetHashParam(hash, 2, digest, &count, 0) || GetLastError() != 234 ||
      count != 16 || !CryptGetHashParam(hash, 2, digest, &count, 0))
    ExitProcess(593);
  for (DWORD i = 0; i < 16; ++i)
    if (digest[i] != expected_md5[i]) ExitProcess(594);
  if (CryptHashData(hash, "z", 1, 0) || !CryptDestroyHash(hash)
      || !CryptReleaseContext(provider, 0) || CryptCreateHash(provider, 0x8003, 0, 0, &hash))
    ExitProcess(595);

  HANDLE ntlib = LoadLibraryA("ntdll.dll"), crtlib = LoadLibraryA("msvcrt.dll");
  if (!test_legacy_msvcrt(crtlib)) ExitProcess(2546);
  if (!test_graphics_ctype(crtlib)) ExitProcess(2547);
  if (!test_float_limits()) ExitProcess(2548);
  unsigned short (*upcase)(unsigned short) = GetProcAddress(ntlib, "RtlUpcaseUnicodeChar");
  if (!upcase || upcase(0xfc) != 0xdc || upcase(0xd800) != 0xd800) ExitProcess(109);
  DWORD (*begin)(HANDLE *, DWORD, HANDLE *) = GetProcAddress(ntlib, "RtlRunOnceBeginInitialize");
  DWORD (*complete)(HANDLE *, DWORD, HANDLE) = GetProcAddress(ntlib, "RtlRunOnceComplete");
  void (*init_lock)(uintptr_t *) = GetProcAddress(ntlib, "RtlInitializeSRWLock");
  void (*acquire)(uintptr_t *) = GetProcAddress(ntlib, "RtlAcquireSRWLockExclusive");
  void (*release)(uintptr_t *) = GetProcAddress(ntlib, "RtlReleaseSRWLockExclusive");
  void *(*aligned)(size_t, size_t) = GetProcAddress(crtlib, "_aligned_malloc");
  void (*dispose)(void *) = GetProcAddress(crtlib, "_aligned_free");
  if (!begin || !complete || !aligned || !dispose || !init_lock || !acquire || !release)
    ExitProcess(93);
  HANDLE control = 0, published = 0;
  uintptr_t lock_word = 42;
  init_lock(&lock_word);
  if (lock_word) ExitProcess(94);
  acquire(&lock_word);
  if (!lock_word) ExitProcess(95);
  release(&lock_word);
  SetLastError(321);
  if (lock_word || begin(&control, 0, 0) != 0x103 || complete(&control, 4, 0)
      || begin(&control, 0, 0) != 0x103 || complete(&control, 0, &lock_word)
      || begin(&control, 1, &published) || published != &lock_word || GetLastError() != 321)
    ExitProcess(96);
  DWORD (*execute)(HANDLE *, int (*)(HANDLE *, HANDLE, HANDLE *), HANDLE, HANDLE *) =
      GetProcAddress(ntlib, "RtlRunOnceExecuteOnce");
  HANDLE retry = 0;
  published = 0;
  SetLastError(322);
  if (!execute || execute(&retry, publish_once, 0, &published) != 0xc0000001u ||
      execute(&retry, publish_once, &lock_word, &published) || published != &lock_word ||
      execute(&retry, publish_once, 0, &published) || published != &lock_word ||
      GetLastError() != 322)
    ExitProcess(603);
  HANDLE ldap = LoadLibraryA("wldap32.dll");
  int (*unicode)(const char *, int, Unit *, int) = GetProcAddress(ldap, "LdapUTF8ToUnicode");
  int (*utf8)(const Unit *, int, char *, int) = GetProcAddress(ldap, "LdapUnicodeToUTF8");
  const char *(*ldap_text)(DWORD) = GetProcAddress(ldap, (const char *)22);
  const Unit *(*wide_message)(DWORD) = GetProcAddress(ldap, "ldap_err2stringW");
  Unit wide_buf[3] = {0, 0, '!'};
  char narrow_buf[4] = {0, 0, 0, '!'};
  if (!ldap || !unicode || !utf8 || !ldap_text || !wide_message ||
      ldap_text(0)[0] != 'S' || wide_message(49)[0] != 'I' ||
      unicode("AΩ", 3, 0, 0) != 2 || unicode("AΩ", 3, wide_buf, 2) != 2 ||
      wide_buf[0] != 'A' || wide_buf[1] != 0x3a9 || wide_buf[2] != '!' ||
      utf8(wide_buf, 2, narrow_buf, 3) != 3 || narrow_buf[0] != 'A' ||
      (unsigned char)narrow_buf[1] != 0xce || (unsigned char)narrow_buf[2] != 0xa9 ||
      narrow_buf[3] != '!')
    ExitProcess(605);
  HANDLE mb = LoadLibraryA("api-ms-win-crt-multibyte-l1-1-0.dll");
  int (*setcp)(int) = GetProcAddress(mb, "_setmbcp");
  char *(*findmb)(const char *, unsigned) = GetProcAddress(mb, "_mbschr");
  char *(*anymb)(const char *, const char *) = GetProcAddress(mb, "_mbspbrk");
  int (*cmpmb)(const char *, const char *, size_t) = GetProcAddress(mb, "_mbsnbcmp");
  char *(*copymb)(char *, const char *, size_t) = GetProcAddress(mb, "_mbsnbcpy");
  char bounded[4] = { '!', '!', '!', '!' };
  const char *letters = "aΩz";
  if (!mb || !setcp || !findmb || !anymb || !cmpmb || !copymb ||
      setcp(1252) || findmb(letters, 0xa9) != letters + 2 ||
      setcp(65001) || findmb(letters, 0xa9) || findmb(letters, 0) != letters + 4 ||
      anymb(letters, "zΩ") != letters + 1 || cmpmb(letters, "aΩx", 3) ||
      cmpmb(letters, "aΩx", 4) <= 0 ||
      copymb(bounded, letters, 2) != bounded || bounded[0] != 'a' || bounded[1] ||
      bounded[2] != '!' || setcp(0))
    ExitProcess(606);
  HANDLE drive_kernel = LoadLibraryA("kernel32.dll");
  DWORD (*drives)(void) = GetProcAddress(drive_kernel, "GetLogicalDrives");
  DWORD (*roots_a)(DWORD, char *) = GetProcAddress(drive_kernel, "GetLogicalDriveStringsA");
  DWORD (*roots_w)(DWORD, Unit *) = GetProcAddress(drive_kernel, "GetLogicalDriveStringsW");
  if (!drives || !roots_a || !roots_w)
    ExitProcess(634);
  static char ansi_roots[106];
  static Unit wide_roots[106];
  DWORD root_mask = drives(), capacity = roots_w(0, 0);
  ansi_roots[0] = 123;
  if (!(root_mask & 4) || capacity < 5 || capacity > 105 || capacity % 4 != 1 ||
      roots_a(capacity - 1, ansi_roots) != capacity || ansi_roots[0] != 123)
    ExitProcess(635);
  ansi_roots[capacity] = wide_roots[capacity] = 123;
  if (roots_a(capacity, ansi_roots) != capacity - 1 ||
      roots_w(capacity, wide_roots) != capacity - 1 ||
      ansi_roots[capacity] != 123 || wide_roots[capacity] != 123 ||
      ansi_roots[capacity - 1] || wide_roots[capacity - 1])
    ExitProcess(636);
  for (DWORD i = 0; i < capacity - 1; i += 4) {
    char letter = ansi_roots[i];
    if (letter < 'A' || letter > 'Z' || !(root_mask & (1u << (letter - 'A'))) ||
        ansi_roots[i + 1] != ':' || ansi_roots[i + 2] != 92 || ansi_roots[i + 3])
      ExitProcess(637);
    root_mask &= ~(1u << (letter - 'A'));
    for (DWORD j = i; j < i + 4; ++j)
      if (ansi_roots[j] != wide_roots[j])
        ExitProcess(638);
  }
  if (root_mask)
    ExitProcess(639);
  HANDLE display_user = LoadLibraryA("user32.dll");
  DWORD (*map_key)(DWORD, DWORD) = GetProcAddress(display_user, "MapVirtualKeyW");
  if (!map_key || map_key(27, 0) != 1 || map_key(1, 1) != 27 ||
      map_key(0x25, 4) != 0xe04b || map_key(0xe04b, 3) != 0x25 ||
      map_key(0x36, 1) != 0x10 || map_key(0x36, 3) != 0xa1 ||
      map_key(0xa3, 4) != 0xe01d || map_key('F', 2) != 'F' || map_key('A', 5))
    ExitProcess(629);
  int (*display_mode)(const Unit *, DWORD, void *) = GetProcAddress(display_user, "EnumDisplaySettingsW");
  int (*metric)(int) = GetProcAddress(display_user, "GetSystemMetrics");
  static DWORD devmode[56];
  devmode[55] = 123456;
  devmode[17] = 72;
  // A size that no DEVMODEW has: only the display prefix is written.
  if (!display_mode || !metric || !display_mode(0, 0, devmode) ||
      (devmode[17] & 0xffff) != 188 || devmode[47] || devmode[55] != 123456)
    ExitProcess(607);
  devmode[17] = 220;
  if (!display_mode(0, 0xffffffff, devmode) || devmode[17] != 220 || devmode[42] != 32 ||
      devmode[46] <= 1 || !(devmode[18] & 0x400000) ||
      devmode[43] != (DWORD)metric(0) || devmode[44] != (DWORD)metric(1) ||
      display_mode(L"unknown", 0, devmode) || devmode[55] != 123456)
    ExitProcess(608);
  // The list ends, has no duplicates and contains the current mode.
  static DWORD listed[56], sizes[64];
  DWORD modes = 0, current = 0;
  listed[17] = 220;
  for (; modes < 64 && display_mode(L"\\\\.\\DISPLAY1", modes, listed); ++modes) {
    sizes[modes] = listed[43] | listed[44] << 16;
    if (!listed[43] || !listed[44] || listed[42] != 32 || listed[17] != 220)
      ExitProcess(608);
    for (DWORD i = 0; i < modes; ++i)
      if (sizes[i] == sizes[modes])
        ExitProcess(608);
    current += listed[43] == devmode[43] && listed[44] == devmode[44];
  }
  if (!modes || modes == 64 || current != 1 || display_mode(0, modes, listed))
    ExitProcess(608);
  int (*display_mode_a)(const char *, DWORD, void *) =
      GetProcAddress(display_user, "EnumDisplaySettingsA");
  static DWORD devmode_a[40];
  devmode_a[9] = 123;
  devmode_a[39] = 13579;
  if (!display_mode_a || !display_mode_a(0, 0, devmode_a) ||
      (devmode_a[9] & 0xffff) != 124 || devmode_a[31] || devmode_a[39] != 13579)
    ExitProcess(632);
  devmode_a[9] = 156;
  if (!display_mode_a(0, 0xffffffff, devmode_a) || devmode_a[9] != 156 ||
      devmode_a[26] != devmode[42] || devmode_a[27] != devmode[43] ||
      devmode_a[28] != devmode[44] || devmode_a[30] != devmode[46] ||
      display_mode_a("unknown", 0, devmode_a) || devmode_a[39] != 13579 ||
      !display_mode_a("\\\\.\\display1", modes - 1, devmode_a) ||
      (devmode_a[27] | devmode_a[28] << 16) != sizes[modes - 1] ||
      display_mode_a(0, modes, devmode_a))
    ExitProcess(633);
  HANDLE display_gdi = LoadLibraryA("gdi32.dll");
  HANDLE (*create_dib)(HANDLE, const DWORD *, DWORD, DWORD **, HANDLE, DWORD) =
      GetProcAddress(display_gdi, "CreateDIBSection");
  int (*get_dib)(HANDLE, int, void *) = GetProcAddress(display_gdi, "GetObjectW");
  int (*delete_dib)(HANDLE) = GetProcAddress(display_gdi, "DeleteObject");
  static DWORD v4[27] = {108, 16, -16, 0x200001, 3, 0, 0, 0, 0, 0,
                         0xff0000, 0xff00, 0xff, 0xff000000};
  static DWORD description[26];
  DWORD *pixels = 0;
  HANDLE dib;
  if (!create_dib || !get_dib || !delete_dib ||
      !(dib = create_dib(0, v4, 0, &pixels, 0, 0)) || !pixels)
    ExitProcess(609);
  pixels[255] = 0x80ff3300;
  if (get_dib(dib, sizeof description, description) != sizeof description ||
      description[12] != 3 || description[18] != v4[10] || description[19] != v4[11] ||
      description[20] != v4[12] || pixels[255] != 0x80ff3300 || !delete_dib(dib))
    ExitProcess(610);
  v4[10] = 0xff;
  if (create_dib(0, v4, 0, &pixels, 0, 0) || pixels)
    ExitProcess(611);
  HANDLE vcrt = LoadLibraryA("vcruntime140.dll");
  const char *(*substring)(const char *, const char *) = GetProcAddress(vcrt, "strstr");
  const Unit *(*wide_substring)(const Unit *, const Unit *) = GetProcAddress(vcrt, "wcsstr");
  short (*classify_float)(const float *) = GetProcAddress(LoadLibraryA("ucrtbase.dll"), "_fdtest");
  const char *feature = "GL_A GL_B";
  const Unit *wide_feature = L"aΩΩa";
  union { DWORD bits; float x; } single_test = {1};
  if (!substring || !wide_substring || !classify_float ||
      substring(feature, "GL_B") != feature + 5 || substring(feature, "GL_C") ||
      substring(feature, "") != feature || wide_substring(wide_feature, L"Ωa") != wide_feature + 2 ||
      wide_substring(wide_feature, L"Ωb") || wide_substring(wide_feature, L"") != wide_feature ||
      classify_float(&single_test.x) != -2)
    ExitProcess(612);
  single_test.bits = 0xff800000;
  if (classify_float(&single_test.x) != 1)
    ExitProcess(613);
  HANDLE ucrt_case = LoadLibraryA("ucrtbase.dll");
  float (*nearest)(float) = GetProcAddress(ucrt_case, "roundf");
  long (*nearest_integer)(float) = GetProcAddress(ucrt_case, "lroundf");
  long (*nearest_double)(double) = GetProcAddress(ucrt_case, "lround");
  float (*root_float)(float) = GetProcAddress(ucrt_case, "sqrtf");
  if (!nearest || !nearest_integer || !nearest_double || !root_float ||
      nearest(-2.5f) != -3 || nearest(2.5f) != 3 || nearest(2.49f) != 2 ||
      nearest_integer(-0.5f) != -1 || nearest_integer(0.5f) != 1 ||
      nearest_double(2147483647.25) != 2147483647 ||
      nearest_double(2147483647.5) != (-2147483647 - 1) || root_float(9.0f) != 3)
    ExitProcess(619);
  int *(*local_time)(const long long *) = GetProcAddress(ucrt_case, "_localtime64");
  int *(*gmt_time)(const long long *) = GetProcAddress(ucrt_case, "_gmtime64");
  long long seconds = 0;
  int *calendar = local_time ? local_time(&seconds) : 0;
  if (!gmt_time || !calendar || calendar[3] != 1 || calendar[4] != 0 ||
      calendar[5] != 70 || calendar[6] != 4 || calendar[8] != 0)
    ExitProcess(620);
  seconds = 32535215999LL;
  if (gmt_time(&seconds) != calendar || calendar[5] != 1100 || calendar[7] != 364)
    ExitProcess(621);
  seconds++;
  if (gmt_time(&seconds) || local_time(0))
    ExitProcess(622);
  int (*draw)(void) = GetProcAddress(ucrt_case, "rand");
  void (*seed)(unsigned) = GetProcAddress(ucrt_case, "srand");
  if (!draw || !seed || draw() != 41 || draw() != 18467)
    ExitProcess(624);
  seed(0);
  if (draw() != 38)
    ExitProcess(625);
  seed(1);
  if (draw() != 41 || draw() != 18467 || draw() != 6334)
    ExitProcess(626);
  float (*exp_float)(float) = GetProcAddress(ucrt_case, "expf");
  if (!exp_float || exp_float(0) != 1 || exp_float(1) != 2.718281828459045f ||
      exp_float(-__builtin_inff()) != 0 || !__builtin_isinf(exp_float(90)))
    ExitProcess(629);
  double (*scale_binary)(double, int) = GetProcAddress(ucrt_case, "ldexp");
  if (!scale_binary || scale_binary(-7.0, -3) != -0.875 ||
      scale_binary(1.0, -1074) != 0x1p-1074 || scale_binary(0x1p-1074, 1074) != 1.0 ||
      !__builtin_isinf(scale_binary(1, 1024)) || !__builtin_signbit(scale_binary(-0., 8)))
    ExitProcess(630);
  char *(*copy_string)(char *, const char *) = GetProcAddress(ucrt_case, "strcpy");
  char copy_text[5] = {'x', 'x', 'x', 'x', 'x'};
  if (!copy_string || copy_string(copy_text, "abc") != copy_text || copy_text[0] != 'a' ||
      copy_text[2] != 'c' || copy_text[3] || copy_text[4] != 'x' ||
      copy_string(copy_text, "") != copy_text || copy_text[0] || copy_text[1] != 'b')
    ExitProcess(631);
  float (*log_float)(float) = GetProcAddress(ucrt_case, "logf");
  if (!log_float || log_float(1) != 0 || log_float(2) != 0.6931471805599453f ||
      log_float(0) != -__builtin_inff() || !__builtin_isnan(log_float(-1)))
    ExitProcess(628);
  int (*blank)(int) = GetProcAddress(ucrt_case, "isblank");
  char **(*tz_names)(void) = GetProcAddress(ucrt_case, "__tzname");
  double (*diff_seconds)(long long, long long) = GetProcAddress(ucrt_case, "_difftime64");
  float (*read_float)(const char *, char **) = GetProcAddress(ucrt_case, "strtof");
  int (*double_sign)(double) = GetProcAddress(ucrt_case, "_dsign");
  double (*truncate_double)(double) = GetProcAddress(ucrt_case, "trunc");
  char *unit_end = 0;
  if (!blank || !tz_names || !diff_seconds || !read_float || !double_sign || !truncate_double ||
      !blank(9) || !blank(32) || blank(10) || blank(-1) || !tz_names()[0] ||
      tz_names()[0][0] != 'U' || !tz_names()[1] || diff_seconds(42, 44) != -2 ||
      double_sign(-0.0) != 0x8000 || double_sign(42.0) || truncate_double(-2.75) != -2.0)
    ExitProcess(614);
  long *(*zone_offset)(void) = GetProcAddress(ucrt_case, "__timezone");
  int *(*zone_daylight)(void) = GetProcAddress(ucrt_case, "__daylight");
  void (*zone_reset)(void) = GetProcAddress(ucrt_case, "_tzset");
  DWORD (*dynamic_zone)(void *) = GetProcAddress(LoadLibraryA("kernel32.dll"), "GetDynamicTimeZoneInformation");
  static Unit zone_data[217];
  zone_data[216] = 77;
  if (!zone_offset || !zone_daylight || !zone_reset || !dynamic_zone ||
      dynamic_zone(zone_data) || zone_data[2] != 'C' || zone_data[86] != 'U' ||
      zone_data[87] != 'T' || zone_data[88] != 'C' || zone_data[89] ||
      zone_data[216] != 77 || dynamic_zone(0) != (DWORD)-1 || GetLastError() != 87)
    ExitProcess(617);
  *zone_offset() = 3600;
  *zone_daylight() = 1;
  zone_reset();
  if (*zone_offset() || *zone_daylight()) ExitProcess(618);
  single_test.x = read_float("1.0000000596046447753906250001px", &unit_end);
  if (single_test.bits != 0x3f800001 || !unit_end || *unit_end != 'p' ||
      read_float("1.000000059604644775390625", 0) != 1.0f)
    ExitProcess(615);
  single_test.x = read_float("-0x1p-149", 0);
  if (single_test.bits != 0x80000001) ExitProcess(616);
  Unit *(*lower)(Unit *) = GetProcAddress(ucrt_case, "_wcslwr");
  int (*process_id)(void) = GetProcAddress(ucrt_case, "_getpid");
  Unit mixed[] = { 'X', 0x3a9, 0 };
  if (!lower || lower(mixed) != mixed || mixed[0] != 'x' || mixed[1] != 0x3c9 ||
      mixed[2] || !process_id || (DWORD)process_id() != pid)
    ExitProcess(604);
  if (aligned(12, 3) || aligned(SIZE_MAX, 16)) ExitProcess(97);
  void *empty_block = aligned(0, 16);
  if (!empty_block || ((uintptr_t)empty_block & 15)) ExitProcess(107);
  dispose(empty_block);
  for (size_t align = 1; align <= 4096; align *= 2) {
    unsigned char *block = aligned(513, align);
    if (!block || ((uintptr_t)block & (align-1))) ExitProcess(98);
    block[0] = 12;
    block[512] = 34;
    dispose(block);
  }
  dispose(0);

  HANDLE adv = LoadLibraryA("advapi32.dll");
  DWORD (*sid_size)(unsigned char) = GetProcAddress(adv, "GetSidLengthRequired");
  int (*sid_init)(void *,const void *,unsigned char) = GetProcAddress(adv, "InitializeSid");
  int (*acl_init)(void *,DWORD,DWORD) = GetProcAddress(adv, "InitializeAcl");
  int (*allow)(void *,DWORD,DWORD,void *) = GetProcAddress(adv, "AddAccessAllowedAce");
  int (*ace_at)(void *,DWORD,void **) = GetProcAddress(adv, "GetAce");
  int (*sd_init)(void *,DWORD) = GetProcAddress(adv, "InitializeSecurityDescriptor");
  int (*owner)(void *,void *,int) = GetProcAddress(adv, "SetSecurityDescriptorOwner");
  int (*group)(void *,void *,int) = GetProcAddress(adv, "SetSecurityDescriptorGroup");
  int (*dacl)(void *,int,void *,int) = GetProcAddress(adv, "SetSecurityDescriptorDacl");
  int (*relative)(void *,void *,DWORD *) = GetProcAddress(adv, "MakeSelfRelativeSD");
  if (!sid_size || !sid_init || !acl_init || !allow || !ace_at || !sd_init ||
      !owner || !group || !dacl || !relative) ExitProcess(101);
  const unsigned char nt_auth[6] = {0,0,0,0,0,5};
  DWORD sid[3], acl[7], packed[18], length = 0;
  uintptr_t sd[5];
  void *ace;
  if (sid_size(1) != 12 || sid_init(sid,nt_auth,16) || !sid_init(sid,nt_auth,1)
      || sid[0] != 0x101 || sid[1] != 0x05000000) ExitProcess(102);
  sid[2] = 18;
  if (!acl_init(acl,sizeof acl,2) || !allow(acl,2,123,sid)
      || allow(acl,2,124,sid) || !ace_at(acl,0,&ace) || ace != acl+2
      || acl[3] != 123 || acl[6] != 18 || ace_at(acl,1,&ace)) ExitProcess(103);
  if (!sd_init(sd,1) || !owner(sd,sid,0) || !group(sd,sid,0) || !dacl(sd,1,acl,0)
      || relative(sd,0,&length) || GetLastError() != 122 || length != sizeof packed
      || !relative(sd,packed,&length) || packed[0] != 0x80040001 ||
      packed[1] != 20 || packed[2] != 32 || packed[4] != 44 ||
      packed[17] != 18 || owner(packed,sid,0)) ExitProcess(104);

  DWORD (*sd_length)(const void *) = GetProcAddress(adv, "GetSecurityDescriptorLength");
  int (*sd_valid)(const void *) = GetProcAddress(adv, "IsValidSecurityDescriptor");
  if (!sd_length || !sd_valid || !sd_valid(packed) || !sd_valid(sd)
      || sd_length(packed) != sizeof packed || sd_length(sd) != sizeof sd + 52)
    ExitProcess(105);
  int (*inherit)(const void *,const void *,DWORD **,const void *,DWORD,int,DWORD,HANDLE,const DWORD *) =
      GetProcAddress(adv, "CreatePrivateObjectSecurityWithMultipleInheritance");
  int (*destroy)(DWORD **) = GetProcAddress(adv, "DestroyPrivateObjectSecurity");
  DWORD *child = NULL, mapping[4] = {123, 456, 789, 1023};
  packed[13] |= 0x200;
  packed[14] = 0x80000000u;
  if (!inherit || !destroy || inherit(packed,0,&child,0,0,0,0x78,0,mapping) || child ||
      !inherit(packed,0,&child,0,0,1,0x79,0,mapping) || !child ||
      sd_length(child) != sizeof packed || child[0] != 0x84040001 ||
      child[13] != 0x141200 || child[14] != 123 || packed[14] != 0x80000000u ||
      !destroy(&child) || child) ExitProcess(108);
  unsigned char (*validate)(const DWORD *,DWORD,DWORD) =
      GetProcAddress(ntlib, "RtlValidRelativeSecurityDescriptor");
  if (!validate || !validate(packed,sizeof packed,7) || validate(packed,sizeof packed,8) ||
      validate(packed,sizeof packed-1,0) || validate(packed,19,0)) ExitProcess(110);
  packed[1] = 0xfffffffc;
  if (validate(packed,sizeof packed,1)) ExitProcess(111);
  packed[1] = 3;
  if (sd_valid(packed) || sd_length(packed)) ExitProcess(106);

  char message[] = "WXE_OK pid=0000000000\r\n";
  for (int i = sizeof(message) - 4; pid; --i, pid /= 10)
    message[i] = '0' + pid % 10;
  count = 0;
  if (!WriteFile(GetStdHandle((DWORD)-11), message, sizeof(message) - 1, &count,
                 0) ||
      count != sizeof(message) - 1)
    ExitProcess(20);
  ExitProcess(37);
}
