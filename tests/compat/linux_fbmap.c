// SPDX-License-Identifier: MIT
// Check fbdev length and mapping identity on a stable anyOS display mode.
#include <fcntl.h>
#include <stdint.h>
#include <stdio.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <unistd.h>

#define LXEFB_GET_SHM_INFO 0x46f0
#define CHECK(condition) do { if (!(condition)) { \
    fprintf(stderr, "LXE_FBMAP_FAIL line %d\n", __LINE__); return 1; \
} } while (0)

int main(void) {
    int fd = open("/dev/fb0", O_RDWR);
    CHECK(fd >= 0);
    uint32_t fb[8], again[8];
    CHECK(!ioctl(fd, LXEFB_GET_SHM_INFO, fb));
    CHECK(fb[0] == 0x4c584642 && fb[2] && fb[6] == fb[4] * fb[5]);
    struct stat st;
    CHECK(!fstat(fd, &st) && st.st_size == fb[6]);
    for (int i = 0; i < 8; ++i) {
        // The last real framebuffer unmap may release its backing. Only
        // compare handles within the lifetime of the current mapping.
        CHECK(!ioctl(fd, LXEFB_GET_SHM_INFO, fb));
        void *image = mmap(NULL, fb[6], PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
        CHECK(image != MAP_FAILED);
        void *other = mmap(NULL, 4096, PROT_READ | PROT_WRITE, MAP_ANONYMOUS | MAP_PRIVATE, -1, 0);
        CHECK(other != MAP_FAILED && !munmap(other, 4096));
        CHECK(!ioctl(fd, LXEFB_GET_SHM_INFO, again) && again[2] == fb[2]);
        CHECK(!munmap(image, fb[6]));
    }
    close(fd);
    printf("LXE_FBMAP_OK %ux%u bytes=%u\n", fb[3], fb[4], fb[6]);
    return 0;
}
