// SPDX-License-Identifier: MIT
// Use only in a disposable guest with no interactive PowerPoint session.
// Each client calls Quit. See the adjacent build script and #2679.
#include "windows_automation.h"

HRESULT WINAPI CoInitializeEx(void *, DWORD);
void WINAPI CoUninitialize(void);
HRESULT WINAPI CLSIDFromProgID(const WCHAR *, GUID *);
HRESULT WINAPI CoCreateInstance(REFIID, void *, DWORD, REFIID, void **);
void WINAPI OutputDebugStringA(const char *);
void WINAPI ExitProcess(UINT);

typedef struct { VARIANT *args; LONG *names; UINT count, named; } Params;
typedef struct {
    USHORT code, reserved;
    BSTR source, description, help;
    DWORD context;
    void *reserved_ptr, *deferred;
    HRESULT scode;
} Exception;
typedef struct Dispatch Dispatch;
struct Dispatch {
    const struct {
        void *unknown[2];
        ULONG (WINAPI *release)(Dispatch *);
        void *type_info[2];
        HRESULT (WINAPI *ids)(Dispatch *, REFIID, const WCHAR **, UINT, DWORD, LONG *);
        HRESULT (WINAPI *invoke)(Dispatch *, LONG, REFIID, DWORD, USHORT, Params *,
                                 VARIANT *, Exception *, UINT *);
    } *v;
};
_Static_assert(sizeof(VARIANT) == 24 && sizeof(Exception) == 64, "Win64 Automation");
enum { METHOD = 1, PROPERTY_GET = 2, VT_DISPATCH = 9 };

static void trace(const char *step, UINT value) {
    char line[64] = "ppt-open ";
    unsigned n = 9;
    while (*step && n < 52) line[n++] = *step++;
    line[n++] = ' ';
    for (unsigned i = 8; i; --i) line[n++] = "0123456789ABCDEF"[(value >> (4 * (i - 1))) & 15];
    line[n++] = '\n';
    line[n] = 0;
    OutputDebugStringA(line);
}

static int call(Dispatch *obj, const WCHAR *name, const char *step, USHORT kind,
                VARIANT *args, UINT count, Dispatch **out) {
    static const GUID nil;
    LONG id;
    HRESULT hr = obj->v->ids(obj, &nil, &name, 1, 0x400, &id);
    if (hr < 0) {
        trace("GetIDsOfNames", hr);
        return 0;
    }
    Params params = {args, NULL, count, 0};
    VARIANT result = {0};
    Exception ex = {0};
    hr = obj->v->invoke(obj, id, &nil, 0x400, kind, &params, &result, &ex, NULL);
    trace(step, hr);
    if (hr < 0) trace("scode", ex.scode);
    SysFreeString(ex.source);
    SysFreeString(ex.description);
    SysFreeString(ex.help);
    if (hr >= 0 && out && result.vt == VT_DISPATCH && result.pointer) {
        *out = result.pointer; // Transfer the reference to the caller.
        return 1;
    }
    VariantClear(&result);
    return hr >= 0 && !out;
}

static UINT probe(void) {
    static const GUID dispatch = {0x20400, 0, 0, {0xc0, 0, 0, 0, 0, 0, 0, 0x46}};
    GUID cls;
    Dispatch *app = NULL, *items = NULL, *doc = NULL;
    if (CLSIDFromProgID(L"PowerPoint.Application", &cls) < 0) return 3;
    HRESULT hr = CoCreateInstance(&cls, NULL, 4, &dispatch, (void **)&app);
    trace("CoCreateInstance", hr);
    if (hr < 0 || !app) return 4;
    UINT status = 5;
    if (call(app, L"Presentations", "Presentations", PROPERTY_GET, NULL, 0, &items)) {
        // IDispatch takes arguments in reverse order. No window, original title, read-only.
        static VARIANT args[4];
        for (int i = 0; i < 3; ++i) args[i].vt = VT_I4;
        args[2].number = -1;
        args[3].vt = VT_BSTR;
        args[3].text = SysAllocString(L"C:\\Windows\\Temp\\reopen.pptx");
        status = 6;
        if (args[3].text) {
            status = 17;
            if (call(items, L"Open", "Open", METHOD, args, 4, &doc)) {
                status = call(doc, L"Close", "Close", METHOD, NULL, 0, NULL) ? 0 : 9;
                doc->v->release(doc);
            }
            SysFreeString(args[3].text);
        }
        items->v->release(items);
    }
    if (!call(app, L"Quit", "Quit", METHOD, NULL, 0, NULL) && !status) status = 10;
    app->v->release(app);
    return status;
}

void mainCRTStartup(void) {
    HRESULT hr = CoInitializeEx(NULL, 2);
    UINT status = 2;
    if (hr >= 0) {
        status = probe();
        CoUninitialize();
    }
    ExitProcess(status);
}
