// SPDX-License-Identifier: MIT
// Host test for the bounded text projection used by RichEdit on both ABIs.
#include "../../libs/libwxecore/win32/rtf_text.h"
#include "codepages.inc"
const uint32_t wxe_code_page_count = sizeof wxe_code_pages / sizeof *wxe_code_pages;
#include <assert.h>
#include <stdio.h>
#include <string.h>

static uint16_t text[65536];
#define PARSE(s) rtf_text((const uint8_t *)(s), sizeof(s) - 1, text, 65536)
int main(int argc, char **argv) {
    const char rich[] = "{\\rtf1\\ansi\\ansicpg1252{\\fonttbl hidden}{\\*\\ignored skip}"
                        "{\\field{\\fldinst hidden}{\\fldrslt Hi}}\\tab \\'80\\u252?"
                        "\\par \\ldblquote ok\\rdblquote\\{\\}\\\\}";
    const uint16_t expected[] = {'H','i','\t',0x20ac,0xfc,'\n',0x201c,'o','k',0x201d,'{','}','\\'};
    assert(PARSE(rich) == (int)(sizeof expected / sizeof *expected));
    assert(!memcmp(expected, text, sizeof expected));
    assert(PARSE("{\\rtf1\\uc0\\u252x{\\uc1\\u233?}\\u228y}") == 5);
    assert(PARSE("{\\rtf1\\bin3 }{}a}") == 1 && text[0] == 'a');
    assert(PARSE("{\\rtf1\\bin9 a}") == -1);
    assert(PARSE("{\\rtf1\\ansicpg1250 \\'a3{\xA3\\ansicpg1252 \\'a3}\\'a3}") == 4);
    assert(text[0] == 0x141 && text[1] == 0x141 && text[2] == 0xa3 && text[3] == 0x141);
    assert(PARSE("{\\rtf1\\ansicpg65001 unknown}") == -1);
    assert(PARSE("{\\rtf1\\ansicpg missing}") == -1);
    assert(PARSE("{\\rtf1\\ansicpg932 unknown}") == -1);
    assert(PARSE("{\\rtf1\\'zz}") == -1);
    assert(PARSE("{\\rtf1}") == 0);
    // Large signed identifiers are metadata, including in skipped groups.
    assert(PARSE("{\\rtf1{\\*\\listtable\\listid2147483647}OK}") == 2);
    assert(text[0] == 'O' && text[1] == 'K');
    assert(PARSE("{\\rtf1\\listid-2147483648 X}") == 1 && text[0] == 'X');
    assert(PARSE("{\\rtf1\\listid2147483648 X}") == -1);
    assert(PARSE("{\\rtf1\\listid-2147483649 X}") == -1);
    assert(PARSE("{\\rtf1\\bin2147483647 X}") == -1);
    assert(PARSE("{\\rtf1\\u2147483647?}") == -1);
    for (size_t i = 0; i + 1 < sizeof rich; ++i)
        assert(rtf_text((const uint8_t *)rich, i, text, 65536) == -1);
    assert(rtf_text((const uint8_t *)rich, sizeof rich, text, 4) == -1);
    if (argc > 1) {
        FILE *f = fopen(argv[1], "rb");
        static uint8_t input[131072];
        assert(f);
        size_t n = fread(input, 1, sizeof input, f);
        assert(feof(f));
        fclose(f);
        int units = rtf_text(input, n, text, 65536);
        assert(units > 0);
        printf("%zu bytes -> %d UTF-16 units\n", n, units);
    }
    puts("RTF text tests passed");
}
