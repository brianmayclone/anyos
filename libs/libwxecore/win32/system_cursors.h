// SPDX-License-Identifier: MIT
// The pointers LoadCursor offers without a module. '#' is the white body,
// a black outline is added around it. Included by icons.c.
typedef struct {
    u16 id;
    u8 width, height, x, y, turn; // turn: 1 transposes, 2 mirrors the rows
    const char *art;
} SystemCursor;

#define SIZE_NS \
    "   #   " "  ###  " " ##### " "#######" "   #   " "   #   " "   #   " \
    "   #   " "   #   " "#######" " ##### " "  ###  " "   #   "
#define SIZE_DIAGONAL \
    "#####      " "####       " "###        " "####       " "#  ##      " \
    "    ###    " "      ##  #" "       ####" "        ###" "       ####" "      #####"

static const SystemCursor system_cursors[] = {
    {32513, 7, 16, 3, 8, 0, // IDC_IBEAM
     "### ###" "   #   " "   #   " "   #   " "   #   " "   #   " "   #   " "   #   "
     "   #   " "   #   " "   #   " "   #   " "   #   " "   #   " "   #   " "### ###"},
    {32514, 13, 15, 6, 7, 0, // IDC_WAIT
     "#############" " #         # " " #         # " " # ####### # " "  # ##### #  "
     "   # ### #   " "    # # #    " "     # #     " "    #   #    " "   #  #  #   "
     "  #   #   #  " " #   ###   # " " #  #####  # " " # ####### # " "#############"},
    {32515, 15, 15, 7, 7, 0, // IDC_CROSS
     "       #       " "       #       " "       #       " "       #       " "       #       "
     "       #       " "       #       " "###############" "       #       " "       #       "
     "       #       " "       #       " "       #       " "       #       " "       #       "},
    {32516, 7, 15, 3, 0, 0, // IDC_UPARROW
     "   #   " "  ###  " " ##### " "#######" "   #   " "   #   " "   #   " "   #   "
     "   #   " "   #   " "   #   " "   #   " "   #   " "   #   " "   #   "},
    {32642, 11, 11, 5, 5, 0, SIZE_DIAGONAL}, // IDC_SIZENWSE
    {32643, 11, 11, 5, 5, 2, SIZE_DIAGONAL}, // IDC_SIZENESW
    {32644, 7, 13, 3, 6, 1, SIZE_NS},        // IDC_SIZEWE
    {32645, 7, 13, 3, 6, 0, SIZE_NS},        // IDC_SIZENS
    {32646, 15, 15, 7, 7, 0, // IDC_SIZEALL
     "       #       " "      ###      " "     #####     " "       #       " "       #       "
     "  #    #    #  " " ##    #    ## " "###############" " ##    #    ## " "  #    #    #  "
     "       #       " "       #       " "     #####     " "      ###      " "       #       "},
    {32648, 13, 13, 6, 6, 0, // IDC_NO
     "    #####    " "  #########  " " ###     ### " " ####     ## " "##  ###    ##"
     "##   ###   ##" "##    ###  ##" "##     ### ##" "##      ## ##" " ##     #### "
     " ###     ### " "  #########  " "    #####    "},
    {32649, 13, 16, 4, 0, 0, // IDC_HAND
     "    ##       " "    ##       " "    ##       " "    ##       " "    ## ##    "
     "    ## ## ## " "    ## ## ###" "##  #########" "### #########" " ############"
     "  ###########" "  ########## " "   ######### " "   ########  " "    #######  "
     "    #######  "},
    {32650, 17, 17, 0, 0, 0, // IDC_APPSTARTING
     "#                " "##               " "###              " "####             "
     "#####            " "######           " "#######   #######" "########   #   # "
     "#####      # # # " "## ##       ###  " "#  ##        #   " "    ##      # #  "
     "    ##     #   # " "     ##    # # # " "     ##    ##### " "          #######" "                 "},
    {32651, 16, 16, 0, 0, 0, // IDC_HELP
     "#               " "##         ###  " "###       ## ## " "####         ## "
     "#####       ##  " "######     ##   " "#######    ##   " "########        "
     "#####      ##   " "## ##      ##   " "#  ##           " "    ##          "
     "    ##          " "     ##         " "     ##         " "                "},
};

static uintptr_t system_cursor(uintptr_t id) {
    for (unsigned n = 0; n < sizeof(system_cursors) / sizeof(*system_cursors); ++n) {
        const SystemCursor *c = system_cursors + n;
        if (c->id != id) continue;
        int turned = c->turn == 1;
        int w = (turned ? c->height : c->width) + 2, h = (turned ? c->width : c->height) + 2;
        lock();
        uintptr_t handle = shared(id, w, h);
        unlock();
        if (handle) return handle;
        Icon *i = malloc(sizeof(*i) + (size_t)(w * h) * 4);
        if (!i) {
            SetLastError(8);
            return 0;
        }
        for (int j = 0; j < w * h; ++j) i->pixels[j] = 0;
        for (int y = 0; y < c->height; ++y)
            for (int x = 0; x < c->width; ++x) {
                int row = c->turn == 2 ? c->height - 1 - y : y;
                if (c->art[y * c->width + x] != '#') continue;
                u32 *p = i->pixels + (turned ? (x + 1) * w + row + 1 : (row + 1) * w + x + 1);
                for (int dy = -w; dy <= w; dy += w)
                    for (int dx = -1; dx <= 1; ++dx)
                        if (!p[dy + dx]) p[dy + dx] = 0xff000000;
                *p = ~0u;
            }
        i->width = w;
        i->height = h;
        i->refs = 1;
        u32 hot_x = (turned ? c->y : c->x) + 1, hot_y = (turned ? c->x : c->y) + 1;
        i->cursor_shape = (u32)w | (u32)h << 8 | hot_x << 16 | hot_y << 24;
        // The identifier cannot collide with a group: those are addresses.
        return publish(i, id);
    }
    return 0;
}
