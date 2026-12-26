/* Program whose memory a debugger watches: writes of the program itself, of
 * another thread, of the kernel, and at the entry of a system call. */
#include <pthread.h>
#include <stdio.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <unistd.h>

struct point { long x, y; };

static volatile int total, finish;
static volatile int shared;
static volatile int delivered;
static volatile unsigned short selector;
static struct point place;
static volatile long counters[6];

static void *spin(void *arg)
{
    while (!finish)
        (*(volatile long *)arg)++;
    return 0;
}

static void *writer(void *arg)
{
    usleep(20000);
    shared = 5;
    return arg;
}

__attribute__((noinline)) static void add(int n)
{
    total += n;
}

/* The processor reports the read of `selector` one instruction late, so in the
 * first instruction of the kernel. RSP may then hold anything. */
__attribute__((noinline)) static long late_syscall(unsigned long stack)
{
    long result = SYS_getppid;
    asm volatile("mov %%rsp, %%r12\n mov %2, %%rsp\n mov %1, %%ss\n syscall\n mov %%r12, %%rsp"
                 : "+a"(result) : "m"(selector), "r"(stack) : "rcx", "r11", "r12", "memory");
    return result;
}

__attribute__((noinline)) static long late_interrupt(void)
{
    long result = 64; /* getppid of i386 */
    asm volatile("mov %1, %%ss\n int $0x80" : "+a"(result) : "m"(selector) : "r8", "r9", "r10", "r11", "memory");
    return result;
}

__attribute__((noinline)) static void mark(int n)
{
    asm volatile("" : : "r"(n));
}

int main(void)
{
    pthread_t threads[6], other;
    asm volatile("mov %%ss, %0" : "=m"(selector));
    for (int i = 0; i < 6; i++)
        pthread_create(&threads[i], 0, spin, (void *)&counters[i]);

    add(1);
    add(0); /* The same value again */
    add(2);
    mark(1);

    pthread_create(&other, 0, writer, 0);
    pthread_join(other, 0);
    mark(2);

    int ends[2], value = 77;
    pipe(ends);
    write(ends[1], &value, sizeof value);
    read(ends[0], (void *)&delivered, sizeof delivered);
    mark(3);

    long parent = getppid(), wrong = 0;
    wrong += late_syscall((unsigned long)__builtin_frame_address(0) - 4096) != parent;
    wrong += late_syscall(0xffffffff80200000) != parent;
    wrong += late_syscall(16) != parent;
    /* anyOS has this gate only for 32-bit programs. */
    long answer = (int)late_interrupt();
    wrong += answer != parent && answer != -38;
    mark(4);

    /* The child has a copy that nobody watches. */
    pid_t child = fork();
    if (child == 0) {
        total = 100;
        _exit(total == 100 ? 7 : 8);
    }
    int status = 0;
    waitpid(child, &status, 0);
    place.y = 9;
    finish = 1;
    for (int i = 0; i < 6; i++)
        pthread_join(threads[i], 0);
    printf("total %d wrong %ld child %d\n", total, wrong, WEXITSTATUS(status));
    return total == 3 && !wrong && WEXITSTATUS(status) == 7 && place.y == 9 ? 42 : 1;
}
