// SPDX-License-Identifier: MIT
// PE32: compare two vertex shaders at equal depth on a D24S8 target.
// i686-w64-mingw32-gcc -Os -static -o equal.exe windows_d3d9_equal32.c -ld3d9
#define COBJMACROS
#include <d3d9.h>
#include <stdio.h>
#include <stdint.h>
#include <stdlib.h>

#define CHECK(test) do { if (!(test)) { printf("EQUAL failed line %d\n", __LINE__); exit(__LINE__); } } while (0)
#define OK(call) CHECK(SUCCEEDED(call))
enum { SIDE = 128 };

// vs_2_0: dcl_position v0. Both programs compute oPos with the same four
// dp4 instructions. The second also performs arithmetic on the colour.
#define POSITION \
    0xfffe0200, 0x0200001f, 0x80000000, 0x900f0000, \
    0x03000009, 0xc0010000, 0x90e40000, 0xa0e40000, \
    0x03000009, 0xc0020000, 0x90e40000, 0xa0e40001, \
    0x03000009, 0xc0040000, 0x90e40000, 0xa0e40002, \
    0x03000009, 0xc0080000, 0x90e40000, 0xa0e40003
static const DWORD first[] = {POSITION, 0x02000001, 0xd00f0000, 0xa0e40004, 0xffff}; // mov oD0,c4
static const DWORD second[] = {POSITION, 0x03000002, 0xd00f0000, 0xa0e40005, 0xa0e40005, 0xffff}; // add oD0,c5,c5

static void draw(IDirect3DDevice9 *d, IDirect3DVertexShader9 *shader, D3DCMPFUNC compare) {
    static const float points[][3] = {{-.81f,-.76f,.19f}, {.77f,-.61f,.72f}, {-.12f,.86f,.42f}};
    OK(IDirect3DDevice9_SetVertexShader(d, shader));
    OK(IDirect3DDevice9_SetRenderState(d, D3DRS_ZFUNC, compare));
    OK(IDirect3DDevice9_SetRenderState(d, D3DRS_ZWRITEENABLE, compare == D3DCMP_ALWAYS));
    OK(IDirect3DDevice9_BeginScene(d));
    OK(IDirect3DDevice9_DrawPrimitiveUP(d, D3DPT_TRIANGLELIST, 1, points, sizeof points[0]));
    OK(IDirect3DDevice9_EndScene(d));
}

static unsigned inspect(IDirect3DDevice9 *d, IDirect3DSurface9 *target, IDirect3DSurface9 *copy,
                        DWORD expected, unsigned char *mask, BOOL save) {
    D3DLOCKED_RECT lock;
    OK(IDirect3DDevice9_GetRenderTargetData(d, target, copy));
    OK(IDirect3DSurface9_LockRect(copy, &lock, NULL, D3DLOCK_READONLY));
    unsigned count = 0, wrong = 0;
    for (int y = 0; y < SIDE; ++y) {
        const DWORD *row = (const DWORD *)((const BYTE *)lock.pBits + y * lock.Pitch);
        for (int x = 0; x < SIDE; ++x) {
            DWORD rgb = row[x] & 0xffffff;
            if (save) mask[y * SIDE + x] = rgb != 0;
            DWORD want = mask[y * SIDE + x] ? expected : 0;
            wrong += rgb != want;
            count += want != 0;
        }
    }
    OK(IDirect3DSurface9_UnlockRect(copy));
    if (wrong) printf("EQUAL expected %06lx, wrong %u\n", expected, wrong);
    CHECK(!wrong && count > 3000 && count < SIDE * SIDE / 2);
    return count;
}

int main(void) {
    HWND window = CreateWindowA("STATIC", "Depth", WS_POPUP | WS_VISIBLE, 0, 0, SIDE, SIDE,
                                NULL, NULL, GetModuleHandleA(NULL), NULL);
    CHECK(window);
    IDirect3D9 *api = Direct3DCreate9(D3D_SDK_VERSION);
    CHECK(api);
    D3DPRESENT_PARAMETERS pp = {.BackBufferWidth = SIDE, .BackBufferHeight = SIDE,
        .BackBufferFormat = D3DFMT_X8R8G8B8, .BackBufferCount = 1, .SwapEffect = D3DSWAPEFFECT_DISCARD,
        .hDeviceWindow = window, .Windowed = TRUE, .EnableAutoDepthStencil = TRUE,
        .AutoDepthStencilFormat = D3DFMT_D24S8};
    IDirect3DDevice9 *d;
    OK(IDirect3D9_CreateDevice(api, 0, D3DDEVTYPE_HAL, window, D3DCREATE_HARDWARE_VERTEXPROCESSING, &pp, &d));
    IDirect3DSurface9 *target, *copy;
    OK(IDirect3DDevice9_GetRenderTarget(d, 0, &target));
    OK(IDirect3DDevice9_CreateOffscreenPlainSurface(d, SIDE, SIDE, pp.BackBufferFormat, D3DPOOL_SYSTEMMEM, &copy, NULL));
    IDirect3DVertexShader9 *a, *b;
    OK(IDirect3DDevice9_CreateVertexShader(d, first, &a));
    OK(IDirect3DDevice9_CreateVertexShader(d, second, &b));
    OK(IDirect3DDevice9_SetFVF(d, D3DFVF_XYZ));
    OK(IDirect3DDevice9_SetRenderState(d, D3DRS_CULLMODE, D3DCULL_NONE));
    OK(IDirect3DDevice9_SetRenderState(d, D3DRS_ZENABLE, TRUE));
    static unsigned char mask[SIDE * SIDE];
    unsigned total = 0, last_x = 0, last_count = 0;
    for (int i = 0; i < 16; ++i) {
        float c[][4] = {{.92f,.03f,.02f,(i-8)*.013f}, {-.04f,.96f,.06f,0},
                        {.13f,.07f,.63f,.17f}, {.08f,-.03f,.04f,1}, {1,0,0,1}, {0,.5f,0,.5f}};
        OK(IDirect3DDevice9_Clear(d, 0, NULL, D3DCLEAR_TARGET | D3DCLEAR_ZBUFFER, 0, 1, 0));
        OK(IDirect3DDevice9_SetVertexShaderConstantF(d, 0, c[0], 6));
        draw(d, a, D3DCMP_ALWAYS);
        unsigned count = inspect(d, target, copy, 0xff0000, mask, TRUE);
        // The coverage centroid must move right with each translation.
        unsigned sum_x = 0;
        for (int j = 0; j < SIDE * SIDE; ++j)
            if (mask[j]) sum_x += j % SIDE;
        CHECK(!i || (uint64_t)sum_x * last_count > (uint64_t)last_x * count);
        last_x = sum_x;
        last_count = count;
        total += count;
        // Both directions must fail EQUAL, even if a different depth comparison was substituted.
        for (int sign = -1; sign <= 1; sign += 2) {
            c[2][3] = .17f + sign * .02f;
            OK(IDirect3DDevice9_SetVertexShaderConstantF(d, 2, c[2], 1));
            draw(d, b, D3DCMP_EQUAL);
            inspect(d, target, copy, 0xff0000, mask, FALSE);
        }
        c[2][3] = .17f;
        OK(IDirect3DDevice9_SetVertexShaderConstantF(d, 2, c[2], 1));
        draw(d, b, D3DCMP_EQUAL);
        inspect(d, target, copy, 0x00ff00, mask, FALSE);
    }
    IDirect3DDevice9_SetVertexShader(d, NULL);
    IDirect3DVertexShader9_Release(b);
    IDirect3DVertexShader9_Release(a);
    IDirect3DSurface9_Release(copy);
    IDirect3DSurface9_Release(target);
    IDirect3DDevice9_Release(d);
    IDirect3D9_Release(api);
    DestroyWindow(window);
    char message[80];
    snprintf(message, sizeof message, "EQUAL PASS 16 positions %u covered pixels\n", total);
    OutputDebugStringA(message);
    return 0;
}
