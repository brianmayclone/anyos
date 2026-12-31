// SPDX-License-Identifier: MIT
// What monitors such as top and GNOME System Monitor read. Also runs on Linux.
#include <net/if.h>
#include <stdio.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

#define CHECK(x) do { if (!(x)) { printf("FAIL line %d: %s\n", __LINE__, #x); return 1; } } while (0)

static int value(const char *path, const char *name, unsigned long long *out) {
    char line[256];
    FILE *f = fopen(path, "r");
    int found = 0;
    size_t n = strlen(name);
    while (f && !found && fgets(line, sizeof line, f))
        found = !strncmp(line, name, n) && sscanf(line + n, " %llu", out) == 1;
    if (f) fclose(f);
    return found;
}

static int cpu(const char *name, unsigned long long *busy, unsigned long long *idle) {
    char line[256];
    size_t n = strlen(name);
    FILE *f = fopen("/proc/stat", "r");
    int found = 0;
    while (f && !found && fgets(line, sizeof line, f)) {
        unsigned long long v[8] = {0};
        if (strncmp(line, name, n) || line[n] != ' ') continue;
        found = sscanf(line + n, "%llu %llu %llu %llu %llu %llu %llu %llu",
                       v, v + 1, v + 2, v + 3, v + 4, v + 5, v + 6, v + 7) == 8;
        *idle = v[3] + v[4];
        *busy = v[0] + v[1] + v[2] + v[5] + v[6] + v[7];
    }
    if (f) fclose(f);
    return found;
}

int main(void) {
    unsigned long long n, busy, idle, busy2, idle2;
    const char *memory[] = {"MemTotal:", "MemFree:", "MemAvailable:", "Buffers:", "Cached:", "SwapTotal:", "SwapFree:", "Shmem:", "Slab:"};
    for (size_t i = 0; i < sizeof memory / sizeof *memory; i++) {
        if (!value("/proc/meminfo", memory[i], &n)) return printf("FAIL %s\n", memory[i]), 1;
    }
    CHECK(value("/proc/vmstat", "nr_free_pages", &n) && n > 0);
    CHECK(value("/proc/vmstat", "pswpin", &n) && value("/proc/vmstat", "pswpout", &n));

    // One processor works for two seconds, the time of all goes on.
    long count = sysconf(_SC_NPROCESSORS_ONLN);
    struct timespec from, now;
    CHECK(cpu("cpu", &busy, &idle) && cpu("cpu0", &busy2, &idle2) && busy2 <= busy);
    clock_gettime(CLOCK_MONOTONIC, &from);
    do clock_gettime(CLOCK_MONOTONIC, &now);
    while ((now.tv_sec - from.tv_sec) * 1000 + (now.tv_nsec - from.tv_nsec) / 1000000 < 2000);
    CHECK(cpu("cpu", &busy2, &idle2) && busy2 >= busy && idle2 >= idle);
    unsigned long long worked = busy2 - busy, all = worked + idle2 - idle;
    printf("busy %llu of %llu on %ld processors\n", worked, all, count);
    CHECK(worked >= 150 && all >= 150ULL * count && all <= 260ULL * count);

    double up, rest;
    FILE *f = fopen("/proc/uptime", "r");
    CHECK(f && fscanf(f, "%lf %lf", &up, &rest) == 2 && up > 0 && rest > 0 && rest <= up * count + 1);
    fclose(f);

    // Every interface that sockets name is in the table.
    char text[8192], name[IF_NAMESIZE + 2];
    f = fopen("/proc/net/dev", "r");
    CHECK(f);
    text[fread(text, 1, sizeof text - 1, f)] = 0;
    fclose(f);
    struct if_nameindex *list = if_nameindex();
    CHECK(list && list->if_index);
    for (struct if_nameindex *i = list; i->if_index; i++) {
        snprintf(name, sizeof name, "%s:", i->if_name);
        char *row = strstr(text, name);
        unsigned long long v[16];
        CHECK(row && sscanf(row + strlen(name), "%llu %llu %llu %llu %llu %llu %llu %llu %llu %llu %llu %llu %llu %llu %llu %llu",
            v, v + 1, v + 2, v + 3, v + 4, v + 5, v + 6, v + 7, v + 8, v + 9, v + 10, v + 11, v + 12, v + 13, v + 14, v + 15) == 16);
    }
    puts("PASS linux_proc_counters");
    return 0;
}
