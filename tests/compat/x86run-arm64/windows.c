/* The timed parts as a Windows program without a runtime of its own. Built for
 * x64 and x86 it shows what the translator of Windows does with the same
 * code, and built for ARM64 what the processor does. See windows.py. */
#include <stddef.h>
#include "tasks.h"
int printf(const char *format, ...);
void *memset(void *to, int value, size_t size);
void exit(int code);
__declspec(dllimport) int __stdcall QueryPerformanceCounter(u64 *);
__declspec(dllimport) int __stdcall QueryPerformanceFrequency(u64 *);
#include "times.h"
int _fltused;

static double now(void) {
    u64 ticks, second;
    QueryPerformanceCounter(&ticks), QueryPerformanceFrequency(&second);
    return ticks * 1e3 / second;
}

void mainCRTStartup(void) {
    static struct task task;
    for (int i = 0; i < PARTS; i++) {
        double times[REPEATS];
        for (int again = 0; again < REPEATS; again++) {
            memset(&task, 0, sizeof task);
            task.rounds = ROUNDS;
            double begin = now();
            part(&task, i);
            times[again] = now() - begin;
        }
        tell(sizeof(void *) == 4 ? "x86" : NAME, i, times);
    }
    exit(0);
}
