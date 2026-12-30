// SPDX-License-Identifier: MIT
// The list of files for the next start (win32/pending_moves.h). A damaged
// list must never turn a deletion into a move or into another path.
#include "../../libs/libwxecore/win32/pending_moves.h"
#include <stdio.h>
#include <stdlib.h>
#define CHECK(x) do { if (!(x)) { printf("line %d: %s\n", __LINE__, #x); exit(1); } } while (0)

static uint32_t entries(const uint16_t *list, uint32_t units) {
    uint32_t n = 0, at = 0, to;
    for (uint32_t next; (next = pending_next(list, units, at, &to)) != 0; at = next) {
        CHECK(to > at && next > to && next <= units);
        CHECK(!list[to - 1] && !list[next - 1]);
        ++n;
    }
    return n;
}

int main(void) {
    enum { N = 9 };
    // Two deletions with their end, the way Windows writes them
    static const uint16_t two[N] = {'a', 0, 0, 'b', 'c', 0, 0, 0};
    CHECK(entries(two, 8) == 2 && pending_length(two, 8) == 7);
    CHECK(entries(two, 7) == 2 && pending_length(two, 7) == 7); // without the end
    CHECK(entries(two, 6) == 1 && pending_length(two, 6) == 3); // target cut off
    CHECK(entries(two, 5) == 1 && pending_length(two, 5) == 3); // source cut off
    CHECK(entries(two, 2) == 0 && entries(two, 1) == 0 && entries(two, 0) == 0);
    static const uint16_t move[] = {'a', 0, '!', 'b', 0, 0};
    uint32_t to = 0;
    CHECK(pending_next(move, 6, 0, &to) == 5 && to == 2 && pending_length(move, 6) == 5);
    // An empty source ends the list, whatever follows.
    static const uint16_t ended[] = {'a', 0, 0, 0, 'b', 0, 0, 0};
    CHECK(entries(ended, 8) == 1 && pending_length(ended, 8) == 3);

    static const uint16_t good[] = {'\\', '?', '?', '\\', 'C', ':', '\\', 'x', 0}, lower[] = {'\\', '?', '?', '\\', 'c', ':', '\\', 'x', 0};
    static const uint16_t bad[][12] = {
        {'\\', '?', '?', '\\', 'C', ':', '\\', 0},            // the drive itself
        {'\\', '?', '?', '\\', 'D', ':', '\\', 'x', 0},       // no such drive
        {'\\', '?', '?', '\\', 'U', 'N', 'C', '\\', 'x', 0}, // a share
        {'C', ':', '\\', 'x', 0}, {'/', 'x', 0}, {0},
    };
    CHECK(pending_name(good) && pending_name(lower));
    for (unsigned i = 0; i < sizeof bad / sizeof *bad; ++i) CHECK(!pending_name(bad[i]));
    puts("PASS pending moves");
    return 0;
}
