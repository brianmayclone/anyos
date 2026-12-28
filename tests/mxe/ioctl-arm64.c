// Darwin ARM64 passes the optional ioctl pointer on the stack.
// Node's libuv uses FIONBIO when opening pipes and sockets.
#include <fcntl.h>
#include <stdio.h>
#include <sys/ioctl.h>
#include <unistd.h>

int main(void) {
    int fd[2], on = 1, off = 0, pending = -1;
    if (pipe(fd)) return 1;
    if (ioctl(fd[0], FIONBIO, &on)) return 2;
    int flags = fcntl(fd[0], F_GETFL);
    if (flags < 0 || !(flags & O_NONBLOCK)) return 3;
    if (write(fd[1], "42", 2) != 2) return 4;
    if (ioctl(fd[0], FIONREAD, &pending) || pending != 2) return 5;
    if (ioctl(fd[0], FIONBIO, &off)) return 6;
    flags = fcntl(fd[0], F_GETFL);
    if (flags < 0 || (flags & O_NONBLOCK)) return 7;
    close(fd[0]);
    close(fd[1]);
    puts("MXE ARM64 ioctl OK");
    return 0;
}
