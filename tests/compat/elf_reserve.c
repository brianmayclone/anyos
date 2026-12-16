// The 6 GiB test VM cannot eagerly back this segment. The file stays
// small because the linker places the array in a NOBITS (.bss) section.
char reservation[8ULL * 1024 * 1024 * 1024];

int main(void) {
    // Reaching the entry point is a test failure for the eager LXE loader.
    return 1;
}
