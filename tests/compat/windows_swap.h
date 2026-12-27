// SPDX-License-Identifier: MIT
// Read the destination through GDI, independently of the D3D texture.
static int present_swap(unsigned driver, uintptr_t hwnd) {
    typedef struct {
        unsigned w,h,n,d,format,scan,scale,samples,quality,usage,count;
        uintptr_t window;
        unsigned windowed,effect,flags;
    } Desc;
    uintptr_t (*dc)(uintptr_t) = GetProcAddress(LoadLibraryA("user32.dll"),"GetDC");
    unsigned (*pixel)(uintptr_t,int,int) = GetProcAddress(LoadLibraryA("gdi32.dll"),"GetPixel");
    unsigned (*create)(void *,unsigned,uintptr_t,unsigned,const unsigned *,unsigned,unsigned,
                       Desc *,D2Object **,D2Object **,unsigned *,D2Object **) =
        GetProcAddress(LoadLibraryA("d3d11.dll"),"D3D11CreateDeviceAndSwapChain");
    Desc desc;
    for (unsigned i=0; i<sizeof(desc); ++i) ((volatile unsigned char *)&desc)[i]=0;
    desc.w=129; desc.h=81; desc.format=87; desc.samples=1; desc.usage=0x20;
    desc.count=1; desc.window=hwnd; desc.windowed=1;
    D2Object *s=NULL,*d=NULL,*c=NULL,*tex=NULL,*view=NULL;
    if (!create || !dc || !pixel || create(NULL,driver,0,0x20,NULL,0,7,&desc,&s,&d,NULL,&c) ||
        !s || !d || !c) return 142;
    static const unsigned tex_id[] = {0x6f15aaf2,0x4e89d208,0x9548b49a,0x9c4fd335};
    if (D2_FN(s,9,unsigned,unsigned,const void *,D2Object **)(s,0,tex_id,&tex) ||
        !tex || D2_FN(d,9,unsigned,D2Object *,void *,D2Object **)(d,tex,NULL,&view) || !view)
        return 143;
    const float color[] = {1,0,0,1};
    D2_FN(c,50,void,D2Object *,const float *)(c,view,color);
    if (D2_FN(s,8,unsigned,unsigned,unsigned)(s,0,1)) return 144;
    unsigned frames = 99;
    if (D2_FN(s,17,unsigned,unsigned *)(s,&frames) || frames) return 145;
    if (D2_FN(s,8,unsigned,unsigned,unsigned)(s,0,0)) return 146;
    if (D2_FN(s,17,unsigned,unsigned *)(s,&frames) || frames!=1 ||
        pixel(dc(hwnd),4,4)!=255 || pixel(dc(hwnd),173,93)!=255) return 147;
    D2_DROP(tex);
    unsigned (*resize)(D2Object *,unsigned,unsigned,unsigned,unsigned,unsigned) =
        D2_FN(s,13,unsigned,unsigned,unsigned,unsigned,unsigned,unsigned);
    if (resize(s,0,64,32,0,0)!=0x887a0001) return 148;
    D2_DROP(view);
    // The copy models take up to sixteen buffers, and buffer 0 is the one to draw into.
    if (resize(s,2,64,32,28,2) || D2_FN(s,12,unsigned,Desc *)(s,&desc) || desc.count!=2 ||
        D2_FN(s,9,unsigned,unsigned,const void *,D2Object **)(s,1,tex_id,&tex) != 0x887a0001 || tex ||
        resize(s,17,64,32,28,0) != 0x887a0001) return 166;
    if (resize(s,1,64,32,28,0) || resize(s,0,64,32,0,0) || D2_FN(s,12,unsigned,Desc *)(s,&desc) ||
        desc.w!=64 || desc.h!=32 || desc.format!=28) return 149;
    // The replacement buffer must still target the original device and DC.
    // TEST leaves the previously displayed red frame and frame count intact.
    static const unsigned device_id[] = {0xdb6f6ddb,0x4e88ac77,0x9d815382,0x40f1bbf9};
    D2Object *owner = NULL;
    if (D2_FN(s,7,unsigned,const void *,D2Object **)(s,device_id,&owner) || owner != d)
        return 151;
    D2_DROP(owner);
    if (D2_FN(s,9,unsigned,unsigned,const void *,D2Object **)(s,0,tex_id,&tex) ||
        !tex || D2_FN(d,9,unsigned,D2Object *,void *,D2Object **)(d,tex,NULL,&view) || !view)
        return 152;
    const float blue[] = {0,0,1,1};
    D2_FN(c,50,void,D2Object *,const float *)(c,view,blue);
    if (D2_FN(s,8,unsigned,unsigned,unsigned)(s,0,1) ||
        D2_FN(s,17,unsigned,unsigned *)(s,&frames) || frames != 1 ||
        pixel(dc(hwnd),173,93) != 255) return 153;
    if (D2_FN(s,8,unsigned,unsigned,unsigned)(s,0,0) ||
        D2_FN(s,17,unsigned,unsigned *)(s,&frames) || frames != 2 ||
        pixel(dc(hwnd),4,4) != 0xff0000 || pixel(dc(hwnd),173,93) != 0xff0000)
        return 154;
    // A chain that copies its buffer waits for the screen as well: ten frames
    // take at least nine periods of 60 Hz.
    unsigned long long (*ticks)(void) = GetProcAddress(LoadLibraryA("kernel32.dll"),"GetTickCount64");
    const unsigned long long begin = ticks();
    for (unsigned i = 0; i < 10; ++i)
        if (D2_FN(s,8,unsigned,unsigned,unsigned)(s,1,0)) return 164;
    if (ticks() - begin < 120 || D2_FN(s,8,unsigned,unsigned,unsigned)(s,5,0) != 0x887a0001) return 165;
    D2_DROP(view);
    D2_DROP(tex);
    // Present preserves the encoded RGB bytes. No second sRGB conversion.
    if (resize(s,0,64,32,29,0) ||
        D2_FN(s,9,unsigned,unsigned,const void *,D2Object **)(s,0,tex_id,&tex) ||
        !tex || D2_FN(d,9,unsigned,D2Object *,void *,D2Object **)(d,tex,NULL,&view) || !view)
        return 162;
    const float mid[] = {.5f, .003f, .25f, .5f};
    D2_FN(c,50,void,D2Object *,const float *)(c,view,mid);
    if (D2_FN(s,8,unsigned,unsigned,unsigned)(s,0,0) ||
        pixel(dc(hwnd),4,4) != 0x890abc || pixel(dc(hwnd),173,93) != 0x890abc)
        return 163;
    D2_DROP(view);
    D2_DROP(tex);
    // A caller can pass the IDXGIDevice tear-off to IDXGIFactory. The
    // sequential shader-input surface retains its contents after Present.
    static const unsigned dxgi[] = {0x54ec77fa,0x44e61377,0xfd88328c,0x4cc8445f};
    static const unsigned factory[] = {0x7b7166ec,0x44ae21c7,0xaec91ab2,0x69e31a32};
    D2Object *f, *dx, *shader;
    if (D2_QUERY(d, dxgi, &dx) ||
        D2_FN(s,6,unsigned,const void *,D2Object **)(s,factory,&f)) return 155;
    D2_DROP(s);
    desc.effect=1; desc.usage=0x30; desc.format=88;
    if (D2_FN(f,10,unsigned,D2Object *,Desc *,D2Object **)(f,dx,&desc,&s)) return 156;
    D2_DROP(dx); D2_DROP(f);
    if (D2_FN(s,7,unsigned,const void *,D2Object **)(s,device_id,&owner) || owner != d ||
        D2_FN(s,9,unsigned,unsigned,const void *,D2Object **)(s,0,tex_id,&tex) ||
        D2_FN(d,7,unsigned,D2Object *,void *,D2Object **)(d,tex,NULL,&shader) ||
        D2_FN(d,9,unsigned,D2Object *,void *,D2Object **)(d,tex,NULL,&view))
        return 157;
    const float opaque_red[] = {1,0,0,0}; // BGRX ignores the alpha component.
    D2_FN(c,50,void,D2Object *,const float *)(c,view,opaque_red);
    if (D2_FN(s,8,unsigned,unsigned,unsigned)(s,0,0) ||
        D2_FN(s,8,unsigned,unsigned,unsigned)(s,0,0) ||
        pixel(dc(hwnd),173,93)!=255) return 158;
    D2_DROP(owner); D2_DROP(view); D2_DROP(shader); D2_DROP(tex);
    D2_DROP(c); D2_DROP(d); D2_DROP(s);
    return 38;
}

static unsigned present_worker(void *arg) {
    return present_swap(5, (uintptr_t)arg);
}

int test_swap(unsigned driver) {
    static const uintptr_t wc[10] = {80,(uintptr_t)window_proc,0,0,0,0,0,0,(uintptr_t)L"WXE64Swap",0};
    uint16_t atom = RegisterClassExW(wc);
    uintptr_t hwnd = CreateWindowExW(0,atom,L"Direct3D 11",0x90000000,0,0,256,160,0,0,0,NULL);
    if (!atom || !hwnd) return 141;
    int result = present_swap(driver, hwnd);
    if (result != 38) return result;
    if (driver == 5) {
        // The owner waits without pumping its queue. A separate render
        // thread must still be able to target the registered child HWND.
        uintptr_t child = CreateWindowExW(0,atom,L"Render",0x50000000,0,0,224,128,hwnd,0,0,NULL);
        if (!child) return 159;
        uintptr_t worker = CreateThread(NULL,0,present_worker,(void *)child,0,NULL);
        unsigned status = 0;
        if (!worker || WaitForSingleObject(worker,5000) ||
            !GetExitCodeThread(worker,&status) || !CloseHandle(worker)) return 160;
        if (status != 38) return status;
        if (!DestroyWindow(child)) return 161;
    }
    return DestroyWindow(hwnd) ? 38 : 150;
}
