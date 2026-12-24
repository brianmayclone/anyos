// SPDX-License-Identifier: MIT
// The pointers LoadCursor offers without a module. '#' is the white body,
// a black outline is added around it. Included by icons.c.
typedef struct {
    u16 id;
    u8 width, height, x, y, turn; // turn, a sum: 1 transposes, 2 mirrors the rows, 4 the columns
    const char *art;
} SystemCursor;

#define SIZE_NS \
    "   #   " "  ###  " " ##### " "#######" "   #   " "   #   " "   #   " \
    "   #   " "   #   " "#######" " ##### " "  ###  " "   #   "
#define SIZE_DIAGONAL \
    "#####      " "####       " "###        " "####       " "#  ##      " \
    "    ###    " "      ##  #" "       ####" "        ###" "       ####" "      #####"

// The pointers of panning with the middle mouse button: a dot in the middle
// and an arrow for every direction in which the content can move.
#define PAN_N \
    "      #      " "     ###     " "    #####    " "   #######   " "             " \
    "     ###     " "    #####    " "    #####    " "    #####    " "     ###     "
#define PAN_NW \
    "######       " "#####        " "####         " "###          " "##   ###     " \
    "#   #####    " "    #####    " "    #####    " "     ###     "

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
    {32631, 13, 13, 0, 12, 0, // the pen of ink surfaces
     "          ## " "         ####" "        #####" "       ##### " "      #####  " "     #####   "
     "    #####    " "   #####     " "  #####      " " #####       " " ####        " "###          "
     "#            "},
    {32652, 13, 17, 6, 8, 0, // panning up and down
     "      #      " "     ###     " "    #####    " "   #######   " "             " "             "
     "     ###     " "    #####    " "    #####    " "    #####    " "     ###     " "             "
     "             " "   #######   " "    #####    " "     ###     " "      #      "},
    {32653, 13, 17, 6, 8, 1, // panning left and right
     "      #      " "     ###     " "    #####    " "   #######   " "             " "             "
     "     ###     " "    #####    " "    #####    " "    #####    " "     ###     " "             "
     "             " "   #######   " "    #####    " "     ###     " "      #      "},
    {32654, 17, 17, 8, 8, 0, // panning in all directions
     "        #        " "       ###       " "      #####      " "     #######     " "                 "
     "   #         #   " "  ##   ###   ##  " " ###  #####  ### " "####  #####  ####" " ###  #####  ### "
     "  ##   ###   ##  " "   #         #   " "                 " "     #######     " "      #####      "
     "       ###       " "        #        "},
    {32655, 13, 10, 6, 7, 0, PAN_N},  // panning up
    {32656, 13, 10, 6, 7, 2, PAN_N},  // down
    {32657, 13, 10, 6, 7, 1, PAN_N},  // left
    {32658, 13, 10, 6, 7, 3, PAN_N},  // right
    {32659, 13, 9, 6, 6, 0, PAN_NW},  // up and left
    {32660, 13, 9, 6, 6, 4, PAN_NW},  // up and right
    {32661, 13, 9, 6, 6, 2, PAN_NW},  // down and left
    {32662, 13, 9, 6, 6, 6, PAN_NW},  // down and right
    {32663, 17, 17, 0, 0, 0, // an arrow with a disc
     "#                " "##               " "###              " "####             " "#####            "
     "######           " "#######          " "########         " "#####            " "## ##   #####    "
     "#  ##  #######   " "    ## ### ###   " "    ## ##   ##   " "     # ### ###   " "       #######   "
     "        #####    " "                 "},
};

static uintptr_t system_cursor(uintptr_t id) {
    for (unsigned n = 0; n < sizeof(system_cursors) / sizeof(*system_cursors); ++n) {
        const SystemCursor *c = system_cursors + n;
        if (c->id != id) continue;
        int turned = c->turn & 1;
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
                int row = c->turn & 2 ? c->height - 1 - y : y, column = c->turn & 4 ? c->width - 1 - x : x;
                if (c->art[y * c->width + x] != '#') continue;
                u32 *p = i->pixels + (turned ? (column + 1) * w + row + 1 : (row + 1) * w + column + 1);
                for (int dy = -w; dy <= w; dy += w)
                    for (int dx = -1; dx <= 1; ++dx)
                        if (!p[dy + dx]) p[dy + dx] = 0xff000000;
                *p = ~0u;
            }
        i->width = w;
        i->height = h;
        i->refs = 1;
        int x = c->turn & 4 ? c->width - 1 - c->x : c->x, y = c->turn & 2 ? c->height - 1 - c->y : c->y;
        u32 hot_x = (turned ? y : x) + 1, hot_y = (turned ? x : y) + 1;
        i->cursor_shape = (u32)w | (u32)h << 8 | hot_x << 16 | hot_y << 24;
        // The identifier cannot collide with a group: those are addresses.
        return publish(i, id);
    }
    return 0;
}
