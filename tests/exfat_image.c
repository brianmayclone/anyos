// Exercise mkimage's byte offsets above 4 GiB without allocating a large disk.
// cc -O2 -ffunction-sections -Wl,--gc-sections tests/exfat_image.c -o build/exfat_image
#include <assert.h>
#include <sys/mman.h>
#define main mkimage_main
#include "../buildsystem/mkimage/src/mkimage.c"
#undef main
#include "../buildsystem/mkimage/src/exfat.c"

int main(void) {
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
