// SPDX-License-Identifier: MIT
// propsys.dll: canonical names of the properties of propkey.h that shortcuts,
// files and documents carry.
#include "property_keys.h"

DISPATCH_IMPORT void *__stdcall CoTaskMemAlloc(uintptr_t);

#define APP {0x9f4c2855, 0x4b399f79, 0xd4e1d0a8, 0xf3d5e12d}
#define SUMMARY {0xf29f85e0, 0x10684ff9, 0x000891ab, 0xd9b3272b}
#define STORAGE {0xb725f130, 0x101a47ef, 0x6002f1a5, 0xaceb9e8c}
#define VERSION {0x0cef7d53, 0x11d1fa64, 0x000003a2, 0xeeed1ff8}
const Property wxe_properties[PROPERTY_COUNT] = {
    {L"System.AppUserModel.RelaunchCommand", {APP, 2}, VT_LPWSTR, NULL},
    {L"System.AppUserModel.RelaunchIconResource", {APP, 3}, VT_LPWSTR, NULL},
    {L"System.AppUserModel.RelaunchDisplayNameResource", {APP, 4}, VT_LPWSTR, NULL},
    {L"System.AppUserModel.ID", {APP, 5}, VT_LPWSTR, NULL},
    {L"System.AppUserModel.IsDestListSeparator", {APP, 6}, VT_BOOL, NULL},
    {L"System.AppUserModel.ExcludeFromShowInNewInstall", {APP, 8}, VT_BOOL, NULL},
    {L"System.AppUserModel.PreventPinning", {APP, 9}, VT_BOOL, NULL},
    {L"System.AppUserModel.IsDualMode", {APP, 11}, VT_BOOL, NULL},
    {L"System.AppUserModel.StartPinOption", {APP, 12}, VT_UI4, NULL},
    {L"System.AppUserModel.ToastActivatorCLSID", {APP, 26}, VT_CLSID, NULL},
    {L"System.Title", {SUMMARY, 2}, VT_LPWSTR, L"Title"},
    {L"System.Subject", {SUMMARY, 3}, VT_LPWSTR, L"Subject"},
    {L"System.Author", {SUMMARY, 4}, VT_VECTOR | VT_LPWSTR, L"Authors"},
    {L"System.Keywords", {SUMMARY, 5}, VT_VECTOR | VT_LPWSTR, L"Tags"},
    {L"System.Comment", {SUMMARY, 6}, VT_LPWSTR, L"Comments"},
    {L"System.ItemTypeText", {STORAGE, 4}, VT_LPWSTR, L"Type"},
    {L"System.ItemNameDisplay", {STORAGE, 10}, VT_LPWSTR, L"Name"},
    {L"System.Size", {STORAGE, 12}, VT_UI8, L"Size"},
    {L"System.FileAttributes", {STORAGE, 13}, VT_UI4, L"Attributes"},
    {L"System.DateModified", {STORAGE, 14}, VT_FILETIME, L"Date modified"},
    {L"System.DateCreated", {STORAGE, 15}, VT_FILETIME, L"Date created"},
    {L"System.DateAccessed", {STORAGE, 16}, VT_FILETIME, L"Date accessed"},
    {L"System.FileDescription", {VERSION, 3}, VT_LPWSTR, L"File description"},
    {L"System.FileVersion", {VERSION, 4}, VT_LPWSTR, L"File version"},
    {L"System.Link.TargetParsingPath", {{0xb9b4b3fc, 0x4a422b51, 0x4132d8b5, 0x25cfaf46}, 2}, VT_LPWSTR, L"Link target"},
    {L"System.Link.Arguments", {{0x436f2667, 0x4feb14e2, 0x6c140ab3, 0x74b6b553}, 100}, VT_LPWSTR, L"Arguments"},
};
enum { NOT_FOUND = 0x8002802bu, POINTER = 0x80004003u };

u32 wxe_property_by_key(const PropertyKey *key) {
    u32 i = 0;
    for (; i < PROPERTY_COUNT; ++i) {
        const PropertyKey *k = &wxe_properties[i].key;
        if (k->id == key->id && k->format[0] == key->format[0] && k->format[1] == key->format[1] &&
            k->format[2] == key->format[2] && k->format[3] == key->format[3]) break;
    }
    return i;
}

// Names are compared with their case, as documented.
u32 wxe_property_by_name(const u16 *name) {
    u32 i = 0;
    for (; i < PROPERTY_COUNT; ++i) {
        const u16 *a = name, *b = wxe_properties[i].name;
        while (*a && *a == *b) ++a, ++b;
        if (*a == *b) break;
    }
    return i;
}

u32 wxe_property_text(const u16 *text, u16 **copy) {
    u32 n = 0;
    while (text[n]) ++n;
    if (!(*copy = CoTaskMemAlloc((n + 1) * sizeof *text))) return 0x8007000eu;
    for (u32 i = 0; i <= n; ++i) (*copy)[i] = text[i];
    return 0;
}

u32 WIN(PSGetPropertyKeyFromName, 8) PSGetPropertyKeyFromName(const u16 *name, PropertyKey *key) {
    if (!name || !key) return POINTER;
    *key = (PropertyKey){{0}, 0};
    const u32 i = wxe_property_by_name(name);
    if (i == PROPERTY_COUNT) return NOT_FOUND;
    *key = wxe_properties[i].key;
    return 0;
}

u32 WIN(PSGetNameFromPropertyKey, 8) PSGetNameFromPropertyKey(const PropertyKey *key, u16 **name) {
    if (!name) return POINTER;
    *name = NULL;
    if (!key) return POINTER;
    const u32 i = wxe_property_by_key(key);
    return i == PROPERTY_COUNT ? NOT_FOUND : wxe_property_text(wxe_properties[i].name, name);
}
