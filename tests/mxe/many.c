// many FOLDER COUNT: empty files in folders of 1000 each. For measuring what is
// done for every file, see tests/compat/mxe_private.py.
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/stat.h>
#include <unistd.h>

int main(int argc, char **argv) {
    if (argc != 3) return 2;
    char path[1024];
    if (mkdir(argv[1], 0755) && errno != EEXIST) return perror(argv[1]), 1;
    for (int i = 0, n = atoi(argv[2]); i < n; i++) {
        snprintf(path, sizeof path, "%s/%d", argv[1], i / 1000);
        if (i % 1000 == 0 && mkdir(path, 0755) && errno != EEXIST) return perror(path), 1;
        snprintf(path, sizeof path, "%s/%d/%d", argv[1], i / 1000, i);
        int fd = open(path, O_CREAT | O_WRONLY, 0644);
        if (fd < 0) return perror(path), 1;
        close(fd);
    }
    printf("many: %s files\n", argv[2]);
    return 0;
}
