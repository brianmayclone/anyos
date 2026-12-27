// SPDX-License-Identifier: MIT
// Pictures for tool bars of programs that ask the common controls for theirs.
// Each one is a few lines on a grid of 24, in the style of the anyOS symbols.
#include "control_kit.h"
#include "std_images.h"
uintptr_t __stdcall ImageList_Create(int, int, u32, int, int);
int __stdcall ImageList_ReplaceIcon(uintptr_t, int, uintptr_t);
int __stdcall ImageList_Destroy(uintptr_t);
uintptr_t __stdcall CreateBitmap(int, int, u32, u32, const void *);
uintptr_t __stdcall CreateIconIndirect(const void *);
int __stdcall DestroyIcon(uintptr_t);

// Points as two letters, a = 0 to y = 24. A space lifts the pen.
static const char *const standard[] = {
    "gcpp scjp fqfuhwjujqhpfq oqourwtutqrpoq",                        // cut
    "iiiuuuuiii ffpf fffp",                                           // copy
    "gfgusususfpf ifmfmdidif jkpk jnpn",                              // paste
    "fjjf fjjn fjqjtmtpqsns",                                         // undo
    "tjpf tjpn tjijfmfpislsls",                                       // redo
    "egug gghurusg kkkq okoq jgjdpdpg",                               // delete
    "gdgususindgd ndnisi",                                            // new file
    "dsdfifkhshsk dsgktkwkts ds",                                     // open file
    "eeetutuhreee hehjpjpe htho qoqt hoqo",                           // save
    "gdgususindgd ndnisi jljqoqoljl oqqs",                            // print preview
    "gdgususindgd ndnisi jlpl jppp",                                  // properties
    "jijgkfnfpgpjnkmlmn mqmr",                                        // help
    "kfgigmipkqoppmpikfkf opuu",                                      // find
    "eeekkkkeee oououuouoo ngrgrl plrntl krhrhn fphnjp",              // replace
    "hihdrdri hrerejujurrr hohururoho",                               // print
};
static const char *const view[] = {
    "eeekkkkeee oeoktkteoe eoeukukoeo oououuouoo",                    // large icons
    "eeehhhheee khth eoerhrhoeo krtr",                                // small icons
    "egfg jgug emfm jmum esfs jsus",                                  // list
    "eeeuuuueee ejuj epup keku",                                      // details
    "flhfjl gjij fnjnfsjs qequ nrqutr",                               // by name
    "eglg ekjk eoho qequ nrqutr",                                     // by size
    "eguguueueg ekuk idih qdqh jopo",                                 // by date
    "eeejjjjeee eoetjtjoeo qequ nrqutr",                              // by type
    "mtmf mfgl mfsl",                                                 // parent folder
    "dfufuqdqdf mimo jlpl mqmu hupu",                                 // connect network drive
    "dfufuqdqdf jipo pijo mqmu hupu",                                 // disconnect
    "dsdfjflhuhusds mkmq jnpn",                                       // new folder
};
static const char *const history[] = {
    "tmfm fmkh fmkr",                                                 // back
    "fmtm tmoh tmor",                                                 // forward
    "mdojvjqnstmphtinckkjmd",                                         // favourites
    "mdojvjqn mdkjdjinhtmq rprv osus",                                // add a favourite
    "ffjf fffsjs fljl mfuf mlul msus",                                // tree
};

static int at(char c) { return (c >= 'a' ? c - 'a' : c - 'A') * 16; }
// Does the pen, almost one unit wide on both sides, touch the point?
// Everything counts in sixteenths, so the products stay below 2^31.
static int near_line(int px, int py, int ax, int ay, int bx, int by) {
    enum { PEN = 15 };
    const int dx = bx - ax, dy = by - ay, length = dx * dx + dy * dy;
    const int along = (px - ax) * dx + (py - ay) * dy;
    if (along <= 0 || !length) return (px - ax) * (px - ax) + (py - ay) * (py - ay) <= PEN * PEN;
    if (along >= length) return (px - bx) * (px - bx) + (py - by) * (py - by) <= PEN * PEN;
    const double across = (double)(px - ax) * dy - (double)(py - ay) * dx;
    return across * across <= (double)PEN * PEN * length;
}
static int covered(const char *path, int px, int py) {
    for (; path[0]; ++path) {
        if (path[0] == ' ') continue;
        for (; path[0] && path[0] != ' ' && path[2] && path[2] != ' '; path += 2)
            if (near_line(px, py, at(path[0]), at(path[1]), at(path[2]), at(path[3]))) return 1;
        ++path; // the second letter of the last point
    }
    return 0;
}
static uintptr_t draw(const char *path, u32 color, int size) {
    enum { FINE = 4, LARGEST = 24 };
    u32 pixels[LARGEST * LARGEST];
    uint8_t mask[LARGEST * LARGEST / 8];
    const u32 rgb = (color & 255) << 16 | (color & 0xff00) | (color >> 16 & 255);
    for (unsigned i = 0; i < sizeof mask; ++i) mask[i] = 0;
    for (int y = 0; y < size; ++y)
        for (int x = 0; x < size; ++x) {
            int hits = 0;
            for (int k = 0; k < FINE * FINE; ++k)
                hits += covered(path, (x * 8 + k % FINE * 2 + 1) * 48 / size, (y * 8 + k / FINE * 2 + 1) * 48 / size);
            pixels[y * size + x] = hits ? (u32)(hits * 255 / (FINE * FINE)) << 24 | rgb : 0;
        }
    struct { u32 icon, x, y; uintptr_t mask, color; } info = {.icon = 1};
    info.mask = CreateBitmap(size, size, 1, 1, mask), info.color = CreateBitmap(size, size, 1, 32, pixels);
    const uintptr_t icon = info.mask && info.color ? CreateIconIndirect(&info) : 0;
    if (info.mask) DeleteObject(info.mask);
    if (info.color) DeleteObject(info.color);
    return icon;
}

uintptr_t wxe_standard_images(u32 set, u32 color, int *size, int *count) {
    const char *const *from;
    if (set == 0 || set == 1) from = standard, *count = sizeof standard / sizeof *standard;
    else if (set == 4 || set == 5) from = view, *count = sizeof view / sizeof *view;
    else if (set == 8 || set == 9) from = history, *count = sizeof history / sizeof *history;
    else return 0;
    *size = set & 1 ? 24 : 16;
    const uintptr_t list = ImageList_Create(*size, *size, 0x21, *count, 1);
    int ok = list != 0;
    for (int i = 0; ok && i < *count; ++i) {
        const uintptr_t icon = draw(from[i], color, *size);
        ok = icon && ImageList_ReplaceIcon(list, -1, icon) == i;
        if (icon) DestroyIcon(icon);
    }
    if (ok) return list;
    if (list) ImageList_Destroy(list);
    return 0;
}
