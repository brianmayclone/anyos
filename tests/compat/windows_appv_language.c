// SPDX-License-Identifier: MIT
// cc -std=c11 -Wall -Wextra -Werror windows_appv_language.c -o check-language
#include <assert.h>
#include <string.h>
#include "../../libs/libwxecore/appv_language.h"

static uint8_t bytes[8192];
static unsigned seen;

static void put(uint8_t *p, uint32_t v) {
    for (unsigned i = 0; i != 4; ++i)
        p[i] = (uint8_t)(v >> (8 * i));
}

static uint8_t *cell(unsigned offset, unsigned size) {
    uint8_t *p = bytes + 4096 + offset;
    put(p, 0u - size);
    return p + 4;
}

static void record(const uint16_t *path, const uint16_t *name, uint32_t value) {
    assert(hive_match(path, (const uint16_t *)u"Software\\Example\\LanguageResources"));
    assert(hive_match(name, (const uint16_t *)u"SKULanguage"));
    assert(value == 1031);
    ++seen;
}

int main(void) {
    const char *names[] = {"root", "REGISTRY", "MACHINE", "Software", "Example", "LanguageResources"};
    memcpy(bytes, "regf", 4);
    put(bytes + 36, 32);
    put(bytes + 40, 4096);
    uint8_t *key = NULL;
    for (unsigned i = 0; i < 6; ++i) {
        unsigned offset = 32 + 160 * i;
        key = cell(offset, 128);
        memcpy(key, "nk", 2);
        key[2] = 32;
        key[72] = (uint8_t)strlen(names[i]);
        memcpy(key + 76, names[i], key[72]);
        if (i == 5)
            break;
        put(key + 20, 1);
        put(key + 28, offset + 128);
        uint8_t *list = cell(offset + 128, 32);
        memcpy(list, "lh", 2);
        list[2] = 1;
        put(list + 4, offset + 160);
    }
    put(key + 36, 1);
    put(key + 40, 1024);
    put(cell(1024, 8), 1032);
    uint8_t *value = cell(1032, 40);
    memcpy(value, "vk", 2);
    value[2] = 11;
    put(value + 4, 0x80000004);
    put(value + 8, 1031);
    put(value + 12, 4);
    value[16] = 1;
    memcpy(value + 20, "SKULanguage", 11);
    scan_language_hive(bytes, sizeof bytes, record);
    assert(seen == 1);
    value[2] = 255;
    scan_language_hive(bytes, sizeof bytes, record);
    value[2] = 11;
    put(key + 40, UINT32_MAX);
    scan_language_hive(bytes, sizeof bytes, record);
    put(key + 40, 1024);
    put(bytes + 4096 + 1032, 40);
    scan_language_hive(bytes, sizeof bytes, record);
    assert(seen == 1);
}
