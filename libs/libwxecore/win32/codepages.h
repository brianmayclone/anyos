// SPDX-License-Identifier: MIT
// Unicode and single-byte code pages. codepages.py holds the list.
#pragma once
#include <stdint.h>
#include <stddef.h>
typedef struct { uint32_t number, family; uint8_t charset; int table; const char *web, *mail, *text; } CodePage;
extern const CodePage wxe_code_pages[];
extern const uint16_t wxe_upper_halves[][128];
extern const uint32_t wxe_code_page_count;
static inline const CodePage *wxe_code_page(uint32_t number) {
    for (uint32_t j = 0; j < wxe_code_page_count; ++j)
        if (wxe_code_pages[j].number == number) return wxe_code_pages + j;
    return NULL;
}
