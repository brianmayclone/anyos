/* SPDX-License-Identifier: MIT
 * Guest test of the helpers below the NVIDIA cores. */
#include "../../drivers/gpu/nvidia/rm/port.h"

static int failed;
static void check(int ok, const char *what)
{
	if (!ok) {
		failed = 1;
		say("MODTEST failed: %s", what);
	}
}
#define TEXT(expected, ...) do {                                          \
		char t[80];                                                \
		int n = print(t, sizeof t, __VA_ARGS__);                   \
		check(!strcmp(t, expected) && n == (int)strlen(expected), expected); \
	} while (0)

static void text(void)
{
	char small[5];
	TEXT("0x0000beef|1a|0X2B", "0x%08x|%x|%#X", 0xbeef, 0x1a, 0x2b);
	TEXT("-5|   -5|-5   |-0005|+7", "%d|%5d|%-5d|%05d|%+d", -5, -5, -5, -5, 7);
	TEXT("18446744073709551615|-1", "%llu|%lld", ~0ull, -1ll);
	TEXT("abc|  ab|ab  |(null)", "%s|%4.2s|%-4s|%s", "abc", "abc", "ab", (char *)0);
	TEXT("255|-1|7|%", "%hhu|%hhd|%zu|%%", 255, 255, (size_t)7);
	TEXT("0x10|c|  042", "%p|%c|%5.3d", (void *)16, 'c', 42);
	check(print(small, sizeof small, "%s", "truncated") == 9 && !strcmp(small, "trun"), "short buffer");
	char move[] = "0123456789";
	memmove(move + 2, move, 5);
	check(!strcmp(move, "0101234789"), "overlap up");
	memmove(move, move + 2, 5);
	check(!strcmp(move, "0123434789"), "overlap down");
}

enum { WORKERS = 6, ROUNDS = 3000 };
static struct rwlock rw;
static struct spin spin;
static struct ak_semaphore *done;
static volatile int inside, writers, violations, counted;
static volatile uint64_t writes;
static void worker(void *arg)
{
	int me = (int)(uintptr_t)arg;
	for (int i = 0; i < ROUNDS; i++) {
		if (i % 4 == me % 4) {
			rw_write(&rw, 1);
			if (__atomic_add_fetch(&writers, 1, __ATOMIC_SEQ_CST) != 1 || inside)
				violations++;
			writes++;
			__atomic_sub_fetch(&writers, 1, __ATOMIC_SEQ_CST);
			rw_write_done(&rw);
		} else if (rw_read(&rw, i & 1)) {
			__atomic_add_fetch(&inside, 1, __ATOMIC_SEQ_CST);
			if (writers)
				violations++;
			__atomic_sub_fetch(&inside, 1, __ATOMIC_SEQ_CST);
			rw_read_done(&rw);
		}
		uint64_t flags = spin_lock(&spin);
		counted++;
		check(!may_sleep(), "sleep under a spinlock");
		spin_unlock(&spin, flags);
	}
	ak_up(done);
}
static void locks(void)
{
	done = ak_semaphore_new(0);
	check(rw_init(&rw), "lock setup");
	for (int i = 0; i < WORKERS; i++)
		check(ak_thread(worker, (void *)(uintptr_t)i), "worker");
	int finished = 0;
	while (finished < WORKERS && ak_down(done, 10000000))
		finished++;
	check(finished == WORKERS, "all workers finish");
	check(!violations && writes == WORKERS * ROUNDS / 4, "exclusive writers");
	check(counted == WORKERS * ROUNDS, "spinlock count");
	check(may_sleep() && !in_isr(), "thread context");
	check(rw_read(&rw, 0) && rw_read(&rw, 0) && !rw_write(&rw, 0), "readers share");
	rw_read_done(&rw);
	rw_read_done(&rw);
	check(rw_write(&rw, 0) && !rw_read(&rw, 0), "writer excludes");
	rw_write_done(&rw);
}

static struct queue queue;
static volatile unsigned order, mistakes;
static void step(void *arg)
{
	if (order++ != (unsigned)(uintptr_t)arg)
		mistakes++;
}
static volatile uint64_t fired[3];
static volatile unsigned turns, turn[3];
static void fire(void *arg)
{
	turn[(uintptr_t)arg] = ++turns;
	fired[(uintptr_t)arg] = ak_time_ns();
}
static void slow(void *arg)
{
	ak_sleep_us(20000);
	fire(arg);
}
static void queues_and_timers(void)
{
	static struct item items[500];
	check(queue_init(&queue) && timers_init(), "queue setup");
	for (unsigned i = 0; i < 500; i++) {
		items[i] = (struct item){ .run = step, .arg = (void *)(uintptr_t)i };
		queue_put(&queue, &items[i]);
	}
	queue_flush(&queue);
	check(order == 500 && !mistakes, "queue order");

	static struct timer t[3];
	uint64_t start = ak_time_ns();
	for (unsigned i = 0; i < 3; i++)
		t[i] = (struct timer){ .run = i == 2 ? slow : fire, .arg = (void *)(uintptr_t)i };
	timer_start(&t[0], 30000000);
	timer_start(&t[1], 10000000);
	/* A busy host can hold up the thread of the timers. Both may then run late,
	 * and at the same reading of the clock, but never early or swapped. */
	while ((!fired[0] || !fired[1]) && ak_time_ns() - start < 5000000000ull)
		ak_sleep_us(1000);
	check(fired[0] && fired[1], "timers run");
	check(turn[1] == 1 && turn[0] == 2, "timer order");
	check(fired[1] - start >= 10000000 && fired[0] - start >= 30000000, "timer not early");
	timer_start(&t[0], 20000000);
	timer_stop(&t[0]);
	uint64_t before = fired[0];
	ak_sleep_us(40000);
	check(fired[0] == before, "stopped timer");
	timer_start(&t[2], 1);
	while (t[2].due)
		ak_sleep_us(100);
	timer_stop(&t[2]);
	check(fired[2] != 0, "stop waits for the callback");
}

int anyos_module_init(void)
{
	text();
	locks();
	queues_and_timers();
	say(failed ? "MODTEST FAIL" : "MODTEST PASS");
	return failed;
}
