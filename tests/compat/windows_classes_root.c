// SPDX-License-Identifier: MIT
// A key opened below HKEY_CLASSES_ROOT keeps showing the classes of the user
// and those of the machine: a relative name finds a subkey in either of them.
// Use a disposable guest with permission to create machine registry keys.
#include <stddef.h>
#include <stdint.h>
typedef uint16_t WCHAR;
typedef unsigned UINT, DWORD;
typedef unsigned char BYTE;
typedef uintptr_t HKEY;
#define API __declspec(dllimport)
API long __stdcall RegOpenKeyA(HKEY, const char *, HKEY *);
API long __stdcall RegOpenKeyW(HKEY, const WCHAR *, HKEY *);
API long __stdcall RegOpenKeyExW(HKEY, const WCHAR *, DWORD, DWORD, HKEY *);
API long __stdcall RegCreateKeyExW(HKEY, const WCHAR *, DWORD, WCHAR *, DWORD, DWORD, void *, HKEY *, DWORD *);
API long __stdcall RegSetValueExW(HKEY, const WCHAR *, DWORD, DWORD, const BYTE *, DWORD);
API long __stdcall RegQueryValueExW(HKEY, const WCHAR *, DWORD *, DWORD *, BYTE *, DWORD *);
API long __stdcall RegDeleteTreeW(HKEY, const WCHAR *);
API long __stdcall RegCloseKey(HKEY);
API __declspec(noreturn) void __stdcall ExitProcess(UINT);
#define HKEY_CLASSES_ROOT ((HKEY)(intptr_t)(int32_t)0x80000000u)
#define HKEY_CURRENT_USER ((HKEY)(intptr_t)(int32_t)0x80000001u)
#define HKEY_LOCAL_MACHINE ((HKEY)(intptr_t)(int32_t)0x80000002u)
enum { REG_DWORD = 4, KEY_READ = 0x20019, KEY_ALL_ACCESS = 0xf003f, ERROR_FILE_NOT_FOUND = 2 };
enum { REG_CREATED_NEW_KEY = 1, REG_OPENED_EXISTING_KEY = 2 };

#define NAME u"WXE.ClassesTest.71C0A2B4"
#define PHYSICAL u"Software\\Classes\\" NAME

static UINT step;
static void want(int ok) {
    ++step;
    if (!ok) ExitProcess(step);
}
static void make(HKEY root, const WCHAR *name, DWORD value) {
    HKEY key;
    want(!RegCreateKeyExW(root, name, 0, NULL, 0, KEY_ALL_ACCESS, NULL, &key, NULL));
    want(!RegSetValueExW(key, NULL, 0, REG_DWORD, (BYTE *)&value, sizeof value) && !RegCloseKey(key));
}
static DWORD value(HKEY key, const WCHAR *name) {
    HKEY sub;
    DWORD got = 0, size = sizeof got;
    if (RegOpenKeyW(key, name, &sub)) return 0;
    if (RegQueryValueExW(sub, NULL, NULL, NULL, (BYTE *)&got, &size)) got = 0;
    RegCloseKey(sub);
    return got;
}

void mainCRTStartup(void) {
    HKEY all, one, sub;
    DWORD disposition = 0;
    make(HKEY_LOCAL_MACHINE, PHYSICAL u"\\Machine\\1.0\\win64", 1);
    make(HKEY_LOCAL_MACHINE, PHYSICAL u"\\Both", 2);
    make(HKEY_CURRENT_USER, PHYSICAL u"\\User", 3);
    make(HKEY_CURRENT_USER, PHYSICAL u"\\Both", 4);

    want(!RegOpenKeyA(HKEY_CLASSES_ROOT, "WXE.ClassesTest.71C0A2B4", &all)); // step 9
    want(value(all, u"User") == 3);
    want(value(all, u"Machine\\1.0\\win64") == 1);
    want(value(all, u"Both") == 4);
    want(!RegOpenKeyExW(all, u"Machine", 0, KEY_READ, &one));
    want(value(one, u"1.0\\win64") == 1 && !RegCloseKey(one));
    want(RegOpenKeyExW(all, u"Nowhere", 0, KEY_READ, &one) == ERROR_FILE_NOT_FOUND);
    // Creating opens the key that is there, and makes a missing one.
    want(!RegCreateKeyExW(all, u"Machine", 0, NULL, 0, KEY_READ, NULL, &sub, &disposition));
    want(disposition == REG_OPENED_EXISTING_KEY && !RegCloseKey(sub));
    want(!RegCreateKeyExW(all, u"New\\Below", 0, NULL, 0, KEY_READ, NULL, &sub, &disposition));
    want(disposition == REG_CREATED_NEW_KEY && !RegCloseKey(sub));
    want(!RegOpenKeyExW(all, u"New\\Below", 0, KEY_READ, &sub) && !RegCloseKey(sub));
    want(!RegCloseKey(all));

    // The same key opened in one hive shows only that hive.
    want(!RegOpenKeyExW(HKEY_CURRENT_USER, PHYSICAL, 0, KEY_READ, &one)); // step 22
    want(value(one, u"User") == 3 && !value(one, u"Machine\\1.0\\win64") && !RegCloseKey(one));
    want(!RegDeleteTreeW(HKEY_CURRENT_USER, PHYSICAL) && !RegDeleteTreeW(HKEY_LOCAL_MACHINE, PHYSICAL));
    want(RegOpenKeyExW(HKEY_CLASSES_ROOT, NAME, 0, KEY_READ, &one) == ERROR_FILE_NOT_FOUND);
    ExitProcess(0);
}
