/* Program to try a debugger on: threads, a child, a caught fault. */
#include <pthread.h>
#include <setjmp.h>
#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>

struct point { int x, y; const char *name; };

static volatile int ready, finish;
static volatile long counter;
static sigjmp_buf back;
static double ratio = 1.5;

__attribute__((noinline)) int compute(int a, int b)
{
    struct point p = { a, b, "corner" };
    int sum = 0;
    for (int i = 0; i < 3; i++)
        sum += p.x * i + p.y;
    return sum + (int)(ratio * 2);
}

static void *spin(void *arg)
{
    ready = 1;
    while (!finish)
        counter++;
    return arg;
}

static void *nap(void *arg)
{
    while (!finish)
        usleep(20000);
    return arg;
}

static void caught(int sig)
{
    (void)sig;
    siglongjmp(back, 1);
}

int main(int argc, char **argv)
{
    pthread_t a, b;
    pthread_create(&a, 0, spin, 0);
    pthread_create(&b, 0, nap, 0);
    while (!ready)
        usleep(1000);

    /* For attaching: run until the test sets `finish` or ends the program. */
    while (argc > 1 && !strcmp(argv[1], "loop") && !finish) {
        compute(1, 2);
        usleep(1000);
    }

    int first = compute(argc, 10);
    /* The breakpoint in compute() must not exist in the child. */
    pid_t child = fork();
    if (child == 0)
        _exit(compute(1, 2) == 12 ? 7 : 8);
    int status = 0;
    waitpid(child, &status, 0);
    int second = compute(first, WEXITSTATUS(status));

    signal(SIGSEGV, caught);
    if (!sigsetjmp(back, 1))
        *(volatile int *)16 = 1;
    finish = 1;
    pthread_join(a, 0);
    pthread_join(b, 0);
    printf("child %d second %d arg %s\n", WEXITSTATUS(status), second, argc > 1 ? argv[1] : "-");
    return 42;
}
