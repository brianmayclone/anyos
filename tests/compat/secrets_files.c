// Host stand-in for the anyOS keyring: records are files in $SECRETS_DIR.
#include "../../bin/lxe/linux/secrets/store.h"
#include <dirent.h>
#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>

static char *name(uint32_t id) {
    static char path[512];
    snprintf(path, sizeof path, "%s/%u", getenv("SECRETS_DIR"), id);
    return path;
}
int store_open(void) { return access(getenv("SECRETS_DIR"), W_OK); }
void store_close(void) {}
int store_list(uint32_t **ids) {
    DIR *d = opendir(getenv("SECRETS_DIR"));
    int n = 0;
    *ids = calloc(1024, sizeof **ids);
    for (struct dirent *e; (e = readdir(d));) if (e->d_name[0] != '.') (*ids)[n++] = strtoul(e->d_name, NULL, 10);
    closedir(d);
    return n;
}
void *store_read(uint32_t id, size_t *len) {
    FILE *f = fopen(name(id), "rb");
    *len = 0;
    if (!f) return errno == ENOENT ? calloc(1, 1) : NULL;
    char *data = malloc(SECRETS_MAX_RECORD);
    *len = fread(data, 1, SECRETS_MAX_RECORD, f);
    fclose(f);
    return data;
}
uint32_t store_write(uint32_t id, const void *data, size_t len) {
    if (!id) for (id = 1; !access(name(id), F_OK);) ++id;
    FILE *f = fopen(name(id), "wb");
    if (!f) return 0;
    fwrite(data, 1, len, f);
    return fclose(f) ? 0 : id;
}
int store_remove(uint32_t id) { return unlink(name(id)); }
