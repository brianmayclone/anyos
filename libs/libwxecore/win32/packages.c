// SPDX-License-Identifier: MIT
// Read-only AppModel inventory. Merely copying an executable into a
// directory does not register it or give the running process an identity.
#include "winrt.h"
extern u16 wxe_uppercase(u16);
extern int wxe_user_subkeys(const u16 *, int (*)(void *, const u16 *, unsigned), void *);
enum { INVALID = 87, SMALL = 122, NO_PACKAGE = 15700 };
static const u16 repository[] =
    L"Software\\Classes\\Local "
    L"Settings\\Software\\Microsoft\\Windows\\CurrentVersion\\AppModel\\Repository\\Packages";

typedef struct Match {
    struct Match *next;
    u32 length, split;
    u16 name[];
} Match;
typedef struct {
    const u16 *family;
    u32 split, count, units;
    Match *head;
    const u16 *full;
} Search;

static int name_char(u16 c) {
    return (c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') || c == '-' || c == '.';
}
static u32 family_split(const u16 *family) {
    if (!family)
        return 0;
    u32 split = 0;
    while (split < 50 && name_char(family[split]))
        split++;
    if (split < 3 || family[split] != '_')
        return 0;
    for (u32 j = 1; j <= 13; j++) {
        u16 c = family[split + j];
        if (!name_char(c) || c == '-' || c == '.')
            return 0;
    }
    return family[split + 14] ? 0 : split;
}
static int equal_part(const u16 *a, const u16 *b, u32 n) {
    for (u32 i = 0; i < n; ++i)
        if (wxe_uppercase(a[i]) != wxe_uppercase(b[i]))
            return 0;
    return 1;
}
static u32 matches(const Search *search, const u16 *full, u32 n) {
    // Name_Version_Architecture_ResourceId_PublisherId. Registry names
    // are folded to uppercase. Match both identity fields, never a prefix.
    u32 pos = 0;
    while (pos < n && name_char(full[pos]))
        ++pos;
    if (pos < 3 || pos > 50 || n <= pos + 14 || n > 127 || full[pos] != '_')
        return 0;
    u32 split = pos;
    if (search->family && (pos != search->split || !equal_part(full, search->family, pos + 1) ||
                           !equal_part(full + n - 14, search->family + pos, 14)))
        return 0;
    for (u32 j = n - 13; j < n; j++)
        if (!name_char(full[j]) || full[j] == '-' || full[j] == '.')
            return 0;
    ++pos;
    for (u32 part = 0; part < 4; part++) {
        u32 value = 0, start = pos;
        while (pos < n && full[pos] >= '0' && full[pos] <= '9') {
            value = value * 10 + full[pos++] - '0';
            if (value > 65535 || pos - start > 5)
                return 0;
        }
        if (pos == start || pos >= n || full[pos++] != (part == 3 ? '_' : '.'))
            return 0;
    }
    u32 arch = pos;
    while (pos < n && name_char(full[pos]))
        ++pos;
    if (pos == arch || pos >= n || full[pos++] != '_')
        return 0;
    u32 resource = pos;
    while (pos < n && (name_char(full[pos]) || full[pos] == '~'))
        ++pos;
    return pos == n - 14 && pos - resource <= 30 ? split : 0;
}
static int collect(void *context, const u16 *name, u32 n) {
    Search *s = context;
    if (s->full && (n != s->split || !equal_part(name, s->full, n)))
        return 0;
    u32 split = matches(s, name, n);
    if (!split)
        return 0;
    if (s->count >= 4096)
        return 8;
    Match *m = malloc(sizeof *m + 2 * (n + 1));
    if (!m)
        return 8;
    m->length = n + 1;
    m->split = split;
    __builtin_memcpy(m->name, name, 2 * m->length);
    m->next = s->head;
    s->head = m;
    ++s->count;
    s->units += m->length;
    return 0;
}
int WIN(GetPackagesByPackageFamily, 20)
    GetPackagesByPackageFamily(const u16 *family, u32 *count, u16 **names, u32 *units, u16 *buffer) {
    Search s = {.family = family, .split = family_split(family)};
    if (!s.split || !count || !units || (*count && !names) || (*units && !buffer))
        return INVALID;
    int err = wxe_user_subkeys(repository, collect, &s);
    if (err == 2)
        err = 0; // no packages registered by this user
    if (!err) {
        if (*count < s.count || *units < s.units)
            err = SMALL;
        *count = s.count;
        *units = s.units;
    }
    while (s.head) {
        Match *m = s.head;
        s.head = m->next;
        if (!err) {
            *names++ = buffer;
            __builtin_memcpy(buffer, m->name, m->length * 2);
            buffer += m->length;
        }
        free(m);
    }
    return err;
}
#ifndef _M_IX86
#include "msix_catalog.h"
#endif
#ifdef WXE_DESKTOP_PACKAGE
#include "desktop_package.h"
int WIN(GetCurrentPackageId, 8) GetCurrentPackageId(u32 *len, void *buffer) {
    return current_app_id(len, buffer);
}
int WIN(GetCurrentPackageFamilyName, 8) GetCurrentPackageFamilyName(u32 *len, u16 *name) {
    return current_app_string(len, name, msix_family, sizeof msix_family / 2);
}
int WIN(GetCurrentPackageFullName, 8) GetCurrentPackageFullName(u32 *len, u16 *name) {
    return current_app_string(len, name, msix_full, sizeof msix_full / 2);
}
int WIN(GetCurrentApplicationUserModelId, 8) GetCurrentApplicationUserModelId(u32 *len, u16 *name) {
    return current_app_string(len, name, msix_aumid, sizeof msix_aumid / 2);
}
#else
int WIN(GetCurrentPackageId, 8) GetCurrentPackageId(u32 *len, void *buffer) {
    // Without offline provisioning, a registered package
    // or an App-V manifest does not give a process an MSIX identity.
    (void)buffer;
    return len ? NO_PACKAGE : INVALID;
}
int WIN(GetCurrentPackageFamilyName, 8) GetCurrentPackageFamilyName(u32 *len, u16 *name) {
    return !len || (*len && !name) ? INVALID : NO_PACKAGE;
}
int WIN(GetCurrentPackageFullName, 8) GetCurrentPackageFullName(u32 *len, u16 *name) {
    return !len || (*len && !name) ? INVALID : NO_PACKAGE;
}
int WIN(GetCurrentApplicationUserModelId, 8) GetCurrentApplicationUserModelId(u32 *len, u16 *name) {
    return !len || (*len && !name) ? INVALID : NO_PACKAGE;
}

#endif

// Windows.Management.Deployment.PackageManager. This projection exposes
// read-only snapshots, with one cursor per iterator. No deployment method
// may report success until there is an actual MSIX deployment engine.
u32 __stdcall WindowsCreateString(const u16 *, u32, void **);
const u16 *__stdcall WindowsGetStringRawBuffer(const void *, u32 *);
enum {
    POINTER = 0x80004003,
    BAD_ARG = 0x80070057,
    NO_INTERFACE = 0x80004002,
    NOT_IMPL = 0x80004001,
    NOMEM = 0x8007000e,
    BOUNDS = 0x8000000b,
    DENIED = 0x80070005,
    UNREGISTERED = 0x80040154
};
enum { FACTORY, MANAGER, SEQUENCE, ITERATOR, PACKAGE, IDENTITY, POLICY_STATICS2, ANALYTICS, VERSION_INFO, URI_FACTORY, URI, STAGE_FACTORY, STAGE_OPTIONS, LIMITED, FEATURE_RESULT, PROPERTY_STATICS, BOXED_VALUE, APP_STATICS, APP_DATA, LOCAL_SETTINGS, LOCAL_VALUES, VALUE_MAP, APP_DATA2, STORAGE_FOLDER, STORAGE_ITEM, PREFS, STRING_VIEW, UI_FACTORY, UI_SETTINGS, UI_COLORS, UI_SCALING, UI_SOURCE, UI_WEAK, NETWORK_INFO, NETWORK_PROFILE, INTERACTIVE_SESSION, CONNECTION_COST, COMPOSITOR_FACTORY, COMPOSITOR, COLOR_BRUSH, BASE_BRUSH, DESKTOP_INTEROP, DESKTOP_TARGET, COMPOSITION_TARGET, CONTAINER, SPRITE, SPRITE_CONTAINER, VISUAL, VISUAL_LIST, VISUAL2, COMPOSITION_OBJECT, CORE_APP, CORE_PROPERTIES, COMP_INTEROP, GRAPHICS_DEVICE, GRAPHICS_INTEROP, API_INFO, DEVICE_REPLACED, COMPOSITOR2, MASK_BRUSH, DRAWING_SURFACE, SURFACE_LINK, DRAWING_INTEROP, SURFACE_BRUSH, SYSTEM_BACKDROP, UI_EFFECTS, COMPOSITION_STATICS, COMPOSITION_CAPS, AGILE, UNKNOWN, INSPECTABLE };
typedef struct {
    u32 a;
    u16 b, c;
    u8 d[8];
} Guid;
// Windows metadata identities, including IIterable<Package> and IIterator<Package>.
static const Guid iid[] = {
    {0x35, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}},
    {0x9a7d4b65, 0x5e8f, 0x4fc7, {0xa2, 0xe5, 0x7f, 0x69, 0x25, 0xcb, 0x8b, 0x53}},
    {0x69ad6aa7, 0x0c49, 0x5f27, {0xa5, 0xeb, 0xef, 0x4d, 0x59, 0x46, 0x7b, 0x6d}},
    {0x0217f069, 0x025c, 0x5ee6, {0xa8, 0x7f, 0xe7, 0x82, 0xe3, 0xb6, 0x23, 0xae}},
    {0x163c792f, 0xbd75, 0x413c, {0xbf, 0x23, 0xb1, 0xfe, 0x7b, 0x95, 0xd8, 0x25}},
    {0x1adb665e, 0x37c7, 0x4790, {0x99, 0x80, 0xdd, 0x7a, 0xe7, 0x4e, 0x8b, 0xb2}},
    {0xb68f9a8c, 0x39e0, 0x4649, {0xb2, 0xe4, 0x07, 0x0a, 0xb8, 0xa5, 0x79, 0xb3}},
    {0x1d5ee066, 0x188d, 0x5ba9, {0x43, 0x87, 0xac, 0xae, 0xb0, 0xe7, 0xe3, 0x05}},
    {0x926130b8, 0x9955, 0x4c74, {0xbd, 0xc1, 0x7c, 0xd0, 0xde, 0xcf, 0x9b, 0x03}},
    {0x44a9796f, 0x723e, 0x4fdf, {0xa2, 0x18, 0x03, 0x3e, 0x75, 0xb0, 0xc0, 0x84}},
    {0x9e365e57, 0x48b2, 0x4160, {0x95, 0x6f, 0xc7, 0x38, 0x51, 0x20, 0xbb, 0xfc}},
    {0x35, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}},
    {0x0b110c9c, 0xb95d, 0x4c56, {0xbd, 0x36, 0x6d, 0x65, 0x68, 0x00, 0xd0, 0x6b}},
    {0x8be612d4, 0x302b, 0x5fbf, {0xa6, 0x32, 0x1a, 0x99, 0xe4, 0x3e, 0x89, 0x25}},
    {0xd45156a6, 0x1e24, 0x5ddd, {0xab, 0xb4, 0x61, 0x88, 0xab, 0xa4, 0xd5, 0xbf}},
    {0x629bdbc8, 0xd932, 0x4ff4, {0x96, 0xb9, 0x8d, 0x96, 0xc5, 0xc1, 0xe8, 0x58}},
    {0x4bd682dd, 0x7554, 0x40e9, {0x9a, 0x9b, 0x82, 0x65, 0x4e, 0xde, 0x7e, 0x62}},
    {0x5612147b, 0xe843, 0x45e3, {0x94, 0xd8, 0x06, 0x16, 0x9e, 0x3c, 0x8e, 0x17}},
    {0xc3da6fb7, 0xb744, 0x4b45, {0xb0, 0xb8, 0x22, 0x3a, 0x09, 0x38, 0xd0, 0xdc}},
    {0xc5aefd1e, 0xf467, 0x40ba, {0x85, 0x66, 0xab, 0x64, 0x0a, 0x44, 0x1e, 0x1d}},
    {0x8a43ed9f, 0xf4e6, 0x4421, {0xac, 0xf9, 0x1d, 0xab, 0x29, 0x86, 0x82, 0x0c}},
    {0x1b0d3570, 0x0877, 0x5ec2, {0x8a, 0x2c, 0x3b, 0x95, 0x39, 0x50, 0x6a, 0xca}},
    {0x9e65cd69, 0x0ba3, 0x4e32, {0xbe, 0x29, 0xb0, 0x2d, 0xe6, 0x60, 0x76, 0x38}},
    {0x72d1cb78, 0xb3ef, 0x4f75, {0xa8, 0x0b, 0x6f, 0xd9, 0xda, 0xe2, 0x94, 0x4b}},
    {0x4207a996, 0xca2f, 0x42f7, {0xbd, 0xe8, 0x8b, 0x10, 0x45, 0x7a, 0x7f, 0x30}},
    {0x01bf4326, 0xed37, 0x4e96, {0xb0, 0xe9, 0xc1, 0x34, 0x0d, 0x1e, 0xa1, 0x58}},
    {0x2f13c006, 0xa03a, 0x5f69, {0xb0, 0x90, 0x75, 0xa4, 0x3e, 0x33, 0x42, 0x3e}},
    {0x35, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}},
    {0x85361600, 0x1c63, 0x4627, {0xbc, 0xb1, 0x3a, 0x89, 0xe0, 0xbc, 0x9c, 0x55}},
    {0x03021be4, 0x5254, 0x4781, {0x81, 0x94, 0x51, 0x68, 0xf7, 0xd0, 0x6d, 0x7b}},
    {0xbad82401, 0x2721, 0x44f9, {0xbb, 0x91, 0x2b, 0xb2, 0x28, 0xbe, 0x44, 0x2f}},
    {0x38, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}},
    {0x37, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}},
    {0x5074f851, 0x950d, 0x4165, {0x9c, 0x15, 0x36, 0x56, 0x19, 0x48, 0x1e, 0xea}},
    {0x71ba143c, 0x598e, 0x49d0, {0x84, 0xeb, 0x8f, 0xeb, 0xae, 0xdc, 0xc1, 0x95}},
    {0x60884631, 0xdd3a, 0x4576, {0x9c, 0x8d, 0xe8, 0x02, 0x76, 0x18, 0xbd, 0xce}},
    {0xbad7d829, 0x3416, 0x4b10, {0xa2, 0x02, 0xba, 0xc0, 0xb0, 0x75, 0xbd, 0xae}},
    {0x35, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}},
    {0xb403ca50, 0x7f8c, 0x4e83, {0x98, 0x5f, 0xcc, 0x45, 0x06, 0x00, 0x36, 0xd8}},
    {0x2b264c5e, 0xbf35, 0x4831, {0x86, 0x42, 0xcf, 0x70, 0xc2, 0x0f, 0xff, 0x2f}},
    {0xab0d7608, 0x30c0, 0x40e9, {0xb5, 0x68, 0xb6, 0x0a, 0x6b, 0xd1, 0xfb, 0x46}},
    {0x29e691fa, 0x4567, 0x4dca, {0xb3, 0x19, 0xd0, 0xf2, 0x07, 0xeb, 0x68, 0x07}},
    {0x6329d6ca, 0x3366, 0x490e, {0x9d, 0xb3, 0x25, 0x31, 0x29, 0x29, 0xac, 0x51}},
    {0xa1bea8ba, 0xd726, 0x4663, {0x81, 0x29, 0x6b, 0x5e, 0x79, 0x27, 0xff, 0xa6}},
    {0x02f6bc74, 0xed20, 0x4773, {0xaf, 0xe6, 0xd4, 0x9b, 0x4a, 0x93, 0xdb, 0x32}},
    {0x08e05581, 0x1ad1, 0x4f97, {0x97, 0x57, 0x40, 0x2d, 0x76, 0xe4, 0x23, 0x3b}},
    {0x02f6bc74, 0xed20, 0x4773, {0xaf, 0xe6, 0xd4, 0x9b, 0x4a, 0x93, 0xdb, 0x32}},
    {0x117e202d, 0xa859, 0x4c89, {0x87, 0x3b, 0xc2, 0xaa, 0x56, 0x67, 0x88, 0xe3}},
    {0x8b745505, 0xfd3e, 0x4a98, {0x84, 0xa8, 0xe9, 0x49, 0x46, 0x8c, 0x6b, 0xcb}},
    {0x3052b611, 0x56c3, 0x4c3e, {0x8b, 0xf3, 0xf6, 0xe1, 0xad, 0x47, 0x3f, 0x06}},
    {0xbcb4ad45, 0x7609, 0x4550, {0x93, 0x4f, 0x16, 0x00, 0x2a, 0x68, 0xfd, 0xed}},
    {0x0aacf7a4, 0x5e1d, 0x49df, {0x80, 0x34, 0xfb, 0x6a, 0x68, 0xbc, 0x5e, 0xd1}},
    {0x8a43ed9f, 0xf4e6, 0x4421, {0xac, 0xf9, 0x1d, 0xab, 0x29, 0x86, 0x82, 0x0c}},
    {0x25297d5c, 0x3ad4, 0x4c9c, {0xb5, 0xcf, 0xe3, 0x6a, 0x38, 0x51, 0x23, 0x30}},
    {0xfb22c6e1, 0x80a2, 0x4667, {0x99, 0x36, 0xdb, 0xea, 0xf6, 0xee, 0xfe, 0x95}},
    {0xa116ff71, 0xf8bf, 0x4c8a, {0x9c, 0x98, 0x70, 0x77, 0x9a, 0x32, 0xa9, 0xc8}},
    {0x997439fe, 0xf681, 0x4a11, {0xb4, 0x16, 0xc1, 0x3a, 0x47, 0xe8, 0xba, 0x36}},
    {0x3a31ac7d, 0x28bf, 0x4e7a, {0x85, 0x24, 0x71, 0x67, 0x9d, 0x48, 0x0f, 0x38}},
    {0x735081dc, 0x5e24, 0x45da, {0xa3, 0x8f, 0xe3, 0x2c, 0xc3, 0x49, 0xa9, 0xa0}},
    {0x522cf09e, 0xbe6b, 0x4f41, {0xbe, 0x49, 0xf9, 0x22, 0x6d, 0x47, 0x1b, 0x4a}},
    {0xa166c300, 0xfad0, 0x4d11, {0x9e, 0x67, 0xe4, 0x33, 0x16, 0x2f, 0xf4, 0x9e}},
    {0x1527540d, 0x42c7, 0x47a6, {0xa4, 0x08, 0x66, 0x8f, 0x79, 0xa9, 0x0d, 0xfb}},
    {0xfd04e6e3, 0xfe0c, 0x4c3c, {0xab, 0x19, 0xa0, 0x76, 0x01, 0xa5, 0x76, 0xee}},
    {0xad016d79, 0x1e4c, 0x4c0d, {0x9c, 0x29, 0x83, 0x33, 0x8c, 0x87, 0xc1, 0x62}},
    {0x397dafe4, 0xb6c2, 0x5bb9, {0x95, 0x1d, 0xf5, 0x70, 0x7d, 0xe8, 0xb7, 0xbc}},
    {0x52bb3002, 0x919b, 0x4d6b, {0x9b, 0x78, 0x8d, 0xd6, 0x6f, 0xf4, 0xb9, 0x3b}},
    {0xf7b7a86e, 0x6416, 0x49e5, {0x8d, 0xdf, 0xaf, 0xe9, 0x49, 0xe2, 0x05, 0x62}},
    {0x8253353e, 0xb517, 0x48bc, {0xb1, 0xe8, 0x4b, 0x35, 0x61, 0xa2, 0xe1, 0x81}},
    {0x94ea2b94, 0xe9cc, 0x49e0, {0xc0, 0xff, 0xee, 0x64, 0xca, 0x8f, 0x5b, 0x90}},
    {0, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}},
    {0xaf86e2e0, 0xb12d, 0x4c6a, {0x9c, 0x5a, 0xd7, 0xaa, 0x65, 0x10, 0x1e, 0x90}},
};
static const u16 metadata_name[] = L"Windows.Foundation.Metadata.ApiInformation";
static const u16 core_name[] = L"Windows.ApplicationModel.Core.CoreApplication";
static const u16 capabilities_name[] = L"Windows.UI.Composition.CompositionCapabilities";
static const u16 compositor_name[] = L"Windows.UI.Composition.Compositor";
static const u16 session_name[] = L"Windows.System.RemoteDesktop.InteractiveSession";
static const u16 network_name[] = L"Windows.Networking.Connectivity.NetworkInformation";
static const u16 ui_name[] = L"Windows.UI.ViewManagement.UISettings";
static const u16 prefs_name[] = L"Windows.System.UserProfile.GlobalizationPreferences";
static const u16 app_data_name[] = L"Windows.Storage.ApplicationData";
static const u16 property_name[] = L"Windows.Foundation.PropertyValue";
static const u16 limited_name[] = L"Windows.ApplicationModel.LimitedAccessFeatures";
static const u16 stage_name[] = L"Windows.Management.Deployment.StagePackageOptions";
static const u16 uri_name[] = L"Windows.Foundation.Uri";
static const u16 analytics_name[] = L"Windows.System.Profile.AnalyticsInfo";
static const u16 class_name[] = L"Windows.Management.Deployment.PackageManager";
static const u16 policy_name[] = L"Windows.Security.EnterpriseData.ProtectionPolicyManager";
typedef struct Object Object;
struct Object {
    void *const *table;
    u32 refs, kind;
    Object *snapshot;
    Match *item;
};
typedef struct { Object base; void *id; } StringObject;
u32 __stdcall WindowsDuplicateString(void *, void **);
u32 __stdcall WindowsDeleteString(void *);
static void *const *methods(u32 kind);
static u32 __stdcall release(Object *o);
static u32 __stdcall retain(Object *o);
static u32 __stdcall query(Object *o, const void *which, void **out);
static u32 __stdcall interfaces(Object *o, u32 *count, Guid **out);
static u32 __stdcall classname(Object *o, void **out);
static u32 __stdcall trust(Object *o, u32 *out);
#include "property_value.h"
static u32 make(u32 kind, Object *snapshot, Match *item, void **out);
#include "app_settings.h"
#include "app_folders.h"
u32 wxe_network_state(u32 values[4], u16 *name);
#include "view_settings.h"
typedef struct { Object base; u32 thread; } Compositor;
typedef struct { Object base; uintptr_t hwnd; int top; Object *root; struct Visual *plate; } DesktopTarget;
#ifdef _WIN64
u32 wxe_bind_target(uintptr_t, int, void *, int);
#include "visual.h"
#include "composition_device.h"
#include "composition_surface.h"
static void unlink_surface(CompositionBrush *);
#endif
static void free_matches(Match *head) {
    while (head) {
        Match *next = head->next;
        free(head);
        head = next;
    }
}
static u32 __stdcall retain(Object *o) { return __atomic_add_fetch(&o->refs, 1, __ATOMIC_RELAXED); }
static u32 __stdcall release(Object *o) {
    u32 refs = __atomic_sub_fetch(&o->refs, 1, __ATOMIC_ACQ_REL);
    if (!refs) {
        if (o->kind == UI_SETTINGS) {
            view_expire((ViewSettings *)o);
            ui_disconnect(o, 0, 0);
        }
#ifdef _WIN64
        if (o->kind == CONTAINER || o->kind == SPRITE) visual_cleanup((Visual *)o);
        if (o->kind == SURFACE_BRUSH) unlink_surface((CompositionBrush *)o);
        if (o->kind == MASK_BRUSH) {
            unlink_input(&((CompositionBrush *)o)->mask);
            unlink_input(&((CompositionBrush *)o)->source);
        }
        if (o->kind == DRAWING_SURFACE) drawing_cleanup((DrawingSurface *)o);
        if (o->kind == GRAPHICS_DEVICE) drop_renderer((GraphicsDevice *)o);
        if (o->kind == DESKTOP_TARGET) {
            DesktopTarget *target = (DesktopTarget *)o;
            set_backdrop(target, NULL);
            detach_root(target);
            wxe_bind_target(target->hwnd, target->top, target, 0);
        }
#endif
        if (o->kind == APP_DATA)
            RegCloseKey(((Settings *)o)->key);
        if (o->kind == BOXED_VALUE)
            clear_box(o);
        if (o->kind == FEATURE_RESULT || o->kind == STRING_VIEW)
            WindowsDeleteString(((StringObject *)o)->id);
        if (o->kind == SEQUENCE)
            free_matches(o->item);
        if (o->snapshot)
            release(o->snapshot);
        free(o);
    }
    return refs;
}
static u32 make(u32 kind, Object *snapshot, Match *item, void **out) {
    if (!out)
        return POINTER;
    *out = NULL;
    Object *o = malloc(kind == UI_SETTINGS ? sizeof(ViewSettings) :
                       kind == COMPOSITOR ? sizeof(Compositor) : sizeof *o);
    if (!o)
        return NOMEM;
    if (snapshot)
        retain(snapshot);
    *o = (Object){methods(kind), 1, kind, snapshot, item};
    if (kind == UI_SETTINGS) ((ViewSettings *)o)->weak = NULL;
    if (kind == COMPOSITOR) ((Compositor *)o)->thread = GetCurrentThreadId();
    *out = o;
    return 0;
}
static int same_guid(const void *p, u32 kind) {
    const u8 *bytes = p, *expected = (const u8 *)&iid[kind];
    for (unsigned j = 0; j < sizeof(Guid); j++)
        if (bytes[j] != expected[j])
            return 0;
    return 1;
}
static int supports(u32 kind, const void *which) {
    // These stateless factories have atomic reference counts. Objects
    // created through them have independent threading contracts.
    if ((kind == LIMITED || kind == PROPERTY_STATICS || kind == APP_STATICS || kind == PREFS || kind == STRING_VIEW ||
         kind == UI_FACTORY || kind == UI_SETTINGS || kind == NETWORK_INFO || kind == NETWORK_PROFILE || kind == CONNECTION_COST ||
         kind == INTERACTIVE_SESSION || kind == COMPOSITOR_FACTORY || kind == COMPOSITOR ||
         kind == COLOR_BRUSH || kind == CORE_APP || kind == CORE_PROPERTIES || kind == API_INFO) &&
        same_guid(which, AGILE))
        return 1;
    if ((kind == LOCAL_VALUES || kind == CORE_PROPERTIES) && same_guid(which, VALUE_MAP)) return 1;
    return same_guid(which, UNKNOWN) || same_guid(which, INSPECTABLE) || same_guid(which, kind);
}
static u32 __stdcall query(Object *o, const void *which, void **out) {
    if (!out || !which)
        return POINTER;
    *out = NULL;
    // Secondary interfaces share IUnknown with the owning object.
    if ((o->kind == APP_DATA2 || o->kind == STORAGE_ITEM || o->kind == UI_COLORS ||
         o->kind == UI_SCALING || o->kind == UI_EFFECTS || o->kind == SYSTEM_BACKDROP || o->kind == UI_SOURCE || o->kind == BASE_BRUSH ||
         o->kind == SURFACE_LINK || o->kind == DRAWING_INTEROP ||
         o->kind == COMPOSITOR2 || o->kind == COMP_INTEROP || o->kind == GRAPHICS_INTEROP ||
         o->kind == DESKTOP_INTEROP || o->kind == COMPOSITION_TARGET || o->kind == VISUAL ||
         o->kind == SPRITE_CONTAINER || o->kind == VISUAL2 || o->kind == COMPOSITION_OBJECT) && !same_guid(which, o->kind))
        return query(o->snapshot, which, out);
    if (o->kind == UI_WEAK && !(same_guid(which, UNKNOWN) || same_guid(which, UI_WEAK)))
        return NO_INTERFACE;
    if ((o->kind == CONTAINER || o->kind == SPRITE || o->kind == COLOR_BRUSH || o->kind == MASK_BRUSH ||
         o->kind == SURFACE_BRUSH || o->kind == DRAWING_SURFACE || o->kind == GRAPHICS_DEVICE || o->kind == DEVICE_REPLACED || o->kind == DESKTOP_TARGET) &&
        same_guid(which, COMPOSITION_OBJECT))
        return make(COMPOSITION_OBJECT, o, NULL, out);
    if ((o->kind == CONTAINER || o->kind == SPRITE) && same_guid(which, VISUAL2))
        return make(VISUAL2, o, NULL, out);
    if ((o->kind == CONTAINER || o->kind == SPRITE) && same_guid(which, VISUAL))
        return make(VISUAL, o, NULL, out);
    if (o->kind == SPRITE && same_guid(which, CONTAINER))
        return make(SPRITE_CONTAINER, o, NULL, out);
    if (o->kind == COMPOSITOR && same_guid(which, COMPOSITOR2))
        return make(COMPOSITOR2, o, NULL, out);
    if (o->kind == COMPOSITOR && same_guid(which, COMP_INTEROP))
        return make(COMP_INTEROP, o, NULL, out);
    if (o->kind == DRAWING_SURFACE && same_guid(which, SURFACE_LINK))
        return make(SURFACE_LINK, o, NULL, out);
    if (o->kind == DRAWING_SURFACE && same_guid(which, DRAWING_INTEROP))
        return make(DRAWING_INTEROP, o, NULL, out);
    if (o->kind == GRAPHICS_DEVICE && same_guid(which, GRAPHICS_INTEROP))
        return make(GRAPHICS_INTEROP, o, NULL, out);
    if (o->kind == COMPOSITOR && same_guid(which, DESKTOP_INTEROP))
        return make(DESKTOP_INTEROP, o, NULL, out);
#ifdef _WIN64
    if (o->kind == DESKTOP_TARGET && same_guid(which, SYSTEM_BACKDROP))
        return make(SYSTEM_BACKDROP, o, NULL, out);
    if (o->kind == UI_SETTINGS && same_guid(which, UI_EFFECTS))
        return make(UI_EFFECTS, o, NULL, out);
#endif
    if (o->kind == DESKTOP_TARGET && same_guid(which, COMPOSITION_TARGET))
        return make(COMPOSITION_TARGET, o, NULL, out);
    if ((o->kind == COLOR_BRUSH || o->kind == MASK_BRUSH || o->kind == SURFACE_BRUSH) && same_guid(which, BASE_BRUSH))
        return make(BASE_BRUSH, o, NULL, out);
    if (o->kind == UI_SETTINGS && same_guid(which, UI_SOURCE))
        return make(UI_SOURCE, o, NULL, out);
    if (o->kind == UI_SETTINGS && same_guid(which, UI_SCALING))
        return make(UI_SCALING, o, NULL, out);
    if (o->kind == UI_SETTINGS && same_guid(which, UI_COLORS))
        return make(UI_COLORS, o, NULL, out);
    if (o->kind == APP_DATA && same_guid(which, APP_DATA2))
        return make(APP_DATA2, o, NULL, out);
    if (o->kind == STORAGE_FOLDER && same_guid(which, STORAGE_ITEM))
        return make(STORAGE_ITEM, o, NULL, out);
    if (o->kind == BOXED_VALUE && (*out = boxed_as((Box *)o, which))) {
        retain(o);
        return 0;
    }
    if (!supports(o->kind, which))
        return NO_INTERFACE;
    retain(o);
    *out = o;
    return 0;
}
static u32 __stdcall interfaces(Object *o, u32 *count, Guid **out) {
    if (!count || !out)
        return POINTER;
    *count = 0;
    *out = CoTaskMemAlloc(sizeof(Guid));
    if (!*out)
        return NOMEM;
    **out = iid[o->kind];
    *count = 1;
    return 0;
}
static u32 __stdcall classname(Object *o, void **out) {
    if (!out)
        return POINTER;
    if (o->kind == VISUAL || o->kind == VISUAL2 || o->kind == SPRITE_CONTAINER ||
        o->kind == SURFACE_LINK || o->kind == BASE_BRUSH || o->kind == COMPOSITOR2 || o->kind == COMPOSITION_OBJECT) o = o->snapshot;
    const u16 *s = o->kind == SPRITE ? L"Windows.UI.Composition.SpriteVisual"
                   : o->kind == CONTAINER ? L"Windows.UI.Composition.ContainerVisual"
                   : o->kind == VISUAL_LIST ? L"Windows.UI.Composition.VisualCollection"
                   : o->kind == PACKAGE    ? L"Windows.ApplicationModel.Package"
                   : (o->kind >= UI_FACTORY && o->kind <= UI_SCALING) || o->kind == UI_EFFECTS ? ui_name
                   : o->kind == DESKTOP_TARGET || o->kind == COMPOSITION_TARGET || o->kind == SYSTEM_BACKDROP ? L"Windows.UI.Composition.Desktop.DesktopWindowTarget"
                   : o->kind == COMPOSITION_STATICS || o->kind == COMPOSITION_CAPS ? capabilities_name
                   : o->kind == COMPOSITOR_FACTORY || o->kind == COMPOSITOR ? compositor_name
                   : o->kind == SURFACE_BRUSH ? L"Windows.UI.Composition.CompositionSurfaceBrush"
                   : o->kind == MASK_BRUSH ? L"Windows.UI.Composition.CompositionMaskBrush"
                   : o->kind == COLOR_BRUSH ? L"Windows.UI.Composition.CompositionColorBrush"
                   : o->kind == INTERACTIVE_SESSION ? session_name
                   : o->kind == NETWORK_INFO ? network_name
                   : o->kind == NETWORK_PROFILE ? L"Windows.Networking.Connectivity.ConnectionProfile"
                   : o->kind == CONNECTION_COST ? L"Windows.Networking.Connectivity.ConnectionCost"
                   : o->kind == PREFS ? prefs_name
                   : o->kind == IDENTITY ? L"Windows.ApplicationModel.PackageId"
                   : o->kind == APP_STATICS || o->kind == APP_DATA || o->kind == APP_DATA2 ? app_data_name
                   : o->kind == STORAGE_FOLDER || o->kind == STORAGE_ITEM ? L"Windows.Storage.StorageFolder"
                   : o->kind == LOCAL_SETTINGS ? L"Windows.Storage.ApplicationDataContainer"
                   : o->kind == DRAWING_SURFACE ? L"Windows.UI.Composition.CompositionDrawingSurface"
                   : o->kind == GRAPHICS_DEVICE ? L"Windows.UI.Composition.CompositionGraphicsDevice"
                   : o->kind == DEVICE_REPLACED ? L"Windows.UI.Composition.RenderingDeviceReplacedEventArgs"
                   : o->kind == API_INFO ? metadata_name
                   : o->kind == CORE_APP ? core_name
                   : o->kind == LOCAL_VALUES || o->kind == CORE_PROPERTIES ? L"Windows.Foundation.Collections.PropertySet"
                   : o->kind == PROPERTY_STATICS || o->kind == BOXED_VALUE ? property_name
                   : o->kind == LIMITED ? limited_name
                   : o->kind == FEATURE_RESULT ? L"Windows.ApplicationModel.LimitedAccessFeatureRequestResult"
                   : o->kind == STAGE_FACTORY || o->kind == STAGE_OPTIONS ? stage_name
                   : o->kind == URI_FACTORY || o->kind == URI ? uri_name
                   : o->kind == ANALYTICS ? analytics_name
                   : o->kind == VERSION_INFO ? L"Windows.System.Profile.AnalyticsVersionInfo"
                   : o->kind == POLICY_STATICS2 ? policy_name
                   : o->kind <= MANAGER  ? class_name
                                         : L"";
    u32 n = 0;
    while (s[n])
        n++;
    return WindowsCreateString(s, n, out);
}
static u32 __stdcall trust(Object *o, u32 *out) {
    (void)o;
    if (!out)
        return POINTER;
    *out = 0;
    return 0;
}
#include "stage_options.h"
u32 wxe_package_activation(const u16 *name, u32 length, const void *which, void **out) {
#ifdef _WIN64
    if (length == sizeof metadata_name / 2 - 1) {
        for (u32 j = 0; j < length; j++)
            if (name[j] != metadata_name[j]) return UNREGISTERED;
        if (!which || !supports(API_INFO, which)) return NO_INTERFACE;
        return make(API_INFO, NULL, NULL, out);
    }
    if (length == sizeof core_name / 2 - 1) {
        for (u32 j = 0; j < length; j++)
            if (name[j] != core_name[j]) return UNREGISTERED;
        if (!which || !supports(CORE_APP, which)) return NO_INTERFACE;
        return make(CORE_APP, NULL, NULL, out);
    }
    if (length == sizeof capabilities_name / 2 - 1) {
        // LimitedAccessFeatures has the same length and follows below.
        u32 same = 0;
        while (same < length && name[same] == capabilities_name[same]) ++same;
        if (same == length && which && !supports(COMPOSITION_STATICS, which)) return NO_INTERFACE;
        if (same == length) return make(which ? COMPOSITION_STATICS : COMPOSITION_CAPS, NULL, NULL, out);
    }
    if (length == sizeof compositor_name / 2 - 1) {
        for (u32 j = 0; j < length; j++)
            if (name[j] != compositor_name[j]) return UNREGISTERED;
        if (which && !supports(COMPOSITOR_FACTORY, which)) return NO_INTERFACE;
        return make(which ? COMPOSITOR_FACTORY : COMPOSITOR, NULL, NULL, out);
    }
#endif
    if (length == sizeof session_name / 2 - 1) {
        for (u32 j = 0; j < length; j++)
            if (name[j] != session_name[j]) return UNREGISTERED;
        if (!which || !supports(INTERACTIVE_SESSION, which)) return NO_INTERFACE;
        return make(INTERACTIVE_SESSION, NULL, NULL, out);
    }
    if (length == sizeof network_name / 2 - 1) {
        for (u32 j = 0; j < length; j++)
            if (name[j] != network_name[j]) return UNREGISTERED;
        if (!which || !supports(NETWORK_INFO, which)) return NO_INTERFACE;
        return make(NETWORK_INFO, NULL, NULL, out);
    }
    if (length == sizeof prefs_name / 2 - 1) {
        for (u32 j = 0; j < length; j++)
            if (name[j] != prefs_name[j]) return UNREGISTERED;
        if (!which || !supports(PREFS, which)) return NO_INTERFACE;
        return make(PREFS, NULL, NULL, out);
    }
    if (length == sizeof app_data_name / 2 - 1) {
        for (u32 j = 0; j < length; j++)
            if (name[j] != app_data_name[j]) return UNREGISTERED;
        if (!which || !supports(APP_STATICS, which)) return NO_INTERFACE;
        return make(APP_STATICS, NULL, NULL, out);
    }
    if (length == sizeof property_name / 2 - 1) {
        for (u32 j = 0; j < length; j++)
            if (name[j] != property_name[j]) return UNREGISTERED;
        if (!which || !supports(PROPERTY_STATICS, which)) return NO_INTERFACE;
        return make(PROPERTY_STATICS, NULL, NULL, out);
    }
    if (length == sizeof limited_name / 2 - 1) {
        for (u32 j = 0; j < length; j++)
            if (name[j] != limited_name[j]) return UNREGISTERED;
        if (!which || !supports(LIMITED, which)) return NO_INTERFACE;
        return make(LIMITED, NULL, NULL, out);
    }
    if (length == sizeof stage_name / 2 - 1) {
        for (u32 j = 0; j < length; j++)
            if (name[j] != stage_name[j]) return UNREGISTERED;
        if (!which) return create_stage(NULL, out);
        if (!supports(STAGE_FACTORY, which)) return NO_INTERFACE;
        return make(STAGE_FACTORY, NULL, NULL, out);
    }
    if (length == sizeof uri_name / 2 - 1) {
        for (u32 j = 0; j < length; j++)
            if (name[j] != uri_name[j]) return UNREGISTERED;
        if (!which || !supports(URI_FACTORY, which)) return NO_INTERFACE;
        return make(URI_FACTORY, NULL, NULL, out);
    }
    // UISettings and AnalyticsInfo are both 36 UTF-16 code units.
    if (length == sizeof ui_name / 2 - 1) {
        u32 j = 0;
        while (j < length && name[j] == ui_name[j]) j++;
        if (j == length) {
            if (which && !supports(UI_FACTORY, which)) return NO_INTERFACE;
            return make(which ? UI_FACTORY : UI_SETTINGS, NULL, NULL, out);
        }
    }
    if (length == sizeof analytics_name / 2 - 1) {
        for (u32 j = 0; j < length; j++)
            if (name[j] != analytics_name[j])
                return UNREGISTERED;
        if (!which || !supports(ANALYTICS, which))
            return NO_INTERFACE;
        return make(ANALYTICS, NULL, NULL, out);
    }
    if (length == sizeof policy_name / 2 - 1) {
        for (u32 j = 0; j < length; j++)
            if (name[j] != policy_name[j])
                return UNREGISTERED;
        if (!which || !supports(POLICY_STATICS2, which))
            return NO_INTERFACE;
        return make(POLICY_STATICS2, NULL, NULL, out);
    }
    if (length != sizeof class_name / 2 - 1)
        return UNREGISTERED;
    for (u32 j = 0; j < length; j++)
        if (name[j] != class_name[j])
            return UNREGISTERED;
    if (which && !supports(FACTORY, which))
        return NO_INTERFACE;
    return make(which ? FACTORY : MANAGER, NULL, NULL, out);
}
static u32 __stdcall activate(Object *factory, void **out) {
    if (factory->kind == COMPOSITOR_FACTORY) return make(COMPOSITOR, NULL, NULL, out);
    if (factory->kind == COMPOSITION_STATICS) return make(COMPOSITION_CAPS, NULL, NULL, out);
    return make(factory->kind == UI_FACTORY ? UI_SETTINGS : MANAGER, NULL, NULL, out);
}
static u32 find(void *user, void *filter, int full, void **out) {
    if (!out)
        return POINTER;
    *out = NULL;
    u32 n;
    WindowsGetStringRawBuffer(user, &n);
    if (n)
        return DENIED;
    Search s = {0};
    if (filter) {
        const u16 *name = WindowsGetStringRawBuffer(filter, &n);
        if (full) {
            if (!matches(&s, name, n))
                return BAD_ARG;
            s.full = name;
            s.split = n;
        } else {
            if (n > 64 || !(s.split = family_split(name)) || n != s.split + 14)
                return BAD_ARG;
            s.family = name;
        }
    }
    int err = wxe_user_subkeys(repository, collect, &s);
    if (err && err != 2) {
        free_matches(s.head);
        return 0x80070000u | (err & 0xffff);
    }
    if (full && !s.head)
        return 0;
    void *snapshot;
    u32 hr = make(SEQUENCE, NULL, s.head, &snapshot);
    if (hr) {
        free_matches(s.head);
        return hr;
    }
    if (!full) {
        *out = snapshot;
        return 0;
    }
    hr = make(PACKAGE, snapshot, s.head, out);
    release(snapshot);
    return hr;
}
static u32 __stdcall all(Object *o, void **out) {
    (void)o;
    return find(NULL, NULL, 0, out);
}
static u32 __stdcall by_user(Object *o, void *user, void **out) {
    (void)o;
    return find(user, NULL, 0, out);
}
static u32 __stdcall by_family(Object *o, void *family, void **out) {
    (void)o;
    return family ? find(NULL, family, 0, out) : BAD_ARG;
}
static u32 __stdcall by_user_family(Object *o, void *user, void *family, void **out) {
    (void)o;
    return family ? find(user, family, 0, out) : BAD_ARG;
}
static u32 __stdcall by_name(Object *o, void *name, void **out) {
    (void)o;
    return name ? find(NULL, name, 1, out) : BAD_ARG;
}
static u32 __stdcall by_user_name(Object *o, void *user, void *name, void **out) {
    (void)o;
    return name ? find(user, name, 1, out) : BAD_ARG;
}
static u32 __stdcall first(Object *o, void **out) { return make(ITERATOR, o, o->item, out); }
static u32 __stdcall current(Object *o, void **out) {
    if (!out)
        return POINTER;
    *out = NULL;
    return o->item ? make(PACKAGE, o->snapshot, o->item, out) : BOUNDS;
}
static u32 __stdcall has_current(Object *o, u8 *out) {
    if (!out)
        return POINTER;
    *out = o->item != NULL;
    return 0;
}
static u32 __stdcall advance(Object *o, u8 *out) {
    if (!out)
        return POINTER;
    if (o->item)
        o->item = o->item->next;
    return has_current(o, out);
}
static u32 __stdcall many(Object *o, u32 cap, void **items, u32 *done) {
    if (!done || (cap && !items))
        return POINTER;
    *done = 0;
    while (o->item && *done < cap) {
        u32 hr = current(o, &items[*done]);
        if (hr)
            return hr;
        o->item = o->item->next;
        (*done)++;
    }
    return 0;
}
static u32 __stdcall identity(Object *o, void **out) { return make(IDENTITY, o->snapshot, o->item, out); }
static u32 __stdcall id_name(Object *o, void **out) {
    return WindowsCreateString(o->item->name, o->item->split, out);
}
static u32 __stdcall id_full(Object *o, void **out) {
    return WindowsCreateString(o->item->name, o->item->length - 1, out);
}
static u32 __stdcall id_publisher(Object *o, void **out) {
    return WindowsCreateString(o->item->name + o->item->length - 14, 13, out);
}
static u32 __stdcall id_family(Object *o, void **out) {
    Match *m = o->item;
    u16 family[65];
    __builtin_memcpy(family, m->name, 2 * m->split);
    __builtin_memcpy(family + m->split, m->name + m->length - 15, 30);
    return WindowsCreateString(family, m->split + 14, out);
}
static u32 __stdcall id_version(Object *o, u16 *out) {
    if (!out)
        return POINTER;
    const u16 *s = o->item->name + o->item->split + 1;
    for (u32 j = 0; j < 4; j++) {
        u32 v = 0;
        while (*s >= '0' && *s <= '9')
            v = v * 10 + *s++ - '0';
        out[j] = v;
        s++;
    }
    return 0;
}
static const u16 *field(Match *m, u32 index) {
    const u16 *p = m->name;
    while (index)
        if (*p++ == '_')
            --index;
    return p;
}
static u32 __stdcall id_arch(Object *o, u32 *out) {
    if (!out)
        return POINTER;
    const u16 *p = field(o->item, 2);
    u32 n = field(o->item, 3) - p - 1;
    *out = n == 3 && equal_part(p, L"X86", 3)       ? 0
           : n == 3 && equal_part(p, L"ARM", 3)     ? 5
           : n == 3 && equal_part(p, L"X64", 3)     ? 9
           : n == 7 && equal_part(p, L"NEUTRAL", 7) ? 11
           : n == 5 && equal_part(p, L"ARM64", 5)   ? 12
                                                    : 0xffff;
    return 0;
}
static u32 __stdcall id_resource(Object *o, void **out) {
    const u16 *p = field(o->item, 3);
    return WindowsCreateString(p, field(o->item, 4) - p - 1, out);
}
// Keep the exact PE32 callee stack cleanup for unsupported methods.
static u32 __stdcall unavailable(Object *o, void **out) {
    (void)o;
    if (out)
        *out = NULL;
    return NOT_IMPL;
}
static u32 __stdcall unknown_flag(Object *o, u8 *out) {
    (void)o;
    if (out)
        *out = 0;
    return NOT_IMPL;
}
static u32 __stdcall unsupported3(Object *o, void *a, void **out) {
    (void)a;
    return unavailable(o, out);
}
static u32 __stdcall unsupported4(Object *o, void *a, void *b, void **out) {
    (void)b;
    return unsupported3(o, a, out);
}
static u32 __stdcall unsupported5(Object *o, void *a, void *b, u32 c, void **out) {
    (void)c;
    return unsupported4(o, a, b, out);
}
static u32 __stdcall set_state(Object *o, void *name, u32 state) {
    (void)o;
    (void)name;
    (void)state;
    return NOT_IMPL;
}
// WXE hosts no Windows Information Protection provider. Device status is
// available, but WXE cannot make policy decisions for enterprise content.
// Keep all signatures ABI-correct for PE32, including the 64-bit time/token.
static u32 __stdcall protection_enabled(Object *o, u8 *out) {
    (void)o;
    if (!out)
        return POINTER;
    *out = 0;
    return 0;
}
static u32 __stdcall revoked_since(Object *o, void *identity, int64_t since, u8 *out) {
    (void)o; (void)identity; (void)since; (void)out;
    return NOT_IMPL;
}
static u32 __stdcall policy_access(Object *o, void *source, void *target, u32 *out) {
    (void)o; (void)source; (void)target; (void)out;
    return NOT_IMPL;
}
static u32 __stdcall policy_query(Object *o, void *identity, void *out) {
    (void)o; (void)identity; (void)out;
    return NOT_IMPL;
}
static u32 __stdcall remove_changed(Object *o, int64_t token) {
    (void)o; (void)token;
    return NOT_IMPL;
}
// Use the same Windows desktop compatibility profile as GetVersionExW.
// DeviceFamilyVersion packs major, minor, build and revision into a
// decimal string. WXE has no separate update revision.
extern int __stdcall GetVersionExW(u32 *);
#ifdef _WIN64
// Keep the native profile consistent with AnalyticsInfo. The three
// outputs are optional and the WXE desktop has no separate UAP revision.
void WIN(RtlGetDeviceFamilyInfoEnum, 12)
RtlGetDeviceFamilyInfoEnum(uint64_t *version, u32 *family, u32 *form) {
    if (family) *family = 3; // DEVICEFAMILYINFOENUM_DESKTOP
    if (form) *form = 3;     // DEVICEFAMILYDEVICEFORM_DESKTOP
    if (version) {
        u32 profile[69];
        profile[0] = sizeof profile;
        *version = GetVersionExW(profile)
            ? (uint64_t)(u16)profile[1] << 48 | (uint64_t)(u16)profile[2] << 32 |
              (uint64_t)(u16)profile[3] << 16
            : 0;
    }
}
#endif
static u32 __stdcall version_info(Object *o, void **out) {
    (void)o;
    if (!out) return POINTER;
    return make(VERSION_INFO, NULL, NULL, out);
}
static u32 __stdcall device_form(Object *o, void **out) {
    (void)o;
    return WindowsCreateString(L"Desktop", 7, out);
}
static u32 __stdcall device_family(Object *o, void **out) {
    (void)o;
    return WindowsCreateString(L"Windows.Desktop", 15, out);
}
static u32 __stdcall family_version(Object *o, void **out) {
    (void)o;
    if (!out) return POINTER;
    *out = NULL;
    u32 profile[69];
    profile[0] = sizeof profile;
    if (!GetVersionExW(profile)) return 0x80004005;
    // Convert by 16-bit limbs so PE32 needs no 64-bit division helper.
    u16 digits[20];
    u32 start = 19;
    digits[start] = '0';
    for (unsigned part = 1; part <= 4; ++part) {
        u32 carry = part == 4 ? 0 : profile[part] & 65535;
        for (u32 i = 20; i > start;) {
            --i;
            carry += (u32)(digits[i] - '0') << 16;
            digits[i] = '0' + carry % 10;
            carry /= 10;
        }
        while (carry) {
            digits[--start] = '0' + carry % 10;
            carry /= 10;
        }
    }
    return WindowsCreateString(digits + start, 20 - start, out);
}
#include "file_uri.h"
// WXE has no catalog of limited-access features. Preserve the requested
// ID for the caller, but never inspect or store tokens or attestations.
static u32 __stdcall request_feature(Object *o, void *id, void *token, void *attestation, void **out) {
    (void)o; (void)token; (void)attestation;
    if (!out) return POINTER;
    *out = NULL;
    if (!id) return BAD_ARG;
    StringObject *r = malloc(sizeof *r);
    if (!r) return NOMEM;
    r->base = (Object){methods(FEATURE_RESULT), 1, FEATURE_RESULT, NULL, NULL};
    u32 hr = WindowsDuplicateString(id, &r->id);
    if (hr) { free(r); return hr; }
    *out = r;
    return 0;
}
static u32 __stdcall feature_id(StringObject *r, void **out) {
    return out ? WindowsDuplicateString(r->id, out) : POINTER;
}
static u32 __stdcall feature_status(StringObject *r, u32 *out) {
    (void)r;
    if (!out) return POINTER;
    *out = 3; // LimitedAccessFeatureStatus.Unknown
    return 0;
}
static u32 __stdcall feature_removal(StringObject *r, void **out) {
    (void)r;
    if (!out) return POINTER;
    *out = NULL;
    return 0;
}
#include "globalization.h"
#include "network_profile.h"
#ifdef _WIN64
#include "composition.h"
#include "surface_brush.h"
#endif
static u32 __stdcall session_remote(Object *o, unsigned char *out) {
    (void)o;
    if (!out) return POINTER;
    *out = GetSystemMetrics(0x1000) != 0; // SM_REMOTESESSION
    return 0;
}
#ifdef _WIN64
#include "core_application.h"
#include "api_information.h"
#endif
static void *const *methods(u32 kind) {
#define INSPECT query, retain, release, interfaces, classname, trust
    static void *const factory[] = {INSPECT, activate};
    static void *const manager[] = {INSPECT,        unsupported5, unsupported5, unsupported3, unsupported4,
                                    unsupported5,   all,          by_user,      unsupported4, unsupported5,
                                    unsupported3,   set_state,    by_name,      unsupported4, by_family,
                                    by_user_family, by_user_name};
    static void *const sequence[] = {INSPECT, first};
    static void *const iterator[] = {INSPECT, current, has_current, advance, many};
    static void *const package[] = {INSPECT, identity, unavailable, unknown_flag, unavailable};
    static void *const id[] = {INSPECT,     id_name,      id_version, id_arch,  id_resource,
                               unavailable, id_publisher, id_full,    id_family};
    static void *const policy[] = {INSPECT, revoked_since, policy_access, unsupported4,
                                   policy_query, policy_query, policy_query, policy_query,
                                   remove_changed, protection_enabled};
    static void *const analytics[] = {INSPECT, version_info, device_form};
    static void *const version[] = {INSPECT, device_family, family_version};
    static void *const uri_factory[] = {INSPECT, create_uri, unsupported4};
    static void *const uri[] = {INSPECT, uri_absolute, uri_absolute, uri_empty, uri_extension,
                                uri_fragment, uri_host, uri_empty, uri_path, uri_query, unavailable,
                                uri_raw, uri_scheme, uri_empty, uri_port, uri_suspicious,
                                uri_equal, unsupported3};
    static void *const stage_factory[] = {INSPECT, create_stage};
    static void *const stage[] = {
        INSPECT, unavailable, stage_null, stage_set_null, unavailable, unavailable, unavailable,
        stage_null, stage_set_null, stage_stub, stage_set_stub, stage_dev, stage_set_dev,
        stage_force, stage_set_force, stage_all, stage_set_all, stage_required, stage_set_required,
        stage_inplace, stage_set_inplace, stage_unsigned, stage_set_unsigned
    };
    static void *const limited[] = {INSPECT, request_feature};
    static void *const result[] = {INSPECT, feature_id, feature_status, feature_removal};
#define ARRAYS(f) f, f, f, f, f, f, f, f, f, f, f, f, f, f, f, f, f, f, f
    static void *const property_statics[] = {
        INSPECT, box_empty, box_byte, box_short, box_ushort, box_int, box_uint, box_long, box_ulong,
        box_float, box_double, box_char, box_bool, box_string, unsupported3, box_guid, box_date,
        box_span, box_point, box_size, box_rect, ARRAYS(box_array)};
    static void *const boxed[] = {
        INSPECT, box_type, box_numeric, unbox_byte, unbox_short, unbox_ushort, unbox_int, unbox_uint,
        unbox_long, unbox_ulong, unbox_float, unbox_double, unbox_char, unbox_bool, unbox_string,
        unbox_guid, unbox_date, unbox_span, unbox_point, unbox_size, unbox_rect, ARRAYS(unbox_array)};
#undef ARRAYS
    static void *const app_statics[] = {INSPECT, app_current};
    static void *const app_data[] = {
        INSPECT, local_zero, unsupported4, unavailable, unsupported3, local_settings, unavailable,
        local_folder, unavailable, temp_folder, unsupported3, remove_changed, settings_unsupported, unsupported_quota};
    static void *const data2[] = {INSPECT, cache_folder};
    static void *const folder[] = {INSPECT, unsupported3, unsupported4, unsupported3, unsupported4,
                                   unsupported3, unsupported3, unsupported3, unavailable, unavailable, unavailable};
    static void *const item[] = {INSPECT, unsupported3, unsupported4, unavailable, unsupported3, unavailable,
                                 item_name, item_path, item_attributes, item_date, item_type};
    static void *const local[] = {INSPECT, settings_name, local_zero, settings_values,
                                  unavailable, unsupported4, unsupported_delete};
    static void *const values[] = {INSPECT, settings_lookup, settings_count, settings_has, unavailable,
                                   settings_insert, settings_remove, settings_unsupported};
    static void *const prefs[] = {INSPECT, pref_calendar, pref_clock, pref_currency,
                                  pref_languages, pref_region, pref_week};
    static void *const view[] = {INSPECT, pref_at, pref_size, pref_index, pref_many};
    static void *const ui[] = {INSPECT, ui_hand, ui_cursor, ui_scroll, ui_arrow, ui_thumb,
                               ui_unsupported, ui_unsupported, ui_unsupported, ui_unsupported,
                               ui_unsupported, ui_unsupported, ui_unsupported, ui_element};
    static void *const colors[] = {INSPECT, ui_color, ui_subscribe, ui_unsubscribe};
    static void *const scaling[] = {INSPECT, ui_text_scale, ui_subscribe, ui_unsubscribe};
    static void *const source[] = {query, retain, release, view_get_weak};
    static void *const weak[] = {query, retain, release, view_resolve};
    static void *const session[] = {INSPECT, session_remote};
    static void *const network[] = {INSPECT, unavailable, network_preferred, unavailable, unavailable,
                                    unsupported3, network_sort, ui_subscribe, ui_unsubscribe};
    static void *const profile[] = {INSPECT, network_label, network_level, unavailable, network_cost,
                                    unavailable, unavailable, network_usage, network_roaming, unavailable};
    static void *const cost[] = {INSPECT, cost_type, cost_flag, cost_flag, cost_flag};
#ifdef _WIN64
    static void *const comp2[] = {INSPECT, unavailable, unavailable, unavailable, unavailable,
                                  unavailable, unavailable, unavailable, create_mask_brush, unavailable,
                                  unavailable, unavailable, unavailable, unsupported3};
    static void *const mask[] = {INSPECT, get_mask, put_mask, get_source, put_source};
    static void *const metadata[] = {INSPECT, meta_type, meta_method, meta_arity, meta_event, meta_prop,
                                     meta_read, meta_write, meta_enum, meta_major, meta_version};
    static void *const core[] = {INSPECT, core_id, core_unsupported, core_unsupported,
        core_unsupported, core_unsupported, core_properties, unavailable, core_unsupported, core_unsupported};
    static void *const properties[] = {INSPECT, core_lookup, core_size, core_has, unavailable,
                                       core_insert, core_remove, core_clear};
    static void *const comp_interop[] = {query, retain, release, unsupported3, unsupported3, graphics_create};
    static void *const drawing[] = {INSPECT, drawing_alpha, drawing_format, drawing_size};
    static void *const drawing_interop[] = {query, retain, release, drawing_begin, drawing_end,
                                            drawing_resize, core_unsupported, core_unsupported, core_unsupported};
    static void *const graphics[] = {INSPECT, graphics_surface, graphics_subscribe, graphics_unsubscribe};
    static void *const graphics_interop[] = {query, retain, release, graphics_get, graphics_set};
    // ICompositor v1, in WinRT metadata order.
    static void *const compositor[] = {INSPECT, unavailable, empty_brush, color_brush, create_container,
        no_bezier, unsupported3, unsupported4, unavailable, unsupported3, unavailable, no_insets,
        unavailable, unavailable, unavailable, unavailable, unsupported3, create_sprite, empty_surface_brush,
        surface_brush, unavailable, unavailable, unavailable, unavailable, unsupported3};
    static void *const texture[] = {INSPECT, get_interpolation, put_interpolation, get_horizontal,
        put_horizontal, get_stretch, put_stretch, get_surface, put_surface, get_vertical, put_vertical};
    static void *const brush[] = {INSPECT, get_brush_color, set_brush_color};
    static void *const interop[] = {query, retain, release, create_target, ensure_thread};
    static void *const desktop_target[] = {INSPECT, target_top};
    static void *const system_backdrop[] = {INSPECT, target_backdrop, put_target_backdrop};
    static void *const effects[] = {INSPECT, ui_effects, ui_subscribe, ui_unsubscribe};
    static void *const capability_statics[] = {INSPECT, capabilities_view};
    static void *const capabilities[] = {INSPECT, ui_effects, ui_effects, ui_subscribe, ui_unsubscribe};
    static void *const composition_target[] = {INSPECT, target_root, set_target_root};
    static void *const base_brush[] = {INSPECT};
    static void *const container[] = {INSPECT, visual_children};
    static void *const sprite[] = {INSPECT, sprite_brush, set_sprite_brush};
    static void *const children[] = {INSPECT, visual_count, visual_above, visual_bottom, visual_top,
                                     visual_below, remove_visual, clear_visuals};
#define UNSUPPORTED_PAIR unsupported_visual, unsupported_visual
    static void *const visual[] = {INSPECT,
        UNSUPPORTED_PAIR, UNSUPPORTED_PAIR, UNSUPPORTED_PAIR, UNSUPPORTED_PAIR,
        UNSUPPORTED_PAIR, UNSUPPORTED_PAIR, get_visible, put_visible, get_offset, put_offset,
        get_opacity, put_opacity, UNSUPPORTED_PAIR, visual_parent, UNSUPPORTED_PAIR,
        UNSUPPORTED_PAIR, UNSUPPORTED_PAIR, UNSUPPORTED_PAIR, get_size, put_size, UNSUPPORTED_PAIR};
    static void *const composition_object[] = {INSPECT, composition_owner, unavailable, unavailable,
                                                unsupported_visual, unsupported_visual};
    static void *const visual2[] = {INSPECT, UNSUPPORTED_PAIR, get_relative_offset, put_relative_offset,
                                    get_relative_size, put_relative_size};
#undef UNSUPPORTED_PAIR
#endif
    static void *const *const tables[] = {factory, manager, sequence, iterator, package, id, policy,
                                         analytics, version, uri_factory, uri, stage_factory, stage,
                                         limited, result, property_statics, boxed, app_statics, app_data, local, values,
                                         values, data2, folder, item, prefs, view, factory, ui, colors, scaling, source, weak, network, profile, session, cost,
#ifdef _WIN64
                                         factory, compositor, brush, base_brush, interop, desktop_target, composition_target,
                                         container, sprite, container, visual, children, visual2, composition_object, core, properties,
                                         comp_interop, graphics, graphics_interop, metadata, base_brush, comp2, mask,
                                         drawing, base_brush, drawing_interop, texture, system_backdrop, effects,
                                         capability_statics, capabilities,
#endif
                                         };
#undef INSPECT
    return tables[kind];
}
