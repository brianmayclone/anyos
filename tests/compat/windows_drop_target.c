// SPDX-License-Identifier: MIT
// Disposable guest only. Record the first HDROP without opening any dropped file.
// Compare the whole proof as UTF-16LE, no BOM, one CRLF after each path.
#include <windows.h>
#include <shellapi.h>

static WCHAR paths[65536];
static const WCHAR *label = L"Drop files here";

static BOOL record(HDROP drop) {
    UINT count = DragQueryFileW(drop, 0xffffffffu, NULL, 0), used = 0;
    if (!count) return FALSE;
    for (UINT i = 0; i < count; ++i) {
        UINT length = DragQueryFileW(drop, i, NULL, 0);
        if (!length || ARRAYSIZE(paths) - used <= 2u || length >= ARRAYSIZE(paths) - used - 2u) return FALSE;
        if (DragQueryFileW(drop, i, paths + used, length + 1) != length) return FALSE;
        used += length;
        paths[used++] = L'\r';
        paths[used++] = L'\n';
    }
    paths[used] = 0;
    HANDLE file = CreateFileW(L"C:\\drop-proof.txt", GENERIC_WRITE, 0, NULL,
                              CREATE_NEW, FILE_ATTRIBUTE_NORMAL, NULL);
    if (file == INVALID_HANDLE_VALUE) return FALSE;
    DWORD size = used * sizeof(WCHAR), written = 0;
    BOOL ok = WriteFile(file, paths, size, &written, NULL);
    return CloseHandle(file) && ok && written == size;
}

static BOOL receive(HWND window, HDROP drop) {
    BOOL ok = record(drop);
    label = ok ? paths : L"Drop failed";
    InvalidateRect(window, NULL, TRUE);
    return ok;
}

#ifdef TEST_OLE
// Link with -lole32 -luuid. Only OLE is registered in this variant.
#include <ole2.h>
static HWND host;
static ULONG refs = 1;
static BOOL offered;
static FORMATETC format = {CF_HDROP, NULL, DVASPECT_CONTENT, -1, TYMED_HGLOBAL};

static ULONG STDMETHODCALLTYPE retain(IDropTarget *self) {
    (void)self;
    return ++refs;
}

static ULONG STDMETHODCALLTYPE release(IDropTarget *self) {
    (void)self;
    return --refs;
}

static HRESULT STDMETHODCALLTYPE query(IDropTarget *self, REFIID iid, void **out) {
    if (!out) return E_POINTER;
    *out = NULL;
    if (!IsEqualIID(iid, &IID_IUnknown) && !IsEqualIID(iid, &IID_IDropTarget)) return E_NOINTERFACE;
    retain(self);
    *out = self;
    return S_OK;
}

static HRESULT STDMETHODCALLTYPE over(IDropTarget *self, DWORD keys, POINTL pt, DWORD *effect) {
    (void)self, (void)keys, (void)pt;
    *effect &= offered ? DROPEFFECT_COPY : DROPEFFECT_NONE;
    return S_OK;
}

static HRESULT STDMETHODCALLTYPE enter(IDropTarget *self, IDataObject *data, DWORD keys, POINTL pt, DWORD *effect) {
    offered = data->lpVtbl->QueryGetData(data, &format) == S_OK;
    return over(self, keys, pt, effect);
}

static HRESULT STDMETHODCALLTYPE leave(IDropTarget *self) {
    (void)self;
    offered = FALSE;
    return S_OK;
}

static HRESULT STDMETHODCALLTYPE drop(IDropTarget *self, IDataObject *data, DWORD keys, POINTL pt, DWORD *effect) {
    over(self, keys, pt, effect);
    offered = FALSE;
    if (!*effect) return S_OK;
    *effect = DROPEFFECT_NONE;
    STGMEDIUM medium = {0};
    HRESULT hr = data->lpVtbl->GetData(data, &format, &medium);
    if (hr != S_OK) return hr;
    if (medium.tymed == TYMED_HGLOBAL && medium.hGlobal && receive(host, (HDROP)medium.hGlobal))
        *effect = DROPEFFECT_COPY;
    ReleaseStgMedium(&medium);
    return *effect ? S_OK : E_FAIL;
}

static IDropTargetVtbl methods = {query, retain, release, enter, over, leave, drop};
static IDropTarget target = {&methods};
#endif

static LRESULT CALLBACK proc(HWND window, UINT msg, WPARAM w, LPARAM l) {
    switch (msg) {
#ifndef TEST_OLE
    case WM_DROPFILES:
        receive(window, (HDROP)w);
        DragFinish((HDROP)w);
        return 0;
#endif
    case WM_PAINT: {
        PAINTSTRUCT paint;
        RECT rect;
        HDC dc = BeginPaint(window, &paint);
        GetClientRect(window, &rect);
        rect.left = rect.top = 16;
        DrawTextW(dc, label, -1, &rect, DT_WORDBREAK | DT_NOPREFIX);
        EndPaint(window, &paint);
        return 0;
    }
    case WM_DESTROY:
#ifdef TEST_OLE
        RevokeDragDrop(window);
#endif
        PostQuitMessage(0);
        return 0;
    }
    return DefWindowProcW(window, msg, w, l);
}

int WINAPI WinMain(HINSTANCE instance, HINSTANCE previous, LPSTR command, int show) {
    (void)previous, (void)command, (void)show;
    WNDCLASSW cls = {.lpfnWndProc = proc, .hInstance = instance, .lpszClassName = L"DropProbe",
                     .hbrBackground = (HBRUSH)(COLOR_WINDOW + 1)};
    if (!RegisterClassW(&cls)) return 1;
    HWND window = CreateWindowW(cls.lpszClassName, label, WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                                540, 140, 450, 320, NULL, NULL, instance, NULL);
    if (!window) return 2;
#ifdef TEST_OLE
    if (FAILED(OleInitialize(NULL))) return 4;
    host = window;
    if (FAILED(RegisterDragDrop(window, &target))) {
        OleUninitialize();
        return 5;
    }
    SetWindowTextW(window, L"Drop files here (OLE)");
#else
    DragAcceptFiles(window, TRUE);
#endif
    MSG msg;
    int status;
    while ((status = GetMessageW(&msg, NULL, 0, 0)) > 0) {
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
#ifdef TEST_OLE
    OleUninitialize();
#endif
    return status < 0 ? 3 : 0;
}
