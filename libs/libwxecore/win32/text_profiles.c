// SPDX-License-Identifier: MIT
// CLSID_TF_InputProcessorProfiles: the languages of the keyboard. No text
// service is installed, so there are no profiles besides the keyboard layouts.
#include "text_services.h"
void *__stdcall CoTaskMemAlloc(size_t);
uintptr_t WIN(GetKeyboardLayout, 4) GetKeyboardLayout(u32);
int WIN(GetKeyboardLayoutList, 8) GetKeyboardLayoutList(int, uintptr_t *);

static const Guid profiles_id = {0x1f02b6c5, 0x7842, 0x4ee6, {0x8a, 0x0b, 0x9a, 0x24, 0x18, 0x3a, 0x95, 0xca}},
    list_id = {0x3d61bf11, 0xac5f, 0x42c8, {0xa4, 0xcb, 0x93, 0x1b, 0xcc, 0x28, 0xc7, 0x44}};
static u16 language(void) { return (u16)GetKeyboardLayout(0); }

static u32 __stdcall query(void *p, const Guid *iid, void **out) {
    if (!out || !iid) return TEXT_INVALID;
    *out = text_same(iid, &text_unknown_id) || text_same(iid, &profiles_id) ? p : NULL;
    return *out ? 0 : TEXT_NO_INTERFACE;
}
static u32 __stdcall hold(void *p) { (void)p; return 2; }
static u32 __stdcall drop(void *p) { (void)p; return 1; }
// Text services cannot be installed.
static u32 __stdcall class_only(void *p, const Guid *id) { (void)p; return id ? TEXT_NOT_THERE : TEXT_INVALID; }
static u32 __stdcall add(void *p, const Guid *id, u16 lang, const Guid *profile, const u16 *text, u32 n, const u16 *file, u32 nf, u32 icon) {
    (void)p; (void)id; (void)lang; (void)profile; (void)text; (void)n; (void)file; (void)nf; (void)icon;
    return TEXT_NOT_THERE;
}
static u32 __stdcall remove_profile(void *p, const Guid *id, u16 lang, const Guid *profile) {
    (void)p; (void)lang;
    return id && profile ? TEXT_FAILED : TEXT_INVALID;
}
static u32 __stdcall processors(void *p, void **out) {
    (void)p;
    if (!out) return TEXT_INVALID;
    *out = NULL;
    return TEXT_NOT_THERE;
}
static u32 __stdcall get_default(void *p, u16 lang, const Guid *category, Guid *id, Guid *profile) {
    (void)p; (void)lang;
    if (!category || !id || !profile) return TEXT_INVALID;
    *id = *profile = (Guid){0};
    return TEXT_FALSE;
}
static u32 __stdcall set_default(void *p, u16 lang, const Guid *id, const Guid *profile) {
    return remove_profile(p, id, lang, profile);
}
static u32 __stdcall get_active(void *p, const Guid *id, u16 *lang, Guid *profile) {
    (void)p;
    if (!id || !lang || !profile) return TEXT_INVALID;
    *lang = language();
    *profile = (Guid){0};
    return TEXT_FALSE;
}
static u32 __stdcall describe(void *p, const Guid *id, u16 lang, const Guid *profile, u16 **out) {
    (void)p; (void)lang;
    if (!id || !profile || !out) return TEXT_INVALID;
    *out = NULL;
    return TEXT_FAILED;
}
static u32 __stdcall current(void *p, u16 *lang) {
    (void)p;
    if (!lang) return TEXT_INVALID;
    *lang = language();
    return 0;
}
static u32 __stdcall change(void *p, u16 lang) { (void)p; return lang == language() ? 0 : TEXT_FAILED; }
static u32 __stdcall languages(void *p, u16 **out, u32 *count) {
    uintptr_t layout[32];
    (void)p;
    if (!out || !count) return TEXT_INVALID;
    *out = NULL;
    *count = 0;
    int n = GetKeyboardLayoutList(32, layout);
    u16 *l = CoTaskMemAlloc(sizeof *l * 33);
    if (!l) return TEXT_NO_MEMORY;
    if (n < 1) layout[0] = GetKeyboardLayout(0), n = 1;
    for (int i = 0; i < n; ++i) { // several layouts can belong to one language
        u32 k = 0;
        while (k < *count && l[k] != (u16)layout[i]) ++k;
        if (k == *count) l[(*count)++] = (u16)layout[i];
    }
    *out = l;
    return 0;
}
static u32 __stdcall profiles(void *p, u16 lang, void **out) {
    (void)p; (void)lang;
    return out ? text_list(&list_id, NULL, 0, 0, out) : TEXT_INVALID;
}
static u32 __stdcall enable(void *p, const Guid *id, u16 lang, const Guid *profile, int on) {
    (void)on;
    return remove_profile(p, id, lang, profile);
}
static u32 __stdcall enabled(void *p, const Guid *id, u16 lang, const Guid *profile, int *on) {
    if (!on) return TEXT_INVALID;
    *on = 0;
    return remove_profile(p, id, lang, profile);
}
static u32 __stdcall substitute(void *p, const Guid *id, u16 lang, const Guid *profile, uintptr_t layout) {
    (void)layout;
    return remove_profile(p, id, lang, profile);
}
static const void *const table[] = {query, hold, drop, class_only, class_only, add, remove_profile, processors, get_default,
    set_default, remove_profile, get_active, describe, current, change, languages, profiles, enable, enabled, enable, substitute};
static const void *const *const object = table;
u32 text_profiles(const Guid *iid, void **out) { return query((void *)&object, iid, out); }
u32 WIN(TF_CreateInputProcessorProfiles, 4) TF_CreateInputProcessorProfiles(void **out) {
    return text_profiles(&profiles_id, out);
}
