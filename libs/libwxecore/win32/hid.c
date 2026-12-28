// SPDX-License-Identifier: MIT
// hid.dll for both widths. No Windows program can open a HID device here: the
// list of devices is empty, and raw input has no report descriptors. So every
// handle is one of something else, and no preparsed data is valid. Programs
// such as Unity look for all these functions at the start.
#ifdef _M_IX86
#include "runtime.h"
typedef u32 Handle;
#else
#include "calls64.h"
typedef uintptr_t Handle;
#endif

void WIN(HidD_GetHidGuid, 4) HidD_GetHidGuid(void *guid) {
    static const u8 hid_class[16] = {0xb2, 0x55, 0x1e, 0x4d, 0x6f, 0xf1, 0xcf, 0x11,
                                     0x88, 0xcb, 0x00, 0x11, 0x11, 0x00, 0x00, 0x30};
    if (guid) __builtin_memcpy(guid, hid_class, sizeof hid_class);
}

// The driver of any other file does not know the request.
static u8 no_device(void) {
    SetLastError(1);
    return 0;
}
#define DEVICE(name, bytes, ...) u8 WIN(name, bytes) name(Handle device, ##__VA_ARGS__) { (void)device;
DEVICE(HidD_GetAttributes, 8, void *out) (void)out; return no_device(); }
DEVICE(HidD_GetPreparsedData, 8, void **out) (void)out; return no_device(); }
DEVICE(HidD_GetManufacturerString, 12, void *out, u32 size) (void)out, (void)size; return no_device(); }
DEVICE(HidD_GetProductString, 12, void *out, u32 size) (void)out, (void)size; return no_device(); }
DEVICE(HidD_GetSerialNumberString, 12, void *out, u32 size) (void)out, (void)size; return no_device(); }
DEVICE(HidD_GetFeature, 12, void *out, u32 size) (void)out, (void)size; return no_device(); }
DEVICE(HidD_SetFeature, 12, void *in, u32 size) (void)in, (void)size; return no_device(); }
DEVICE(HidD_GetInputReport, 12, void *out, u32 size) (void)out, (void)size; return no_device(); }
DEVICE(HidD_SetOutputReport, 12, void *in, u32 size) (void)in, (void)size; return no_device(); }
DEVICE(HidD_SetNumInputBuffers, 8, u32 count) (void)count; return no_device(); }
DEVICE(HidD_FlushQueue, 4) return no_device(); }
u8 WIN(HidD_FreePreparsedData, 4) HidD_FreePreparsedData(void *data) {
    (void)data;
    return no_device();
}

enum { INVALID_PREPARSED_DATA = (int)0xc0110001 };
#define PARSER(name, bytes, ...) int WIN(name, bytes) name(__VA_ARGS__) {
PARSER(HidP_GetCaps, 8, void *data, void *caps) (void)data, (void)caps; return INVALID_PREPARSED_DATA; }
PARSER(HidP_GetButtonCaps, 16, int type, void *caps, u16 *count, void *data)
    (void)type, (void)caps, (void)count, (void)data; return INVALID_PREPARSED_DATA; }
PARSER(HidP_GetValueCaps, 16, int type, void *caps, u16 *count, void *data)
    (void)type, (void)caps, (void)count, (void)data; return INVALID_PREPARSED_DATA; }
PARSER(HidP_GetData, 24, int type, void *list, u32 *count, void *data, void *report, u32 size)
    (void)type, (void)list, (void)count, (void)data, (void)report, (void)size; return INVALID_PREPARSED_DATA; }
#define USAGE(name, ...) \
    PARSER(name, 32, int type, u16 page, u16 link, __VA_ARGS__, void *data, void *report, u32 size) \
    (void)type, (void)page, (void)link, (void)usage, (void)value, (void)data, (void)report, (void)size; \
    return INVALID_PREPARSED_DATA; }
USAGE(HidP_GetUsages, u16 *usage, u32 *value)
USAGE(HidP_SetUsages, u16 *usage, u32 *value)
USAGE(HidP_GetUsageValue, u16 usage, u32 *value)
USAGE(HidP_GetScaledUsageValue, u16 usage, int *value)
USAGE(HidP_SetUsageValue, u16 usage, u32 value)
u32 WIN(HidP_MaxDataListLength, 8) HidP_MaxDataListLength(int type, void *data) {
    (void)type, (void)data;
    return 0;
}
u32 WIN(HidP_MaxUsageListLength, 12) HidP_MaxUsageListLength(int type, u16 page, void *data) {
    (void)type, (void)page, (void)data;
    return 0;
}
