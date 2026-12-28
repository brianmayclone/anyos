/* Repeats each part and tells the middle and the range of the times. */
#pragma once
#include "tasks.h"

enum { REPEATS = 15, ROUNDS = 10000000 };
static const char *const part_names[PARTS] = {
    "primes", "integers", "floating point", "ring of pointers", "loads and stores", "loads", "stores", "unaligned", "empty loop",
};

static void sort(double *times) {
    for (int i = 1; i < REPEATS; i++)
        for (int j = i; j && times[j] < times[j - 1]; j--) {
            double swap = times[j];
            times[j] = times[j - 1], times[j - 1] = swap;
        }
}

static void tell(const char *side, int number, double *times) {
    sort(times);
    printf("%-10s %-17s %7.2f ms, %.2f to %.2f\n", side, part_names[number], times[REPEATS / 2], times[0], times[REPEATS - 1]);
}
