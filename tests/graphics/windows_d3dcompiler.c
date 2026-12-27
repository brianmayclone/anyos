// SPDX-License-Identifier: MIT
// Compiles shaders with d3dcompiler_47.dll like a program that brings only the
// source. The exit code names the first step that failed. PE32 and PE32+.
typedef unsigned int U;
typedef unsigned short W;
#ifdef _M_IX86
typedef unsigned int Size;
#else
typedef unsigned long long Size;
#endif
#define API __declspec(dllimport)
#define CALL __stdcall
API void *CALL LoadLibraryW(const W *);
API void *CALL GetProcAddress(void *, const char *);
API void CALL ExitProcess(U);
API void *CALL CreateFileW(const W *, U, U, void *, U, U, void *);
API int CALL WriteFile(void *, const void *, U, U *, void *);
API int CALL CloseHandle(void *);
API int CALL DeleteFileW(const W *);
API U CALL GetFileVersionInfoSizeW(const W *, U *);

typedef struct Blob Blob;
struct Blob {
    struct {
        int(CALL *query)(Blob *, const void *, void **);
        U(CALL *add)(Blob *);
        U(CALL *release)(Blob *);
        void *(CALL *data)(Blob *);
        Size(CALL *size)(Blob *);
    } *v;
};
typedef struct {
    const char *name, *value;
} Macro;
typedef int(CALL *Compile)(const void *, Size, const char *, const Macro *, void *, const char *, const char *, U, U,
                           Blob **, Blob **);
typedef int(CALL *FromFile)(const W *, const Macro *, void *, const char *, const char *, U, U, Blob **, Blob **);
typedef int(CALL *Part)(const void *, Size, U, U, Blob **);

// A vertex and a pixel shader as programs for video write them: matrix, texture,
// sampler, functions, loop and a macro.
static const char source[] =
    "uniform float4x4 ViewProj;\n"
    "uniform float4 color;\n"
    "Texture2D image;\n"
    "SamplerState def_sampler { Filter = Linear; AddressU = Clamp; AddressV = Clamp; };\n"
    "struct Vert { float4 pos : POSITION; float2 uv : TEXCOORD0; };\n"
    "struct Frag { float4 pos : SV_POSITION; float2 uv : TEXCOORD0; };\n"
    "Frag VS(Vert v) { Frag f; f.pos = mul(float4(v.pos.xyz, 1.0), ViewProj); f.uv = v.uv; return f; }\n"
    "float linear_channel(float u) { return (u <= 0.04045) ? (u / 12.92) : pow(mad(u, 1.0 / 1.055, 0.055 / 1.055), 2.4); }\n"
    "float4 PS(Frag f) : SV_TARGET {\n"
    "    float4 sum = 0;\n"
    "    for (int i = 0; i < TAPS; i++) sum += image.Sample(def_sampler, f.uv + float2(i, 0) * 0.01);\n"
    "    sum.rgb = float3(linear_channel(sum.r), linear_channel(sum.g), linear_channel(sum.b));\n"
    "    return sum * color / TAPS;\n"
    "}\n";
static const Macro macros[] = {{"TAPS", "4"}, {0, 0}};

static int is_code(Blob *blob) {
    return blob && blob->v->size(blob) > 32 && *(U *)blob->v->data(blob) == 0x43425844; // "DXBC"
}

void mainCRTStartup(void) {
    // Installers ask for the version without a folder.
    if (!GetFileVersionInfoSizeW(L"d3dcompiler_47.dll", 0))
        ExitProcess(1);
    if (GetFileVersionInfoSizeW(L"no-such-library.dll", 0))
        ExitProcess(2);
    void *library = LoadLibraryW(L"d3dcompiler_47.dll");
    if (!library)
        ExitProcess(3);
    Compile compile = (Compile)GetProcAddress(library, "D3DCompile");
    FromFile from_file = (FromFile)GetProcAddress(library, "D3DCompileFromFile");
    Part part = (Part)GetProcAddress(library, "D3DGetBlobPart");
    if (!compile || !from_file || !part || !GetProcAddress(library, "D3DReflect"))
        ExitProcess(4);
    Blob *code = 0, *errors = 0;
    if (compile(source, sizeof(source) - 1, "probe", macros, 0, "VS", "vs_4_0", 0, 0, &code, &errors) < 0)
        ExitProcess(5);
    if (!is_code(code))
        ExitProcess(6);
    Blob *signature = 0; // 0: input signature
    if (part(code->v->data(code), code->v->size(code), 0, 0, &signature) < 0 || !is_code(signature))
        ExitProcess(7);
    signature->v->release(signature);
    code->v->release(code);
    code = 0;
    if (compile(source, sizeof(source) - 1, "probe", macros, 0, "PS", "ps_5_0", 0, 0, &code, &errors) < 0 ||
        !is_code(code))
        ExitProcess(8);
    code->v->release(code);
    code = 0;
    // A mistake is reported with a text, not with code.
    errors = 0;
    static const char wrong[] = "float4 PS() : SV_TARGET { return missing; }";
    if (compile(wrong, sizeof(wrong) - 1, "wrong", 0, 0, "PS", "ps_4_0", 0, 0, &code, &errors) >= 0 || code ||
        !errors || errors->v->size(errors) < 8)
        ExitProcess(9);
    errors->v->release(errors);
    static const W name[] = L"C:\\Windows\\Temp\\wxe-shader.hlsl";
    void *file = CreateFileW(name, 0x40000000, 0, 0, 2, 0, 0);
    U done = 0;
    if (file == (void *)~(Size)0 || !WriteFile(file, source, sizeof(source) - 1, &done, 0) || !CloseHandle(file))
        ExitProcess(10);
    int result = from_file(name, macros, 0, "PS", "ps_4_0", 0, 0, &code, 0);
    DeleteFileW(name);
    if (result < 0 || !is_code(code))
        ExitProcess(11);
    if (from_file(L"C:\\Windows\\Temp\\missing.hlsl", 0, 0, "PS", "ps_4_0", 0, 0, &code, 0) != (int)0x80070002)
        ExitProcess(12);
    ExitProcess(0);
}
