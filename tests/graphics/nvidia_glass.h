// SPDX-License-Identifier: MIT
// Optional shared-host exercise of the exact standalone SM120 program.
// Never used by the anyOS driver or by the native capability probe.
#include <stdlib.h>

static int lens(CUfunction fn, CUstream stream, CUdeviceptr buf, unsigned w, unsigned h) {
    const unsigned n = w * h;
    uint32_t *pixels = calloc(4*n+2, sizeof(uint32_t));
    if (!pixels) return 0;
    uint32_t *scene = pixels, *frost = scene+n, *dst = frost+n, *first = dst+n+2;
    CUdeviceptr soft = buf+n*4, outbuf = soft+n*4, target = outbuf+4;
    int pass = 0;
    for (unsigned i = 0; i < n; i++) {
        unsigned x = i%w;
        scene[i] = 0xff000000u | ((i/w + x) % 17 < 8 ? 184u : 24u) | (x*255/w)<<16 | (x < 12 ? 255u : 32u)<<8;
        frost[i] = 0xff002060u | (x*255/w)<<16;
        if (w == 32) {
            scene[i] = i < 512 ? 0xff202020u : 0xffddddddu;
            frost[i] = 0xff202020u;
        }
    }
    CHECK(cuMemcpyHtoD(buf, pixels, n*8));
    for (unsigned k = 0; k < (w == 32 ? 1u : 5u); k++) {
        float surface[] = { w, h, w == 32 ? 12 : 20, k == 1 };
        float light[] = { w == 32 ? 16 : k == 2 ? w : 0, w == 32 ? 16 : 0, k != 4, k == 3 };
        float material[] = { w == 32 ? 0.6f : 0.2f, 0, 0, 0 };
        memset(dst, 0, (n+2)*4);
        dst[0] = dst[n+1] = 0x51abcd38;
        CHECK(cuMemcpyHtoD(outbuf, dst, (n+2)*4));
        CHECK(cuStreamSynchronize(NULL));
        void *args[] = { &buf, &soft, &target, &w, &h, surface, light, material };
        CHECK(cuLaunchKernel(fn, (n+127)/128, 1, 1, 128, 1, 1, 0, stream, args, NULL));
        CHECK(cuStreamSynchronize(stream));
        CHECK(cuMemcpyDtoH(dst, outbuf, (n+2)*4));
        if (dst[0] != 0x51abcd38 || dst[n+1] != 0x51abcd38) goto out;
        unsigned delta = 0;
        for (unsigned i = 0; i < n; i++) {
            if (dst[i+1] >> 24 != 255) goto out;
            for (unsigned j = 0; j < 24; j += 8)
                delta += abs((int)(first[i]>>j & 255) - (int)(dst[i+1]>>j & 255)) > 2;
        }
        if (k == 0) memcpy(first, dst+1, 4*n);
        if (w == 32) {
            int m = first[528]&255, a = first[16]&255, b = first[1008]&255;
            printf("probe centre=%d upper=%d lower=%d\n", m,a,b);
            if (m < 120 || m > 180 || b <= a+45) goto out;
        } else if (k) {
            printf("%ux%u %s: %u changed channels\n", w,h,
                   (const char *[]){ "", "dark", "pointer", "motion", "lens" }[k], delta);
            unsigned middle = w*(h/2)+w/2;
            if (delta <= 30 || (k == 4 && first[middle] != dst[middle+1])) goto out;
        }
    }
    pass = 1;
out:
    free(pixels);
    return pass;
}
