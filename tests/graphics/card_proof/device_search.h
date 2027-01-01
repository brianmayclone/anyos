// SPDX-License-Identifier: MIT
// Finds out which parts of a request make it fail. The request is a list of parts that
// can be left out, and `ask` makes it again with some of them and returns the answer.
#ifndef DEVICE_SEARCH_H
#define DEVICE_SEARCH_H
#include <stdbool.h>
#include <string.h>

enum { MOST_PARTS = 512 };
typedef struct {
    int count, bad;                                // parts, and the answer that is looked for
    int (*ask)(void *data, const bool *with);      // one request, with[i]: part i is in it
    bool (*time_left)(void *data);                 // no: the search ends where it is
    void *data;
} Search;

// Leaves out parts of `with` as long as the answer stays bad. What remains is needed for it:
// without any single one of them the answer changes. false: no time left, more may go.
static bool smallest(const Search *s, bool *with) {
    for (int step = s->count;; step = step > 1 ? (step + 1) / 2 : 1) {
        bool smaller = false;
        for (int from = 0; from < s->count; from += step) {
            bool without[MOST_PARTS], any = false;
            memcpy(without, with, sizeof without);
            for (int i = from; i < from + step && i < s->count; i++) any |= without[i], without[i] = false;
            if (!any) continue;
            if (!s->time_left(s->data)) return false;
            if (s->ask(s->data, without) == s->bad) memcpy(with, without, sizeof without), smaller = true;
        }
        if (step == 1 && !smaller) return true;
    }
}
#endif
