// SPDX-License-Identifier: MIT
// A PE32 va_list contains DWORDs. Discover argument types with the regular
// format parser before taking any numbered argument from the list.
enum { MOST_NUMBERED = 100 };
#ifdef _M_IX86
typedef struct {
    u8 types[MOST_NUMBERED], offset[MOST_NUMBERED];
    unsigned last;
    int collecting;
} Positions;

static int record_type(Positions *p, unsigned n, u8 type) {
    if (!n || n > MOST_NUMBERED) return 0;
    if (p->types[n - 1] && p->types[n - 1] != type) return 0;
    if (n > p->last) p->last = n;
    p->types[n - 1] = type;
    return 1;
}

static int finish_positions(Positions *p) {
    unsigned words = 0;
    for (unsigned i = 0; i < p->last; ++i) {
        u8 type = p->types[i];
        if (!type) return 0; // A gap would leave the next offset unknown.
        p->offset[i] = (u8)words;
        words += (type == 'D' || type == 'Q') ? 2 : 1;
    }
    p->collecting = 0;
    return 1;
}
#endif
