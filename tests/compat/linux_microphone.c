// Ask for the microphone as lxe-sound does, then listen for the tone of the test.
//   microphone          ask as the user that runs this
//   microphone child    ask in a child process
//   microphone UID      give up root for this user first, without lxe-user
//   microphone later GO ANSWER
//                       go on in the background, ask once the file GO exists
#define _GNU_SOURCE
#include <fcntl.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

enum { PCM = 0x41595043, ASK = 3, READ, END };

static int listen_for_tone(void) {
    printf("microphone: uid %d asks\n", (int)geteuid());
    fflush(stdout);
    if (syscall(PCM, ASK) != 0) {
        puts("microphone: nobody can be asked");
        return 2;
    }
    int16_t frames[1024 * 2];
    int loud = 0;
    for (int i = 0; i < 4000 && loud < 4800; ++i) {
        long n = syscall(PCM, READ, frames, 1024);
        if (n < 0) {
            puts("microphone: refused");
            return 3;
        }
        for (long at = 0; at < n; ++at) loud += abs(frames[at * 2]) > 5000;
        nanosleep(&(struct timespec){.tv_nsec = 5000000}, NULL);
    }
    syscall(PCM, END);
    puts(loud >= 4800 ? "microphone: heard the tone" : "microphone: silence");
    return loud >= 4800 ? 0 : 4;
}

static int ask_later(const char *go, const char *answer) {
    if (fork()) return 0;
    setsid();
    signal(SIGHUP, SIG_IGN);
    signal(SIGTERM, SIG_IGN);
    int out = open(answer, O_CREAT | O_TRUNC | O_WRONLY, 0600);
    if (out < 0 || dup2(out, 1) < 0 || dup2(out, 2) < 0) return 1;
    puts("microphone: waits");
    fflush(stdout);
    while (access(go, F_OK)) nanosleep(&(struct timespec){.tv_nsec = 200000000}, NULL);
    return listen_for_tone();
}

int main(int argc, char **argv) {
    if (argc == 4 && !strcmp(argv[1], "later")) return ask_later(argv[2], argv[3]);
    if (argc == 2 && !strcmp(argv[1], "child")) {
        pid_t child = fork();
        int status = 0;
        if (child == 0) {
            int result = listen_for_tone();
            fflush(stdout);
            _exit(result);
        }
        return child < 0 || waitpid(child, &status, 0) != child || !WIFEXITED(status) ? 1 : WEXITSTATUS(status);
    }
    if (argc == 2) {
        unsigned id = (unsigned)strtoul(argv[1], NULL, 10);
        if (!id || setresgid(id, id, id) || setresuid(id, id, id)) return 1;
    }
    return listen_for_tone();
}
