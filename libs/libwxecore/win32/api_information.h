// SPDX-License-Identifier: MIT
// Win64 metadata for WXE's implemented WinRT projections. Never infer type
// availability from the emulated OS version, a package name or a DLL prefix.
#pragma once
enum { META_METHOD = 1, META_EVENT = 2, META_READ = 4, META_WRITE = 8, META_ENUM = 16 };
typedef struct { const u16 *type, *member; u8 flags, arity; } MetaMember;
#define METHOD(t,n,a) {t,L##n,META_METHOD,a}
#define READ(t,n) {t,L##n,META_READ,0}
#define WRITE(t,n) {t,L##n,META_WRITE,0}
#define EVENT(t,n) {t,L##n,META_EVENT,0}
#define ENUM(t,n) {t,L##n,META_ENUM,0}
static const MetaMember api_members[] = {
    METHOD(metadata_name,"IsTypePresent",1), METHOD(metadata_name,"IsMethodPresent",2),
    METHOD(metadata_name,"IsMethodPresent",3), METHOD(metadata_name,"IsEventPresent",2),
    METHOD(metadata_name,"IsPropertyPresent",2), METHOD(metadata_name,"IsReadOnlyPropertyPresent",2),
    METHOD(metadata_name,"IsWriteablePropertyPresent",2), METHOD(metadata_name,"IsEnumNamedValuePresent",2),
    METHOD(metadata_name,"IsApiContractPresent",2), METHOD(metadata_name,"IsApiContractPresent",3),
    READ(core_name,"Id"), READ(core_name,"Properties"),
    METHOD(capabilities_name,"GetForCurrentView",0), METHOD(capabilities_name,"AreEffectsSupported",0),
    METHOD(capabilities_name,"AreEffectsFast",0), EVENT(capabilities_name,"Changed"),
    METHOD(compositor_name,"CreateContainerVisual",0), METHOD(compositor_name,"CreateSpriteVisual",0),
    METHOD(compositor_name,"CreateColorBrush",0), METHOD(compositor_name,"CreateColorBrush",1),
    METHOD(L"Windows.UI.Composition.CompositionGraphicsDevice","CreateDrawingSurface",3),
    READ(L"Windows.UI.Composition.CompositionDrawingSurface","AlphaMode"),
    READ(L"Windows.UI.Composition.CompositionDrawingSurface","PixelFormat"),
    READ(L"Windows.UI.Composition.CompositionDrawingSurface","Size"),
    EVENT(L"Windows.UI.Composition.CompositionGraphicsDevice","RenderingDeviceReplaced"),
    READ(L"Windows.UI.Composition.CompositionObject","Compositor"),
    METHOD(compositor_name,"CreateSurfaceBrush",0), METHOD(compositor_name,"CreateSurfaceBrush",1),
    WRITE(L"Windows.UI.Composition.CompositionSurfaceBrush","Surface"),
    WRITE(L"Windows.UI.Composition.CompositionSurfaceBrush","Stretch"),
    WRITE(L"Windows.UI.Composition.CompositionSurfaceBrush","HorizontalAlignmentRatio"),
    WRITE(L"Windows.UI.Composition.CompositionSurfaceBrush","VerticalAlignmentRatio"),
    WRITE(L"Windows.UI.Composition.CompositionSurfaceBrush","BitmapInterpolationMode"),
    METHOD(compositor_name,"CreateMaskBrush",0),
    WRITE(L"Windows.UI.Composition.CompositionMaskBrush","Mask"),
    WRITE(L"Windows.UI.Composition.CompositionMaskBrush","Source"),
    READ(L"Windows.UI.Composition.ContainerVisual","Children"),
    WRITE(L"Windows.UI.Composition.SpriteVisual","Brush"),
    WRITE(L"Windows.UI.Composition.CompositionColorBrush","Color"),
    WRITE(L"Windows.UI.Composition.CompositionTarget","Root"),
    READ(L"Windows.UI.Composition.Desktop.DesktopWindowTarget","IsTopmost"),
    READ(L"Windows.UI.Composition.Visual","Parent"), WRITE(L"Windows.UI.Composition.Visual","Size"),
    WRITE(L"Windows.UI.Composition.Visual","Offset"), WRITE(L"Windows.UI.Composition.Visual","Opacity"),
    WRITE(L"Windows.UI.Composition.Visual","IsVisible"),
    WRITE(L"Windows.UI.Composition.Visual","RelativeOffsetAdjustment"),
    WRITE(L"Windows.UI.Composition.Visual","RelativeSizeAdjustment"),
    READ(ui_name,"TextScaleFactor"), EVENT(ui_name,"TextScaleFactorChanged"),
    READ(ui_name,"AdvancedEffectsEnabled"), EVENT(ui_name,"AdvancedEffectsEnabledChanged"),
    METHOD(ui_name,"GetColorValue",1), EVENT(ui_name,"ColorValuesChanged"),
    METHOD(ui_name,"UIElementColor",1), READ(ui_name,"HandPreference"),
    READ(ui_name,"CursorSize"), READ(ui_name,"ScrollBarSize"), READ(ui_name,"ScrollBarArrowSize"),
    READ(ui_name,"ScrollBarThumbBoxSize"),
    READ(app_data_name,"Current"), READ(app_data_name,"LocalSettings"), READ(app_data_name,"LocalCacheFolder"),
    READ(L"Windows.Storage.ApplicationDataContainer","Values"),
    READ(L"Windows.Storage.StorageFolder","Path"), READ(L"Windows.Storage.StorageFolder","Name"),
    READ(analytics_name,"VersionInfo"), READ(session_name,"IsRemote"),
    READ(prefs_name,"Languages"), READ(prefs_name,"Calendars"), READ(prefs_name,"Clocks"),
    READ(prefs_name,"Currencies"), READ(prefs_name,"HomeGeographicRegion"), READ(prefs_name,"WeekStartsOn"),
    METHOD(network_name,"GetInternetConnectionProfile",0), EVENT(network_name,"NetworkStatusChanged"),
    METHOD(limited_name,"TryUnlockFeature",3),
    METHOD(property_name,"CreateString",1), METHOD(property_name,"CreateBoolean",1),
    METHOD(property_name,"CreateInt32",1), METHOD(property_name,"CreateUInt32",1),
    METHOD(property_name,"CreateDouble",1), METHOD(property_name,"CreateEmpty",0),
    ENUM(L"Windows.UI.ViewManagement.UIColorType","Background"),
    ENUM(L"Windows.UI.ViewManagement.UIColorType","Foreground"),
    ENUM(L"Windows.UI.ViewManagement.UIColorType","Accent"),
};
#undef METHOD
#undef READ
#undef WRITE
#undef EVENT
#undef ENUM

static int meta_equal(void *value, const u16 *name) {
    u32 count;
    const u16 *text = WindowsGetStringRawBuffer(value,&count);
    for (u32 i = 0; i < count; ++i)
        if (!name[i] || name[i] != text[i]) return 0;
    return !name[count];
}
static u32 meta_find(void *type, void *name, u32 kind, u32 arity, u8 *out) {
    if (!out) return POINTER;
    *out = 0;
    if (!type || (kind && !name)) return BAD_ARG;
    for (unsigned i = 0; i < sizeof api_members / sizeof *api_members; ++i) {
        const MetaMember *m = &api_members[i];
        if (kind && (!(m->flags & kind) || (arity != UINT32_MAX && m->arity != arity) ||
                     !meta_equal(name,m->member))) continue;
        if (meta_equal(type,m->type)) { *out = 1; break; }
    }
    if (!kind && !*out) {
        static const u16 *const more[] = {uri_name, stage_name, class_name, policy_name,
            L"Windows.Foundation.Collections.PropertySet", L"Windows.UI.Composition.CompositionGraphicsDevice",
            L"Windows.ApplicationModel.Package", L"Windows.ApplicationModel.PackageId"};
        for (unsigned i = 0; i < sizeof more / sizeof *more; ++i)
            if (meta_equal(type,more[i])) { *out = 1; break; }
    }
    return 0;
}
static u32 meta_type(Object *o, void *type, u8 *out) {
    (void)o;
    return meta_find(type,NULL,0,UINT32_MAX,out);
}
static u32 meta_arity(Object *o, void *type, void *method, u32 count, u8 *out) {
    (void)o;
    return meta_find(type,method,META_METHOD,count,out);
}
#define MEMBER(fn,kind) \
    static u32 fn(Object *o, void *type, void *name, u8 *out) { \
        (void)o; return meta_find(type,name,kind,UINT32_MAX,out); \
    }
MEMBER(meta_method,META_METHOD)
MEMBER(meta_event,META_EVENT)
MEMBER(meta_prop,META_READ | META_WRITE)
MEMBER(meta_read,META_READ)
MEMBER(meta_write,META_WRITE)
MEMBER(meta_enum,META_ENUM)
#undef MEMBER

static u32 meta_version(Object *o, void *contract, u16 major, u16 minor, u8 *out) {
    (void)o;
    if (!out) return POINTER;
    *out = 0;
    if (!contract) return BAD_ARG;
    // The WXE metadata profile covers the original Foundation projection
    // and Universal API v2 composition. Members are enumerated separately.
    u16 version = meta_equal(contract,L"Windows.Foundation.FoundationContract") ? 1 :
                  meta_equal(contract,L"Windows.Foundation.UniversalApiContract") ? 2 : 0;
    *out = version && major && (major < version || (major == version && !minor));
    return 0;
}
static u32 meta_major(Object *o, void *contract, u16 major, u8 *out) {
    return meta_version(o,contract,major,0,out);
}
