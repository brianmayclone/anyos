/*
 * Copyright (c) 2026 Christian Moeller
 * SPDX-License-Identifier: MIT
 *
 * All threads of a program share the end of its heap, also those that start
 * while another thread moves it. Nobody may get memory that somebody else has.
 */
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>

#define STARTERS 4
#define EACH 1500
#define MOST 400000
#define PIECE 16

extern long _syscall(long num, long a1, long a2, long a3, long a4, long a5);
#define SYS_SET_SERIAL_VERBOSE 283

static char *pieces[MOST];
static volatile int count, done;

static void take(void) {
    int i = __sync_fetch_and_add(&count, 1);
    if (i < MOST) pieces[i] = sbrk(PIECE);
}
static void *once(void *x) {
    take();
    return x;
}
static void *grow(void *x) {
    while (!done && count < MOST - STARTERS * EACH - 8) take();
    return x;
}
static void *start(void *x) {
    for (int i = 0; i < EACH; i++) {
        pthread_t thread;
        if (pthread_create(&thread, NULL, once, NULL) == 0) pthread_join(thread, NULL);
    }
    return x;
}
static int order(const void *a, const void *b) {
    const char *x = *(char *const *)a, *y = *(char *const *)b;
    return x < y ? -1 : x > y;
}

int main(void) {
    _syscall(SYS_SET_SERIAL_VERBOSE, 1, 0, 0, 0, 0);
    pthread_t growers[2], starters[STARTERS];
    for (int i = 0; i < 2; i++) pthread_create(&growers[i], NULL, grow, NULL);
    for (int i = 0; i < STARTERS; i++) pthread_create(&starters[i], NULL, start, NULL);
    for (int i = 0; i < STARTERS; i++) pthread_join(starters[i], NULL);
    done = 1;
    for (int i = 0; i < 2; i++) pthread_join(growers[i], NULL);

    int n = count < MOST ? count : MOST, twice = 0, failed = 0;
    qsort(pieces, n, sizeof *pieces, order);
    for (int i = 0; i < n; i++) {
        failed += pieces[i] == (char *)-1 || !pieces[i];
        if (i) twice += pieces[i] < pieces[i - 1] + PIECE;
    }
    char text[120];
    int bytes = snprintf(text, sizeof text, "CLIENT %d pieces, %d given twice, %d refused\nCLIENT %s\n", n, twice, failed,
                         twice || failed ? "FAIL" : "PASS");
    write(1, text, bytes);
    for (;;) sleep(1);
}
