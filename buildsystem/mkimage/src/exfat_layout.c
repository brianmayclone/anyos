/* Where the parts of an exFAT volume begin. */
#include "mkimage.h"

/* Where everything goes, from fs_sectors and spc */
void exfat_layout(ExFat *fs)
{
    uint32_t est_clusters;
    uint32_t fat_bytes;

    /* Layout: Main Boot Region (12) + Backup (12) + alignment = FAT at sector 32 */
    fs->fat_offset = 32;

    /*
     * Iterative layout computation (mirrors Python exactly):
     *   cluster_count = (fs->fs_sectors - cluster_heap_offset) / fs->spc
     *   cluster_heap_offset = fat_offset + fat_length
     *   fat_length = ceil((cluster_count + 2) * 4 / 512)
     */

    /* First estimate */
    est_clusters         = (fs->fs_sectors - fs->fat_offset) / fs->spc;
    fat_bytes            = (est_clusters + 2) * 4;
    fs->fat_length       = (fat_bytes + SECTOR_SIZE - 1) / SECTOR_SIZE;
    fs->cluster_heap_offset = fs->fat_offset + fs->fat_length;
    fs->cluster_count    = (fs->fs_sectors - fs->cluster_heap_offset) / fs->spc;

    /* Recompute with final cluster_count */
    fat_bytes            = (fs->cluster_count + 2) * 4;
    fs->fat_length       = (fat_bytes + SECTOR_SIZE - 1) / SECTOR_SIZE;
    fs->cluster_heap_offset = fs->fat_offset + fs->fat_length;
}
