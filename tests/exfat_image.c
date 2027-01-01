// Exercise mkimage's byte offsets above 4 GiB without allocating a large disk.
// cc -O2 -ffunction-sections -Wl,--gc-sections tests/exfat_image.c -o build/exfat_image
#include <assert.h>
#include <sys/mman.h>
#define main mkimage_main
#include "../buildsystem/mkimage/src/mkimage.c"
#undef main
#include "../buildsystem/mkimage/src/exfat.c"
#include "../buildsystem/mkimage/src/exfat_layout.c"

static void filename_limits(void) {
    char name[3 * 255 + 1], decoded[sizeof(name)];
    uint16_t units[255];
    for (unsigned i = 0; i < 255; ++i) memcpy(name + 3*i, "界", 3);
    name[3*255] = 0;
    assert(exfat_encode_name(name, units) == 255);
    assert(exfat_decode_name(units, 255, decoded) && !strcmp(decoded, name));
    memset(name, 'x', 254);
    strcpy(name + 254, "🚀");
    assert(exfat_encode_name(name, units) == -1);
    strcpy(name + 253, "🚀");
    assert(exfat_encode_name(name, units) == 255);
    assert(exfat_decode_name(units, 255, decoded) && !strcmp(decoded, name));
    assert(!exfat_decode_name(units, 254, decoded));
    assert(!exfat_decode_name(units + 254, 1, decoded));
    assert(exfat_encode_name("\xe2\x82", units) == -1);
    assert(exfat_encode_name("\xc0\xaf", units) == -1);
    assert(exfat_encode_name("\xed\xa0\x80", units) == -1);
    assert(exfat_encode_name("\xf4\x90\x80\x80", units) == -1);
}

static void forbidden_characters(void) {
    const char *name = "File::Find\\x2d \"a\" <b>|c?*\t.gz";
    char decoded[3 * 255 + 1];
    uint16_t units[255];
    int n = exfat_encode_name(name, units);
    assert(n == (int)strlen(name) && units[4] == 0xf03a && units[10] == 0xf05c);
    for (int i = 0; i < n; ++i) assert(units[i] >= 0x20 && (units[i] > 0x7f || !strchr("\"*:<>?\\|", units[i])));
    assert(exfat_decode_name(units, n, decoded) && !strcmp(decoded, name));
    // Names written before, and other characters of the private area.
    const uint16_t old[] = {'a', ':', 'b', 0xf041, 0xf03a};
    assert(exfat_decode_name(old, 5, decoded) && !strcmp(decoded, "a:b\xef\x81\x81:"));
}

static void filename_roundtrip(void) {
    // The rocket spans two FileName entries (UTF-16 units 14 and 15).
    const char *name = "Grüße aus Köln🚀";
    const uint16_t expected[] = {'G','r',0xfc,0xdf,'e',' ','a','u','s',' ','K',0xf6,'l','n',0xd83d,0xde80};
    uint8_t *image = calloc(1, 16 * 1024 * 1024);
    assert(image);
    ExFat fs;
    exfat_init(&fs, image, 0, 32768, 8);
    exfat_init_fs(&fs);
    exfat_add_file(&fs, fs.root_cluster, name, (const uint8_t *)"ok", 2, 0, 0, 0644, 0);
    uint8_t *entry = image + exfat_abs_offset(&fs, exfat_cluster_to_sector(&fs, fs.root_cluster));
    while (entry < image + 16 * 1024 * 1024 && *entry != EXFAT_ENTRY_FILE) entry += 32;
    assert(entry < image + 16 * 1024 * 1024);
    assert(entry[1] == 3 && entry[35] == 16);
    assert(read_le16(entry + 36) == exfat_name_hash(expected, 16));
    assert(read_le16(entry + 2) == exfat_entry_set_checksum(entry, 128));
    for (unsigned i = 0; i < 16; ++i)
        assert(read_le16(entry + 66 + (i / 15) * 32 + (i % 15) * 2) == expected[i]);
    ExFatNode *tree = exfat_read_dir_tree(&fs, fs.root_cluster);
    assert(tree->child_count == 1 && exfat_find_child(tree, name));
    exfat_free_tree(tree);
    exfat_free(&fs);
    free(image);
}

// Directories report whole clusters, also after they have grown.
static void directory_sizes(void) {
    uint8_t *image = calloc(1, 16 * 1024 * 1024);
    assert(image);
    ExFat fs;
    exfat_init(&fs, image, 0, 32768, 8);
    exfat_write_boot(&fs);
    exfat_init_fs(&fs);
    exfat_create_dir(&fs, 0, "empty", 0, 0, 0755, 0);
    uint32_t full = exfat_create_dir(&fs, 0, "full", 0, 0, 0755, 0);
    for (int i = 0; i < 100; ++i) {
        char name[40];
        snprintf(name, sizeof(name), "a file: longer name? %d", i);
        exfat_add_file(&fs, full, name, (const uint8_t *)"ok", 2, 0, 0, 0644, 0);
    }
    exfat_add_file(&fs, 0, "no data", (const uint8_t *)"", 0, 0, 0, 0644, 0);
    exfat_flush(&fs);
    ExFatNode *tree = exfat_read_dir_tree(&fs, fs.root_cluster);
    assert(exfat_find_child(tree, "empty")->data_length == 4096);
    ExFatNode *dir = exfat_find_child(tree, "full");
    assert(dir->child_count == 100 && dir->data_length == 4 * 4096);
    uint8_t *entry = image + exfat_abs_offset(&fs, exfat_cluster_to_sector(&fs, dir->dir_cluster))
                   + dir->entry_offset;
    assert(read_le16(entry + 2) == exfat_entry_set_checksum(entry, dir->entry_set_len));
    // Only the last cluster may hold an end marker.
    for (uint32_t c = full; read_le32(fs.fat_cache + c * 4) < 0xFFFFFFF8u; c = read_le32(fs.fat_cache + c * 4)) {
        uint8_t *data = image + exfat_abs_offset(&fs, exfat_cluster_to_sector(&fs, c));
        for (int off = 0; off < 4096; off += 32) assert(data[off]);
    }
    exfat_free_tree(tree);
    const char *out = getenv("EXFAT_IMAGE");  // For fsck.exfat.
    if (out) {
        FILE *file = fopen(out, "wb");
        assert(file && fwrite(image, 1, 16 * 1024 * 1024, file) == 16 * 1024 * 1024);
        fclose(file);
    }
    exfat_free(&fs);
    free(image);
}

int main(void) {
    filename_limits();
    directory_sizes();
    filename_roundtrip();
    forbidden_characters();
    const size_t high = (size_t)8 << 30;
    const size_t length = high + 8192;
    uint8_t *image = mmap(NULL, length, PROT_READ | PROT_WRITE,
                          MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    assert(image != MAP_FAILED);
    ExFat fs = {.image = image, .fs_start = 8, .spc = 8, .cluster_size = 4096};
    const uint32_t cluster = 2 + high / 4096;
    ExFatNode node = {.first_cluster = cluster, .data_length = SECTOR_SIZE,
                      .contiguous = 1, .dir_cluster = cluster, .entry_set_len = 96};
    uint8_t sector[SECTOR_SIZE], check[SECTOR_SIZE];
    memset(sector, 0x85, sizeof(sector));
    const size_t pos = high + 4096;
    exfat_write_sector(&fs, exfat_cluster_to_sector(&fs, cluster), sector);
    assert(!memcmp(image + pos, sector, sizeof(sector)));
    assert(image[4096] == 0);
    exfat_read_sector(&fs, exfat_cluster_to_sector(&fs, cluster), check);
    assert(!memcmp(check, sector, sizeof(check)));
    uint8_t *readback = exfat_read_cluster_data(&fs, cluster, SECTOR_SIZE, 1);
    assert(!memcmp(readback, sector, sizeof(sector)));
    free(readback);
    assert(exfat_file_matches(&fs, &node, sector, sizeof(sector)));
    image[4096] = 0xff;
    exfat_delete_entry(&fs, &node);
    assert(image[4096] == 0xff);
    assert(image[pos] == 5 && image[pos + 32] == 5 && image[pos + 64] == 5);
    assert(!exfat_file_matches(&fs, &node, sector, sizeof(sector)));
    munmap(image, length);
    puts("EXFAT_LARGE_IMAGE_OK");
    return 0;
}
