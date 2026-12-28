// SPDX-License-Identifier: MIT
// Asking only for a graphics card must neither start nor use the graphics service.
// x86_64-w64-mingw32-gcc-posix -Os windows_card_query.c -o query.exe
//   query.exe only   asks for a card and nothing else. Without a card the
//                    service does not run afterwards ("ps").
//   query.exe        asks for a card, for anything that draws, and for a card
//                    again. The second question may start the service.
#include <windows.h>
#include <stdio.h>
int main(int count, char **words) {
    (void)words;
    unsigned (*query)(unsigned *, unsigned) = (void *)GetProcAddress(LoadLibraryA("user32.dll"), "WxeVenusCaps");
    if (!query) return puts("D3DCARDQUERY no function"), 1;
    unsigned caps[64] = {0};
    const unsigned only = 1u << 31;
    unsigned first = query(caps, sizeof(caps) | only);
    if (count > 1) return printf("D3DCARDQUERY card %u\n", first), 0;
    unsigned any = query(caps, sizeof(caps)), again = query(caps, sizeof(caps) | only);
    printf("D3DCARDQUERY card %u, any %u, card again %u\n", first, any, again);
    int good = any && first == again && (!first || first == any);
    puts(good ? "D3DCARDQUERY PASS" : "D3DCARDQUERY FAIL");
    return !good;
}
