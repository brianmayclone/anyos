// SPDX-License-Identifier: MIT
// 32-bit window services and image functions that WPF depends on. The exit
// code names the failed part. Interface methods are __stdcall here: each
// must remove exactly its own arguments, also when it only refuses.
typedef unsigned U;
typedef unsigned short W;
typedef unsigned char B;
#define API __declspec(dllimport) __stdcall
API U LoadLibraryA(const char *);
API void *GetProcAddress(U, const char *);
API U CreateWindowExA(U, const char *, const char *, U, int, int, int, int, U, U, U, void *);
API int DestroyWindow(U);
API __declspec(noreturn) void ExitProcess(U);

static U esp(void) { U v; __asm__ volatile("movl %%esp, %0" : "=r"(v)); return v; }
#define CHECK(code, condition) do { if (!(condition)) ExitProcess(code); } while (0)
#define FN(dll, name, type, ...) type (__stdcall *name)(__VA_ARGS__) = GetProcAddress(LoadLibraryA(dll), #name); CHECK(2, name)
#define SLOT(object, slot, ...) ((U (__stdcall *)(void *, ##__VA_ARGS__))(*(void ***)(object))[slot])

static const U bgra[] = {0x6fddc324,0x4bfe4e03,0x773d85b1,0x0fc98d76};
static const U pbgra[] = {0x6fddc324,0x4bfe4e03,0x773d85b1,0x10c98d76};
static const U pixels[] = {0xff000000,0xff0000ff,0xff00ff00,0xffffffff};
static const U png_decoder[] = {0x389ea17b,0x4cde5078,0xc125efb6,0x51c77551};
static const U unknown_format[] = {1,2,3,4};

static void images(void) {
    FN("windowscodecs.dll", WICCreateImagingFactory_Proxy, U, U, void **);
    FN("windowscodecs.dll", IWICImagingFactory_CreateBitmapFromMemory_Proxy, U,
       void *, U, U, const void *, U, U, const void *, void **);
    FN("windowscodecs.dll", IWICBitmapSource_GetSize_Proxy, U, void *, U *, U *);
    FN("windowscodecs.dll", IWICBitmapSource_CopyPixels_Proxy, U, void *, const int *, U, U, void *);
    FN("windowscodecs.dll", IWICImagingFactory_CreateComponentInfo_Proxy, U, void *, const void *, void **);
    FN("windowscodecs.dll", IWICPixelFormatInfo_GetBitsPerPixel_Proxy, U, void *, U *);
    FN("windowscodecs.dll", IWICPixelFormatInfo_GetChannelCount_Proxy, U, void *, U *);
    FN("windowscodecs.dll", IWICPixelFormatInfo_GetChannelMask_Proxy, U, void *, U, U, B *, U *);
    FN("windowscodecs.dll", WICConvertBitmapSource, U, const void *, void *, void **);
    U before = esp(), width = 0, height = 0, out[4] = {0}, bits = 0, count = 0, used = 0;
    void *factory = 0, *bitmap = 0, *info = 0, *converted = 0;
    B mask[4] = {0};
    CHECK(10, !WICCreateImagingFactory_Proxy(0x236, &factory) && factory);
    CHECK(11, !IWICImagingFactory_CreateBitmapFromMemory_Proxy(factory, 2, 2, bgra, 8, 16, pixels, &bitmap) &&
              !IWICBitmapSource_GetSize_Proxy(bitmap, &width, &height) && width == 2 && height == 2 &&
              !IWICBitmapSource_CopyPixels_Proxy(bitmap, 0, 8, 16, out) && out[1] == pixels[1] && out[3] == pixels[3]);
    CHECK(12, !WICConvertBitmapSource(pbgra, bitmap, &converted) && converted &&
              !SLOT(converted, 7, const int *, U, U, void *)(converted, 0, 8, 16, out) && out[2] == pixels[2]);
    CHECK(13, !IWICImagingFactory_CreateComponentInfo_Proxy(factory, pbgra, &info) &&
              !IWICPixelFormatInfo_GetBitsPerPixel_Proxy(info, &bits) && bits == 32 &&
              !IWICPixelFormatInfo_GetChannelCount_Proxy(info, &count) && count == 4 &&
              !IWICPixelFormatInfo_GetChannelMask_Proxy(info, 3, 4, mask, &used) && used == 4 &&
              !mask[0] && !mask[2] && mask[3] == 255 &&
              IWICPixelFormatInfo_GetChannelMask_Proxy(info, 4, 4, mask, &used) &&
              !SLOT(info, 2)(info));
    // The decoder describes itself; its length includes the terminator.
    W type[16];
    CHECK(14, !IWICImagingFactory_CreateComponentInfo_Proxy(factory, png_decoder, &info) &&
              !SLOT(info, 16, U, W *, U *)(info, 0, 0, &used) && used == 10 &&
              SLOT(info, 16, U, W *, U *)(info, 9, type, &used) &&
              !SLOT(info, 16, U, W *, U *)(info, 16, type, &used) && type[0] == 'i' && type[8] == 'g' && !type[9] &&
              !SLOT(info, 2)(info));
    CHECK(15, IWICImagingFactory_CreateComponentInfo_Proxy(factory, unknown_format, &info) == 0x88982f50 && !info);
    CHECK(16, esp() == before);
    // Refusals of the factory with 6, 5, 4, 7 and 3 words.
    CHECK(17, (int)SLOT(factory, 3, U, U, U, U, U)(factory, 0, 0, 0, 0, 0) < 0 && esp() == before);
    CHECK(18, (int)SLOT(factory, 5, U, U, U, U)(factory, 0, 0, 0, 0) < 0 && esp() == before);
    CHECK(19, (int)SLOT(factory, 7, U, U, U)(factory, 0, 0, 0) < 0 && esp() == before);
    CHECK(20, (int)SLOT(factory, 19, U, U, U, U, U, U)(factory, 0, 0, 0, 0, 0, 0) < 0 && esp() == before);
    CHECK(21, (int)SLOT(factory, 24, U, U)(factory, 0, 0) < 0 && esp() == before);
    CHECK(22, !SLOT(converted, 2)(converted) && !SLOT(bitmap, 2)(bitmap));
}

static void windows(U window) {
    FN("user32.dll", TrackMouseEvent, int, U *);
    FN("user32.dll", RegisterPowerSettingNotification, U, U, const void *, U);
    FN("user32.dll", UnregisterPowerSettingNotification, int, U);
    FN("user32.dll", AdjustWindowRectExForDpi, int, int *, U, int, U, U);
    FN("user32.dll", InSendMessage, int, void);
    FN("uxtheme.dll", IsThemeActive, int, void);
    FN("uxtheme.dll", OpenThemeData, U, U, const W *);
    FN("dwmapi.dll", DwmIsCompositionEnabled, U, int *);
    FN("uiautomationcore.dll", UiaClientsAreListening, int, void);
    FN("shell32.dll", ExtractIconExW, U, const W *, int, U *, U *, U);
    static const U monitor_power[] = {0x02731015,0x46264510,0xa9ab1d85,0x477c1a57};
    U before = esp(), track[4] = {16, 2, window, 0}, token;
    int on = -1, rect[4] = {0, 0, 100, 100};
    CHECK(30, TrackMouseEvent(track));
    track[0] = 12;
    CHECK(31, !TrackMouseEvent(track));
    CHECK(32, (token = RegisterPowerSettingNotification(window, monitor_power, 0)) &&
              UnregisterPowerSettingNotification(token) && !UnregisterPowerSettingNotification(token));
    CHECK(33, AdjustWindowRectExForDpi(rect, 0xcf0000, 0, 0, 96) && rect[1] < 0 && rect[3] >= 100 &&
              !AdjustWindowRectExForDpi(rect, 0xcf0000, 0, 0, 0));
    CHECK(34, !InSendMessage() && !IsThemeActive() && !OpenThemeData(window, L"Button"));
    CHECK(35, !DwmIsCompositionEnabled(&on) && (on == 0 || on == 1));
    CHECK(36, !UiaClientsAreListening());
    CHECK(37, ExtractIconExW(L"C:\\missing\\program.exe", 0, 0, 0, 1) == 0xffffffff);
    CHECK(38, esp() == before);
}

static void drag_and_drop(void) {
    FN("ole32.dll", OleInitialize, U, void *);
    FN("ole32.dll", RevokeDragDrop, U, U);
    CHECK(40, (int)OleInitialize(0) >= 0 && RevokeDragDrop(0) == 0x80040102); // DRAGDROP_E_INVALIDHWND
}

__declspec(noreturn) void __stdcall mainCRTStartup(void) {
    U window = CreateWindowExA(0, "STATIC", "ui32", 0xcf0000, 0, 0, 200, 100, 0, 0, 0, 0);
    CHECK(1, window);
    images();
    windows(window);
    drag_and_drop();
    CHECK(3, DestroyWindow(window));
    ExitProcess(0);
}
