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

static ExFatNode *child(ExFatNode *parent, const char *name) {
    ExFatNode *node = exfat_find_child(parent, name);
    assert(node);
    return node;
}

static void check_mxe_modes(ExFatNode *root, int synced) {
    ExFatNode *bin = child(root, "bin");
    ExFatNode *usr = child(root, "usr");
    ExFatNode *usr_bin = child(usr, "bin");
    assert(child(bin, "sh")->mode == 0xF311);
    assert(child(usr_bin, "toybox")->mode == 0xF311);
    /* Sync must promote a command even if its contents did not change. */
    assert(child(usr_bin, "late")->mode == (synced ? 0xF311 : 0xFFF));
    assert(child(bin, "data")->mode == 0xFFF);
    assert(child(child(root, "bin-extra"), "sh")->mode == 0xFFF);
    assert(child(child(usr, "lib"), "helper")->mode == 0xFFF);
}

static void check_templates(ExFat *fs, int synced) {
    ExFatNode *root = exfat_read_dir_tree(fs, fs->root_cluster);
    ExFatNode *mxe = child(child(root, "System"), "mxe");
    check_mxe_modes(child(mxe, "root"), synced);
    check_mxe_modes(child(mxe, "root-arm64"), synced);
    assert(!exfat_find_child(root, ".bash_logout"));
    const char *parts[] = {"System", "var", "lxe", "rootfs", "etc", "skel"};
    ExFatNode *dir = root;
    for (unsigned i = 0; i < sizeof(parts) / sizeof(*parts); i++)
        dir = exfat_find_child(dir, parts[i]);
    assert(dir && exfat_find_child(dir, ".bash_logout"));
    assert(!exfat_find_child(dir, ".unrelated"));
    assert(!!exfat_find_child(dir, ".profile") == synced);
    assert(!!exfat_find_child(dir, ".bashrc") == synced);
    exfat_free_tree(root);
}

int main(int argc, char **argv) {
    assert(argc == 3);
    const uint32_t sectors = 32 * 2048;
    uint8_t *disk = calloc(sectors + 8, 512);
    assert(disk);
    ExFat fs;
    exfat_init(&fs, disk, 8, sectors, 8);
    exfat_write_boot(&fs);
    exfat_init_fs(&fs);
    exfat_populate_sysroot(&fs, argv[1]);
    exfat_flush(&fs);
    check_templates(&fs, 0);
    exfat_sync_sysroot(&fs, argv[2]);
    exfat_flush(&fs);
    check_templates(&fs, 1);
    exfat_free(&fs);
    free(disk);

    check_volume(32, 0);
    check_volume(300, 1);
    return 0;
}
