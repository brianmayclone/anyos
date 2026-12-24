/* Several threads append records to one file, each through its own O_APPEND
 * descriptor. No record may be lost, torn or written over another one. */
#define _GNU_SOURCE
#include <fcntl.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
enum { WRITERS = 4, RECORDS = 3000, ROUNDS = 6 };
static const char *name; static int size, failed;
static void *writer(void *arg) {
    int id = (int)(long)arg, fd = open(name, O_WRONLY | O_APPEND);
    char *rec = malloc(size);
    for (int i = 0; i < RECORDS; i++) {
        memset(rec, 'a' + id, size); int n = snprintf(rec, size, "%d %05d ", id, i); rec[n] = 'a' + id; rec[size - 1] = '\n';
        if (write(fd, rec, size) != size) { perror("write"); failed = 1; }
    }
    close(fd); free(rec); return 0;
}
int main(int argc, char **argv) {
    name = argc > 1 ? argv[1] : "/var/tmp/append-apart";
    for (int round = 0; round < ROUNDS; round++) {
        size = round % 2 ? 700 : 64;
        unlink(name); close(open(name, O_CREAT | O_WRONLY, 0600));
        pthread_t t[WRITERS];
        for (long i = 0; i < WRITERS; i++) pthread_create(&t[i], 0, writer, (void *)i);
        for (int i = 0; i < WRITERS; i++) pthread_join(t[i], 0);
        int fd = open(name, O_RDONLY), good = 0, bad = 0, next[WRITERS] = {0}; char *rec = malloc(size);
        for (int n; (n = read(fd, rec, size)) > 0;) {
            int id = -1, i = -1;
            if (n == size && sscanf(rec, "%d %d ", &id, &i) == 2 && id >= 0 && id < WRITERS && i == next[id] && rec[size - 1] == '\n' && rec[size - 2] == 'a' + id) next[id]++, good++; else bad++;
        }
        printf("append round %d size %d: %d good, %d bad of %d\n", round, size, good, bad, WRITERS * RECORDS);
        if (good != WRITERS * RECORDS || bad) failed = 1;
        close(fd); free(rec);
    }
    unlink(name); printf("linux_append_apart: %s\n", failed ? "FAIL" : "PASS"); return failed;
}
