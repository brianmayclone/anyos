/* Many processes of one large program (#2194). VS Code starts a dozen
 * copies of a 220 MiB executable. Its unchanged file pages must exist once
 * in memory, while writes stay private to the process making them. */
#define _GNU_SOURCE
#include <errno.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/wait.h>
#include <unistd.h>

#define TEXT_PAGES 16384 /* 64 MiB */
#define DATA_PAGES 1024  /* 4 MiB */
#define COPIES 12
#define PAGE 4096

/* Each page is different. A mixed-up page is therefore always noticed. */
__asm__(".section .rodata\n.balign 4096\n.globl big_text\nbig_text:\n"
        ".set i, 0\n.rept 16384\n.quad i + 0x1111000000\n.fill 511, 8, i\n.set i, i + 1\n.endr\n"
        ".data\n.balign 4096\n.globl big_data\nbig_data:\n"
        ".set i, 0\n.rept 1024\n.quad i + 0x2222000000\n.fill 511, 8, i\n.set i, i + 1\n.endr\n"
        /* A partly filled last page, followed by zeroed memory. */
        ".quad 0x33330000\n.text\n");
extern const volatile unsigned long big_text[];
extern volatile unsigned long big_data[];
static volatile unsigned long zeroed[3 * PAGE / 8];

static long available_kb(void) {
    char line[128];
    long kb = -1;
    FILE *f = fopen("/proc/meminfo", "r");
    while (f && fgets(line, sizeof line, f))
        if (sscanf(line, "MemFree: %ld", &kb) == 1) break;
    if (f) fclose(f);
    return kb;
}

static int intact(void) {
    for (long i = 0; i < TEXT_PAGES; i++)
        if (big_text[i * 512] != 0x1111000000 + i || big_text[i * 512 + 511] != (unsigned long)i) return 10;
    for (long i = 0; i < DATA_PAGES; i++)
        if (big_data[i * 512] != 0x2222000000 + i || big_data[i * 512 + 511] != (unsigned long)i) return 11;
    if (big_data[DATA_PAGES * 512] != 0x33330000) return 12;
    for (unsigned i = 0; i < sizeof zeroed / 8; i++)
        if (zeroed[i]) return 13;
    return 0;
}

static int copy(int id, int ready, int go) {
    char c = 1;
    int rc = intact();
    if (rc) return rc;
    /* Private write to shared file pages, by the user and by the kernel. */
    for (int i = id; i < DATA_PAGES; i += 64) big_data[i * 512 + 1] = 0xabc000 + id;
    int fds[2];
    long value = 0xdef000 + id;
    if (pipe(fds) || write(fds[1], &value, 8) != 8 || read(fds[0], (void *)&big_data[2], 8) != 8) return 14;
    if (write(ready, &c, 1) != 1 || read(go, &c, 1) != 1) return 15;
    for (int i = 0; i < DATA_PAGES; i++) {
        unsigned long want = i % 64 == id ? 0xabc000 + (unsigned long)id : (unsigned long)i;
        if (big_data[i * 512 + 1] != want) return 16;
    }
    if (big_data[2] != (unsigned long)value) return 17;
    /* Constants stay read-only: the write must raise SIGSEGV. */
    int status, pid = fork();
    if (!pid) {
        signal(SIGSEGV, SIG_DFL);
        *(volatile unsigned long *)big_text = 1;
        _exit(0);
    }
    if (pid < 0 || waitpid(pid, &status, 0) != pid) return 18;
    if (!WIFSIGNALED(status) || WTERMSIG(status) != SIGSEGV) return 19;
    return big_text[0] == 0x1111000000 ? 0 : 20;
}

int main(int argc, char **argv) {
    if (argc == 4) return copy(atoi(argv[1]), atoi(argv[2]), atoi(argv[3]));
    int ready[2], go[2], pids[COPIES], rc = intact();
    if (rc) return printf("linux_exec_shared: FAIL own image %d\n", rc), 1;
    if (pipe(ready) || pipe(go)) return 2;
    long before = available_kb();
    for (int i = 0; i < COPIES; i++) {
        if (!(pids[i] = fork())) {
            char id[12], r[12], g[12];
            sprintf(id, "%d", i); sprintf(r, "%d", ready[1]); sprintf(g, "%d", go[0]);
            close(ready[0]); close(go[1]);
            execl("/proc/self/exe", argv[0], id, r, g, NULL);
            _exit(100 + (errno == ENOMEM));
        }
        if (pids[i] < 0) return 3;
    }
    close(ready[1]);
    char c;
    int started = 0;
    while (started < COPIES && read(ready[0], &c, 1) == 1) started++;
    long used = before - available_kb();
    if (write(go[1], "............", COPIES) != COPIES) return 4;
    int bad = started != COPIES;
    for (int i = 0; i < COPIES; i++) {
        int status;
        if (waitpid(pids[i], &status, 0) != pids[i] || status) {
            printf("copy %d: status %#x\n", i, status);
            bad = 1;
        }
    }
    /* Separate copies of the file would need more than 800 MiB. Stacks,
     * page tables and written pages stay far below a quarter of that. */
    if (before < 0 || used > 256 * 1024) bad = 1;
    rc = intact();
    printf("linux_exec_shared: %s started=%d/%d used=%ld KiB image=%d\n",
           bad || rc ? "FAIL" : "PASS", started, COPIES, used, rc);
    return bad || rc;
}
