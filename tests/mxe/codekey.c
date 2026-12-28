// A Linux program that wants the key for the kept translation of a Mac program.
// It knocks at the door of every process for SECONDS. Of a socket for others
// the kernel says EACCES, where there is none ECONNREFUSED.
#include <errno.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/un.h>
#include <time.h>
#include <unistd.h>

int main(int argc, char **argv) {
    int refused = 0, got = 0;
    const time_t end = time(NULL) + (argc > 1 ? atoi(argv[1]) : 20);
    printf("CODEKEY starts\n");
    fflush(stdout);
    while (time(NULL) < end) {
        for (int process = 1; process < 40000; process++) {
            struct sockaddr_un to = {.sun_family = AF_UNIX};
            const int n = snprintf(to.sun_path + 1, sizeof to.sun_path - 1, "mxe-%d-code", process);
            const int fd = socket(AF_UNIX, SOCK_STREAM, 0);
            if (connect(fd, (struct sockaddr *)&to, offsetof(struct sockaddr_un, sun_path) + 1 + n) == 0) got++;
            else if (errno == EACCES) refused++;
            close(fd);
        }
        usleep(20000);
    }
    printf("CODEKEY refused %d got %d.\n", refused, got);
    return 0;
}
