// SPDX-License-Identifier: MIT
// A program asks for Windows Hello. Without a device the answer is "no", and
// nothing claims to have made a key. The exit code is the failed line. PE32+.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
typedef void *Any;
__declspec(dllimport) HRESULT WINAPI RoInitialize(int);
__declspec(dllimport) HRESULT WINAPI RoGetActivationFactory(Any, const GUID *, Any *);
__declspec(dllimport) HRESULT WINAPI RoActivateInstance(Any, Any *);
__declspec(dllimport) HRESULT WINAPI WindowsCreateString(const WCHAR *, UINT32, Any *);
static const GUID statics = {0x6aac468b, 0x0ef1, 0x4ce0, {0x82, 0x90, 0x41, 0x06, 0xda, 0x6a, 0x63, 0xb5}};
static const GUID answer = {0xcdb5efb3, 0x5788, 0x509d, {0x9b, 0xe1, 0x71, 0xcc, 0xb8, 0xa3, 0x36, 0x2a}};
static const GUID nothing = {0x12345678, 0, 0, {0}};
#define CALL(o, n, ...) (((HRESULT(WINAPI *)(Any, ...))(*(Any **)(o))[n])((o), __VA_ARGS__))

static volatile LONG told;
static HRESULT WINAPI query(Any self, const GUID *id, Any *out) { (void)id; *out = self; return S_OK; }
static ULONG WINAPI count(Any self) { (void)self; return 2; }
static HRESULT WINAPI invoke(Any self, Any operation, int status) {
    (void)self;
    CHECK(operation && status == 1);
    ++told;
    return S_OK;
}
static Any table[] = {(Any)query, (Any)count, (Any)count, (Any)invoke}, handler = table;

void start(void) {
    static const WCHAR name[] = L"Windows.Security.Credentials.KeyCredentialManager";
    Any text, factory = NULL, operation = NULL, again;
    CHECK(SUCCEEDED(RoInitialize(1)));
    CHECK(WindowsCreateString(name, sizeof name / sizeof *name - 1, &text) == S_OK);
    CHECK(RoGetActivationFactory(text, &nothing, &factory) == E_NOINTERFACE && !factory);
    CHECK(RoActivateInstance(text, &again) == E_NOTIMPL);
    CHECK(RoGetActivationFactory(text, &statics, &factory) == S_OK && factory);
    CHECK(CALL(factory, 6, &operation) == S_OK && operation);
    CHECK(CALL(operation, 0, &answer, &again) == S_OK && again);
    CHECK(CALL(operation, 6, &handler) == S_OK && told == 1);
    unsigned char supported[2] = {7, 7}; // a boolean of one byte
    CHECK(CALL(operation, 8, supported) == S_OK && supported[0] == 0 && supported[1] == 7);
    again = &handler;
    CHECK(FAILED(CALL(factory, 8, text, 0, &again)) && !again);
    again = &handler;
    CHECK(FAILED(CALL(factory, 9, text, &again)) && !again);
    ExitProcess(0);
}
