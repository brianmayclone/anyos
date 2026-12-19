// SPDX-License-Identifier: MIT
// Test the actual formatter without building or booting an OS image.
#include "mkimage.h"
#include <assert.h>
#include <stdlib.h>
#include <string.h>

static void check_volume(uint32_t mib, int multi) {
    const uint32_t sectors = mib * 2048, first = 8;
    uint8_t *disk = calloc(sectors + first, 512);
    assert(disk);
    ExFat fs;
    exfat_init(&fs, disk, first, sectors, 8);
    exfat_write_boot(&fs);
    exfat_init_fs(&fs);
    exfat_flush(&fs);
    const uint8_t *vbr = disk + first * 512;
    assert(!memcmp(vbr, vbr + 12 * 512, 12 * 512));
    uint32_t checksum = 0;
    for (unsigned i = 0; i < 11 * 512; i++) {
        if (i != 106 && i != 107 && i != 112)
            checksum = ((checksum >> 1) | (checksum << 31)) + vbr[i];
    }
    for (unsigned i = 11 * 512; i < 12 * 512; i += 4)
        assert(read_le32(vbr + i) == checksum);

    const uint8_t *fat = vbr + 512 * read_le32(vbr + 80);
    const uint8_t *heap = vbr + 512 * read_le32(vbr + 88);
    uint32_t root = read_le32(vbr + 96);
    const uint8_t *entries = heap + 4096 * (root - 2);
    assert(entries[0] == 0x81 && entries[32] == 0x82);
    uint32_t count = (read_le32(vbr + 92) + 32767) / 32768;
    assert((count > 1) == multi);
    assert(read_le32(entries + 20) == 2);
    assert(read_le32(entries + 32 + 20) == 2 + count);
    assert(root == 3 + count);
    for (unsigned i = 0; i < count; ++i) {
        uint32_t link = read_le32(fat + 4 * (2 + i));
        assert(i + 1 == count ? link >= 0xfffffff8u : link == i + 3);
    }
    exfat_free(&fs);
    free(disk);
}

int main(void) {
    check_volume(32, 0);
    check_volume(300, 1);
    return 0;
}
