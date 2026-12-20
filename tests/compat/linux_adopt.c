// cc -O2 -static linux_adopt.c -o checkadopt
#include <assert.h>
#include <signal.h>
#include <stdio.h>
#include <sys/wait.h>
#include <unistd.h>

int main(void) {
    int ready[2], gate[2], status;
    char byte;
    assert(pipe(ready) == 0 && pipe(gate) == 0);
    pid_t launcher = fork();
    assert(launcher >= 0);
    if (!launcher) {
        close(ready[0]);
        close(gate[1]);
        pid_t service = fork();
        assert(service >= 0);
        if (service) {
            for (;;) pause();
        }
        assert(write(ready[1], "r", 1) == 1);
        assert(read(gate[0], &byte, 1) == 1);
        assert(getppid() != launcher);
        assert(write(ready[1], "a", 1) == 1);
        _exit(0);
    }
    close(ready[1]);
    close(gate[0]);
    assert(read(ready[0], &byte, 1) == 1 && byte == 'r');
    assert(kill(launcher, SIGKILL) == 0);
    assert(waitpid(launcher, &status, 0) == launcher);
    assert(WIFSIGNALED(status) && WTERMSIG(status) == SIGKILL);
    signal(SIGPIPE, SIG_IGN);
    assert(write(gate[1], "g", 1) == 1);
    assert(read(ready[0], &byte, 1) == 1 && byte == 'a');
    puts("Linux launcher adoption passed");
    return 0;
}
