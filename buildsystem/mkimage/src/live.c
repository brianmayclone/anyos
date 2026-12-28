/*
 * live.c — the volume of the live system on installer media
 *
 * The live system runs from an exFAT volume of 64 GiB. The medium has only the
 * parts in use: the start with the FAT, and the heap up to the last cluster
 * that is taken. The kernel puts them together again and keeps all changes
 * elsewhere, see kernel/src/drivers/storage/live.rs and docs/live-system.md.
 *
 * Files in a new exFAT volume are in one piece. So the ISO file system can
 * refer to the same bytes, and the medium has everything only once.
 */

#include "mkimage.h"

#include <dirent.h>

#define CLUSTER     4096
#define CLUSTER_SECTORS (CLUSTER / SECTOR_SIZE)
#define CLUSTER_DISC (CLUSTER / ISO_BLOCK_SIZE)
/* 64 GiB */
#define VOLUME_SECTORS (128u << 20)
#define LIVE_USER   1000

/* How much the tree can need at most, in clusters */
static uint64_t tree_clusters(const char *path)
{
    DIR *dir = opendir(path);
    if (!dir) fatal("cannot open %s", path);
    /* An entry has up to 19 parts of 32 bytes. None crosses a cluster. */
    uint64_t total = 2, entries = 0;
    struct dirent *ent;
    while ((ent = readdir(dir)) != NULL) {
        char child[4096];
        struct stat st;
        if (!strcmp(ent->d_name, ".") || !strcmp(ent->d_name, "..")) continue;
        snprintf(child, sizeof(child), "%s/%s", path, ent->d_name);
        entries++;
#ifdef _WIN32
        if (stat(child, &st) != 0) continue;
#else
        if (lstat(child, &st) != 0) continue;
#endif
        if (S_ISDIR(st.st_mode))
            total += tree_clusters(child);
        else
            total += ((uint64_t)st.st_size + CLUSTER - 1) / CLUSTER;
    }
    closedir(dir);
    return total + entries / (CLUSTER / (19 * 32));
}

static void placed(void *arg, const struct stat *st, uint32_t cluster, size_t size)
{
    LiveVolume *live = (LiveVolume *)arg;
    if (live->nfiles == live->cap) {
        live->cap = live->cap ? live->cap * 2 : 1024;
        live->files = (LiveFile *)realloc(live->files, live->cap * sizeof(LiveFile));
        if (!live->files) fatal("out of memory for the live files");
    }
    LiveFile *file = &live->files[live->nfiles++];
    file->dev = (uint64_t)st->st_dev;
    file->ino = (uint64_t)st->st_ino;
    file->size = size;
    file->disc = (cluster - 2) * CLUSTER_DISC;
    file->data = live->image + live->heap_start + (size_t)(cluster - 2) * CLUSTER;
}

static int by_node(const void *a, const void *b)
{
    const LiveFile *x = (const LiveFile *)a, *y = (const LiveFile *)b;
    if (x->ino != y->ino) return x->ino < y->ino ? -1 : 1;
    return x->dev < y->dev ? -1 : x->dev > y->dev;
}

void live_build(LiveVolume *live, const char *tree)
{
    ExFat fs;
    memset(live, 0, sizeof(*live));

    /* The kernel works in blocks of 4 KiB, clusters have to start on one. */
    fs.spc = CLUSTER_SECTORS;
    fs.fs_sectors = VOLUME_SECTORS;
    for (exfat_layout(&fs); fs.cluster_heap_offset % CLUSTER_SECTORS; exfat_layout(&fs))
        fs.fs_sectors -= 1024;

    /* Bitmap, upper case table and root directory come first. */
    uint64_t room = tree_clusters(tree) + fs.cluster_count / 8 / CLUSTER + 16;
    if (room > fs.cluster_count / 2) fatal("the live system is too big");
    live->heap_start = (size_t)fs.cluster_heap_offset * SECTOR_SIZE;
    /* Most of it stays untouched and needs no memory. */
    live->image = (uint8_t *)calloc(1, live->heap_start + (size_t)room * CLUSTER);
    if (!live->image) fatal("out of memory for the live volume");

    printf("\nLive volume from %s\n", tree);
    exfat_init(&fs, live->image, 0, fs.fs_sectors, CLUSTER_SECTORS);
    fs.stored_clusters = (uint32_t)room;
    fs.home = "Users/live";
    fs.home_id = LIVE_USER;
    fs.placed = placed;
    fs.placed_arg = live;
    exfat_write_boot(&fs);
    exfat_init_fs(&fs);
    exfat_populate_sysroot_filtered(&fs, tree, NULL);
    exfat_flush(&fs);

    live->blocks = fs.fs_sectors / CLUSTER_SECTORS;
    live->clusters = fs.next_cluster - 2;
    live->head_size = (size_t)ALIGN_UP((uint64_t)fs.fat_offset * SECTOR_SIZE +
                                       (uint64_t)fs.next_cluster * 4, CLUSTER);
    live->heap_size = (size_t)live->clusters * CLUSTER;
    exfat_free(&fs);
    qsort(live->files, live->nfiles, sizeof(LiveFile), by_node);
    printf("  Live volume: %u clusters in use, %zu files\n", live->clusters, live->nfiles);
}

const LiveFile *live_find(const LiveVolume *live, const struct stat *st,
                          const uint8_t *data, size_t size)
{
    LiveFile key;
    key.dev = (uint64_t)st->st_dev;
    key.ino = (uint64_t)st->st_ino;
    if (!live->nfiles || !size) return NULL;
    const LiveFile *file = (const LiveFile *)bsearch(&key, live->files, live->nfiles,
                                                     sizeof(LiveFile), by_node);
    /* Not every system has file numbers that can be trusted. */
    if (!file || file->size != size || memcmp(file->data, data, size)) return NULL;
    return file;
}

/* FNV-1a over words, only to tell two versions of the volume apart */
static uint64_t digest(uint64_t hash, const uint8_t *data, size_t size)
{
    for (size_t i = 0; i + 8 <= size; i += 8) {
        hash = (hash ^ read_le64(data + i)) * 0x100000001b3ULL;
        hash ^= hash >> 29;
    }
    return hash;
}

static void segment(uint8_t *out, uint64_t start, size_t size, uint32_t lba)
{
    write_le32(out, (uint32_t)(start / CLUSTER));
    write_le32(out + 4, (uint32_t)(size / CLUSTER));
    write_le32(out + 8, lba);
}

void live_describe(const LiveVolume *live, uint32_t head_lba, uint32_t heap_lba, uint8_t *out)
{
    const uint8_t *heap = live->image + live->heap_start;
    uint64_t first = digest(0xcbf29ce484222325ULL, live->image, live->head_size);
    first = digest(first, heap, live->heap_size);
    uint64_t second = digest(~first, heap, live->heap_size);

    memset(out, 0, ISO_BLOCK_SIZE);
    memcpy(out, "ANYLIVE1", 8);
    write_le64(out + 12, first);
    write_le64(out + 20, second);
    write_le32(out + 28, live->blocks);
    write_le32(out + 32, live->clusters);
    write_le32(out + 36, 2);
    segment(out + 40, 0, live->head_size, head_lba);
    segment(out + 52, live->heap_start, live->heap_size, heap_lba);
    write_le32(out + 8, crc32(out + 12, 64 - 12));
}

void live_free(LiveVolume *live)
{
    free(live->image);
    free(live->files);
}
