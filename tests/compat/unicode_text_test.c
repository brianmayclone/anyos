// SPDX-License-Identifier: MIT
// Host check of the text analysis core against the Unicode conformance files:
// cc -I libs/libwxecore tests/compat/unicode_text_test.c && ./a.out BidiCharacterTest.txt LineBreakTest.txt
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "unicode_text.h"
static UnicodeChar t[4096];
int main(int argc, char **argv) {
    static char line[65536];
    unsigned bad = 0, total = 0;
    if (argc != 3) return 2;
    FILE *f = fopen(argv[1], "r");
    while (f && fgets(line, sizeof line, f)) {
        if (*line == '#' || *line == '\n') continue;
        char *field[5], *p = line;
        for (int i = 0; i < 5; i++) { field[i] = p; p = strchr(p, ';'); if (p) *p++ = 0; }
        unsigned n = 0, k = 0, fail = 0;
        for (char *s = strtok(field[0], " "); s; s = strtok(NULL, " ")) unicode_classify(t + n++, strtoul(s, NULL, 16));
        int base = atoi(field[1]);
        fail = bidi_resolve(t, n, base == 2 ? -1 : base) != (unsigned)atoi(field[2]);
        for (char *s = strtok(field[3], " \n"); s; s = strtok(NULL, " \n"), k++)
            fail |= *s != 'x' && t[k].level != atoi(s);
        total++;
        if (fail && bad++ < 5) printf("bidi case %u\n", total);
    }
    printf("bidi %u cases, %u wrong\n", total, bad);
    int result = bad || !total;
    bad = total = 0;
    f = fopen(argv[2], "r");
    while (f && fgets(line, sizeof line, f)) {
        static uint8_t out[4096], want[4097];
        unsigned n = 0, fail = 0;
        char *hash = strchr(line, '#');
        if (hash) *hash = 0;
        for (char *s = strtok(line, " \t\n"); s; s = strtok(NULL, " \t\n")) {
            if ((uint8_t)*s == 0xc3) want[n] = (uint8_t)s[1] == 0xb7; // break or no break
            else unicode_classify(t + n++, strtoul(s, NULL, 16));
        }
        if (!n) continue;
        line_breaks(t, n, out);
        for (unsigned i = 0; i < n; i++) fail |= !!out[i] != want[i];
        total++;
        if (fail && bad++ < 12) {
            printf("line case %u:", total);
            for (unsigned i = 0; i < n; i++) printf(" %c%s %x", "x/!"[out[i]], !!out[i] != want[i] ? "*" : "", t[i].cp);
            puts("");
        }
    }
    printf("line %u cases, %u wrong\n", total, bad);
    return result || bad || !total;
}
