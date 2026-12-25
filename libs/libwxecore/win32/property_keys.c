// SPDX-License-Identifier: MIT
// propsys.dll: canonical names of the properties of propkey.h that shortcuts,
// files and documents carry.
#include "dispatcher.h"

typedef struct {
    u32 format[4], id;
} PropertyKey;
DISPATCH_IMPORT void *__stdcall CoTaskMemAlloc(uintptr_t);

#define APP {0x9f4c2855, 0x4b399f79, 0xd4e1d0a8, 0xf3d5e12d}
#define SUMMARY {0xf29f85e0, 0x10684ff9, 0x000891ab, 0xd9b3272b}
#define STORAGE {0xb725f130, 0x101a47ef, 0x6002f1a5, 0xaceb9e8c}
#define VERSION {0x0cef7d53, 0x11d1fa64, 0x000003a2, 0xeeed1ff8}
static const struct {
    const u16 *name;
    PropertyKey key;
} properties[] = {
    {L"System.AppUserModel.RelaunchCommand", {APP, 2}},
    {L"System.AppUserModel.RelaunchIconResource", {APP, 3}},
    {L"System.AppUserModel.RelaunchDisplayNameResource", {APP, 4}},
    {L"System.AppUserModel.ID", {APP, 5}},
    {L"System.AppUserModel.IsDestListSeparator", {APP, 6}},
    {L"System.AppUserModel.ExcludeFromShowInNewInstall", {APP, 8}},
    {L"System.AppUserModel.PreventPinning", {APP, 9}},
    {L"System.AppUserModel.IsDualMode", {APP, 11}},
    {L"System.AppUserModel.StartPinOption", {APP, 12}},
    {L"System.AppUserModel.ToastActivatorCLSID", {APP, 26}},
    {L"System.Title", {SUMMARY, 2}},
    {L"System.Subject", {SUMMARY, 3}},
    {L"System.Author", {SUMMARY, 4}},
    {L"System.Keywords", {SUMMARY, 5}},
    {L"System.Comment", {SUMMARY, 6}},
    {L"System.ItemTypeText", {STORAGE, 4}},
    {L"System.ItemNameDisplay", {STORAGE, 10}},
    {L"System.Size", {STORAGE, 12}},
    {L"System.FileAttributes", {STORAGE, 13}},
    {L"System.DateModified", {STORAGE, 14}},
    {L"System.DateCreated", {STORAGE, 15}},
    {L"System.DateAccessed", {STORAGE, 16}},
    {L"System.FileDescription", {VERSION, 3}},
    {L"System.FileVersion", {VERSION, 4}},
    {L"System.Link.TargetParsingPath", {{0xb9b4b3fc, 0x4a422b51, 0x4132d8b5, 0x25cfaf46}, 2}},
    {L"System.Link.Arguments", {{0x436f2667, 0x4feb14e2, 0x6c140ab3, 0x74b6b553}, 100}},
};
enum { COUNT = sizeof properties / sizeof *properties, NOT_FOUND = 0x8002802bu, POINTER = 0x80004003u };

// Names are compared with their case, as documented.
u32 WIN(PSGetPropertyKeyFromName, 8) PSGetPropertyKeyFromName(const u16 *name, PropertyKey *key) {
    if (!name || !key) return POINTER;
    *key = (PropertyKey){{0}, 0};
    for (u32 i = 0; i < COUNT; ++i) {
        const u16 *a = name, *b = properties[i].name;
        while (*a && *a == *b) ++a, ++b;
        if (*a != *b) continue;
        *key = properties[i].key;
        return 0;
    }
    return NOT_FOUND;
}

u32 WIN(PSGetNameFromPropertyKey, 8) PSGetNameFromPropertyKey(const PropertyKey *key, u16 **name) {
    if (!name) return POINTER;
    *name = NULL;
    if (!key) return POINTER;
    for (u32 i = 0; i < COUNT; ++i) {
        const PropertyKey *known = &properties[i].key;
        if (known->id != key->id || known->format[0] != key->format[0] || known->format[1] != key->format[1] ||
            known->format[2] != key->format[2] || known->format[3] != key->format[3]) continue;
        const u16 *from = properties[i].name;
        u32 n = 0;
        while (from[n]) ++n;
        u16 *copy = CoTaskMemAlloc((n + 1) * 2);
        if (!copy) return 0x8007000eu;
        for (u32 k = 0; k <= n; ++k) copy[k] = from[k];
        *name = copy;
        return 0;
    }
    return NOT_FOUND;
}
