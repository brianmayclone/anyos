// swap SECONDS FOLDER...: writes into the temporary files of an installation
// that another account runs. See tests/compat/mxe_private.py.
#include <dirent.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

enum { AT = 32 << 20, LEN = 4096 };

int main(int argc, char **argv) {
    if (argc < 3) return 2;
    static char other[LEN], path[1024];
    memset(other, 'B', LEN);
    int seen = 0, written = 0;
    printf("SWAP starts\n");
    fflush(stdout);
    for (time_t end = time(0) + atoi(argv[1]); time(0) < end; usleep(2000)) {
        for (int i = 2; i < argc; i++) {
            DIR *all = opendir(argv[i]);
            if (!all) continue;
            for (struct dirent *one; (one = readdir(all));) {
                if (!strstr(one->d_name, "package-") && !strstr(one->d_name, "get-")) continue;
                seen++;
                snprintf(path, sizeof path, "%s/%s", argv[i], one->d_name);
                struct stat st;
                int fd = open(path, O_RDWR);
                if (fd < 0) continue;
                // Before this the installation would write over it.
                if (!fstat(fd, &st) && st.st_size > AT + LEN) written += pwrite(fd, other, LEN, AT) == LEN;
                close(fd);
            }
            closedir(all);
        }
    }
    printf("SWAP seen %d written %d.\n", seen, written);
    return 0;
}
