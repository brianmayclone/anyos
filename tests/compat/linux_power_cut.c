/* Files at the moment the computer loses its power.
 *   linux_power_cut load DIR            writes without end and tells what is safe
 *   linux_power_cut check DIR GEN LEN   after the next start, with what was told last
 *
 * One program replaces a file over and over: write a new one, fsync, rename.
 * One appends with fsync. Two others unpack and delete trees of small files
 * and never sync. Each 512 bytes carry the number of their file, so data of
 * another file, or of a deleted one, is noticed.
 */
#include <dirent.h>
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

enum { PART = 512, WORDS = PART / 4, PARTS = 800 };
static unsigned data[PARTS][WORDS];

static void fill(unsigned id, unsigned gen, int parts) {
    for (int p = 0; p < parts; p++)
        for (int i = 0; i < WORDS; i += 4) {
            data[p][i] = 0x54554350;
            data[p][i + 1] = id;
            data[p][i + 2] = gen;
            data[p][i + 3] = parts;
        }
}

static int put(const char *name, int parts, int flags) {
    int fd = open(name, O_CREAT | O_WRONLY | flags, 0600);
    if (fd < 0) return -1;
    /* As tar does it: up to 10 KiB at once. */
    for (size_t at = 0, end = parts * PART; at < end;) {
        ssize_t n = write(fd, (char *)data + at, end - at < 10240 ? end - at : 10240);
        if (n <= 0) return close(fd), -1;
        at += n;
    }
    return fd;
}

static void sync_folder(void) {
    int dir = open(".", O_RDONLY | O_DIRECTORY);
    fsync(dir);
    close(dir);
}

static void replace(void) {
    struct stat st;
    unsigned gen = 0;
    int fd = open("replaced", O_RDONLY);
    if (fd >= 0) { (void)!read(fd, data, PART); gen = data[0][2]; close(fd); }
    while (++gen) {
        int parts = 1 + gen * 37 % 200;
        fill(1, gen, parts);
        fd = put("replaced.new", parts, O_TRUNC);
        if (fd < 0 || fsync(fd) || close(fd) || rename("replaced.new", "replaced")) { perror("replace"); _exit(1); }
        sync_folder();
        if (!stat("replaced", &st)) { printf("CUT gen %u\n", gen); fflush(stdout); }
    }
}

static void append(void) {
    unlink("appended");
    unsigned length = 0;
    for (int fd;;) {
        fill(2, length / (3 * PART), 3);
        fd = put("appended", 3, O_APPEND);
        if (fd < 0 || fsync(fd) || close(fd)) { perror("append"); _exit(1); }
        length += 3 * PART;
        if (length % (30 * PART) == 0) { sync_folder(); printf("CUT len %u\n", length); fflush(stdout); }
        usleep(3000);
    }
}

static void unpack(unsigned id) {
    char name[64];
    for (unsigned round = 0;; round++) {
        for (int i = 0; i < 400; i++, id++) {
            snprintf(name, sizeof name, "small/%x", id);
            int parts = id % 50 ? 1 + id * 13 % 60 : PARTS;
            fill(id, 0, parts);
            close(put(name, parts, O_EXCL));
        }
        /* Their clusters soon belong to other files. */
        if (round) for (int i = 400; i < 800; i++) {
            snprintf(name, sizeof name, "small/%x", id - i);
            unlink(name);
        }
    }
}

static int bad;
static long whole, empty, partial;

/* Own data or zeros. Gives the number of bytes of own data. */
static long look(const char *name, unsigned id, unsigned *gen, long *size) {
    int fd = open(name, O_RDONLY);
    long own = 0, n;
    *size = 0;
    if (fd < 0) return -1;
    static unsigned part[WORDS];
    while ((n = read(fd, part, PART)) > 0) {
        *size += n;
        unsigned any = 0;
        for (int i = 0; i < n / 4; i++) any |= part[i];
        if (!any) continue;
        if (part[0] != 0x54554350 || part[1] != id) {
            printf("CUT FOREIGN %s at %ld: %08x %08x %08x\n", name, *size - n, part[0], part[1], part[2]);
            bad++;
            break;
        }
        if (own && gen && part[2] != *gen) { printf("CUT MIXED %s\n", name); bad++; break; }
        if (gen) *gen = part[2];
        own += n;
    }
    if (n < 0) { printf("CUT UNREADABLE %s\n", name); bad++; }
    close(fd);
    return own;
}

static int check(unsigned told_gen, long told_length) {
    unsigned gen = 0;
    long size, own = look("replaced", 1, &gen, &size);
    if (own < 0 || own != size || size != (1 + gen * 37 % 200) * PART || gen < told_gen) {
        printf("CUT REPLACED gen %u of %u, %ld of %ld bytes\n", gen, told_gen, own, size);
        bad++;
    }
    own = look("appended", 2, 0, &size);
    if (own < told_length) { printf("CUT APPENDED %ld of %ld bytes\n", own, told_length); bad++; }
    DIR *d = opendir("small");
    for (struct dirent *e; d && (e = readdir(d));) {
        char name[300];
        if (e->d_name[0] == '.') continue;
        snprintf(name, sizeof name, "small/%s", e->d_name);
        unsigned id = strtoul(e->d_name, 0, 16);
        own = look(name, id, 0, &size);
        if (own < 0) { printf("CUT UNREADABLE %s\n", name); bad++; }
        else if (own == (id % 50 ? 1 + id * 13 % 60 : PARTS) * PART) whole++;
        else if (own) partial++;
        else empty++;
    }
    if (d) closedir(d);
    printf("linux_power_cut: %s gen %u, small files: %ld whole, %ld partial, %ld without data\n",
           bad ? "FAILED" : "PASS", gen, whole, partial, empty);
    return bad != 0;
}

int main(int argc, char **argv) {
    if (argc < 3) return 2;
    mkdir(argv[2], 0700);
    if (chdir(argv[2])) return perror(argv[2]), 1;
    if (argc == 5) return check(strtoul(argv[3], 0, 0), strtol(argv[4], 0, 0));
    if (system("rm -rf small")) return 1;
    mkdir("small", 0700);
    /* Free space with the data of a deleted file. */
    fill(3, 0, PARTS);
    int fd = open("old", O_CREAT | O_WRONLY | O_TRUNC, 0600);
    long size = 0;
    for (; size < 1500l << 20; size += sizeof data) if (write(fd, data, sizeof data) != sizeof data) break;
    fsync(fd);
    close(fd);
    unlink("old");
    sync();
    printf("CUT filled %ld MiB\n", size >> 20);
    fflush(stdout);
    unsigned id = (unsigned)getpid() << 16 & 0x3fffffff;
    if (!fork()) replace();
    if (!fork()) append();
    if (!fork()) unpack(id | 0x40000000);
    unpack(id | 0x80000000);
}
