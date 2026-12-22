/* SPDX-License-Identifier: MIT
 * Text, locks, queues and timers for the NVIDIA driver cores. */
#include "port.h"

/* ---- memory and text ---- */

void *memcpy(void *to, const void *from, size_t n)
{
	void *start = to;
	__asm__ volatile("rep movsb" : "+D"(to), "+S"(from), "+c"(n) :: "memory");
	return start;
}
void *memmove(void *to, const void *from, size_t n)
{
	if ((uintptr_t)to - (uintptr_t)from >= n)
		return memcpy(to, from, n);
	char *d = (char *)to + n - 1;
	const char *s = (const char *)from + n - 1;
	__asm__ volatile("std; rep movsb; cld" : "+D"(d), "+S"(s), "+c"(n) :: "memory");
	return to;
}
void *memset(void *to, int value, size_t n)
{
	void *start = to;
	__asm__ volatile("rep stosb" : "+D"(to), "+c"(n) : "a"(value) : "memory");
	return start;
}
int memcmp(const void *a, const void *b, size_t n)
{
	const unsigned char *x = a, *y = b;
	for (; n; n--, x++, y++)
		if (*x != *y)
			return *x - *y;
	return 0;
}
size_t strlen(const char *s)
{
	size_t n = 0;
	while (s[n])
		n++;
	return n;
}
int strcmp(const char *a, const char *b)
{
	for (; *a && *a == *b; a++, b++)
		;
	return (unsigned char)*a - (unsigned char)*b;
}

struct out { char *at, *end; size_t length; };
static void put(struct out *o, char c)
{
	if (o->at < o->end)
		*o->at++ = c;
	o->length++;
}
static void fill(struct out *o, char c, int n)
{
	while (n-- > 0)
		put(o, c);
}
int format(char *buf, size_t size, const char *f, va_list ap)
{
	struct out o = { buf, size ? buf + size - 1 : buf, 0 };
	for (; *f; f++) {
		if (*f != '%') {
			put(&o, *f);
			continue;
		}
		int zero = 0, left = 0, alt = 0, width = 0, precision = -1, wide = 0;
		char sign = 0;
		for (f++;; f++) {
			if (*f == '0') zero = 1;
			else if (*f == '-') left = 1;
			else if (*f == '#') alt = 1;
			else if (*f == '+' || (*f == ' ' && !sign)) sign = *f;
			else break;
		}
		if (*f == '*') {
			width = va_arg(ap, int);
			if (width < 0) {
				left = 1;
				width = -width;
			}
			f++;
		} else while (*f >= '0' && *f <= '9')
			width = width * 10 + *f++ - '0';
		if (*f == '.') {
			precision = 0;
			if (*++f == '*') {
				precision = va_arg(ap, int);
				f++;
			} else while (*f >= '0' && *f <= '9')
				precision = precision * 10 + *f++ - '0';
		}
		for (;; f++) {
			if (*f == 'l' || *f == 'z' || *f == 't' || *f == 'j') wide = 1;
			else if (*f == 'h') wide--;
			else break;
		}
		unsigned base = 10;
		uint64_t v;
		const char *prefix = "";
		switch (*f) {
		case 0:
			f--;
			continue;
		case 'c':
			fill(&o, ' ', left ? 0 : width - 1);
			put(&o, (char)va_arg(ap, int));
			fill(&o, ' ', left ? width - 1 : 0);
			continue;
		case 's': {
			const char *s = va_arg(ap, const char *);
			int n = 0;
			if (!s)
				s = "(null)";
			while ((precision < 0 || n < precision) && s[n])
				n++;
			fill(&o, ' ', left ? 0 : width - n);
			for (int i = 0; i < n; i++)
				put(&o, s[i]);
			fill(&o, ' ', left ? width - n : 0);
			continue;
		}
		case 'd': case 'i': {
			int64_t s = wide > 0 ? va_arg(ap, int64_t) : va_arg(ap, int);
			if (wide == -1) s = (short)s;
			if (wide <= -2) s = (signed char)s;
			prefix = s < 0 ? "-" : sign == '+' ? "+" : sign ? " " : "";
			v = s < 0 ? -(uint64_t)s : (uint64_t)s;
			break;
		}
		case 'p':
			alt = wide = 1;
			__attribute__((fallthrough));
		case 'x': case 'X':
			base = 16;
			__attribute__((fallthrough));
		case 'o':
			if (base == 10) base = 8;
			__attribute__((fallthrough));
		case 'u':
			v = wide > 0 ? va_arg(ap, uint64_t) : va_arg(ap, unsigned);
			if (wide == -1) v = (unsigned short)v;
			if (wide <= -2) v = (unsigned char)v;
			if (alt && base == 16 && (v || *f == 'p'))
				prefix = *f == 'X' ? "0X" : "0x";
			break;
		default:
			put(&o, *f);
			continue;
		}
		char digits[24];
		int n = 0;
		for (; v || !n; v /= base)
			digits[n++] = (*f == 'X' ? "0123456789ABCDEF" : "0123456789abcdef")[v % base];
		int zeros = precision > n ? precision - n : 0;
		int space = width - n - zeros - (int)strlen(prefix);
		if (zero && !left && precision < 0 && space > 0) {
			zeros = space;
			space = 0;
		}
		fill(&o, ' ', left ? 0 : space);
		while (*prefix)
			put(&o, *prefix++);
		fill(&o, '0', zeros);
		while (n)
			put(&o, digits[--n]);
		fill(&o, ' ', left ? space : 0);
	}
	if (size)
		*o.at = 0;
	return (int)o.length;
}
int print(char *buf, size_t size, const char *f, ...)
{
	va_list ap;
	va_start(ap, f);
	int n = format(buf, size, f, ap);
	va_end(ap);
	return n;
}
void say(const char *f, ...)
{
	char line[512];
	va_list ap;
	va_start(ap, f);
	format(line, sizeof line, f, ap);
	va_end(ap);
	size_t n = strlen(line);
	while (n && line[n - 1] == '\n')
		line[--n] = 0;
	if (n)
		ak_log(line);
}

/* ---- locks ---- */

static uint64_t flags_and_cli(void)
{
	uint64_t flags;
	__asm__ volatile("pushfq; popq %0; cli" : "=r"(flags) :: "memory");
	return flags;
}
uint64_t spin_lock(struct spin *s)
{
	uint64_t flags = flags_and_cli();
	while (__atomic_exchange_n(&s->held, 1, __ATOMIC_ACQUIRE))
		while (s->held)
			ak_relax();
	return flags;
}
void spin_unlock(struct spin *s, uint64_t flags)
{
	__atomic_store_n(&s->held, 0, __ATOMIC_RELEASE);
	if (flags & 0x200)
		__asm__ volatile("sti" ::: "memory");
}

static volatile unsigned char isr[256];
void isr_enter(void) { isr[ak_cpu()]++; }
void isr_leave(void) { isr[ak_cpu()]--; }
int in_isr(void)
{
	/* A thread could move to another processor between the two reads,
	 * but only with interrupts enabled, and then it is no interrupt. */
	uint64_t flags;
	__asm__ volatile("pushfq; popq %0" : "=r"(flags));
	return !(flags & 0x200) && isr[ak_cpu()];
}
int may_sleep(void)
{
	uint64_t flags;
	__asm__ volatile("pushfq; popq %0" : "=r"(flags));
	return (flags & 0x200) != 0;
}

int rw_init(struct rwlock *l)
{
	*l = (struct rwlock){ ak_semaphore_new(1), ak_semaphore_new(1), ak_semaphore_new(1), 0 };
	return l->turn && l->count && l->free;
}
void rw_exit(struct rwlock *l)
{
	ak_semaphore_free(l->turn);
	ak_semaphore_free(l->count);
	ak_semaphore_free(l->free);
}
int rw_read(struct rwlock *l, int wait)
{
	int got = 1;
	if (!ak_down(l->turn, wait ? AK_FOREVER : 0))
		return 0;
	ak_down(l->count, AK_FOREVER);
	if (!l->readers)
		got = ak_down(l->free, wait ? AK_FOREVER : 0);
	l->readers += got;
	ak_up(l->count);
	ak_up(l->turn);
	return got;
}
void rw_read_done(struct rwlock *l)
{
	ak_down(l->count, AK_FOREVER);
	if (!--l->readers)
		ak_up(l->free);
	ak_up(l->count);
}
int rw_write(struct rwlock *l, int wait)
{
	if (!ak_down(l->turn, wait ? AK_FOREVER : 0))
		return 0;
	if (ak_down(l->free, wait ? AK_FOREVER : 0))
		return 1;
	ak_up(l->turn);
	return 0;
}
void rw_write_done(struct rwlock *l)
{
	ak_up(l->free);
	ak_up(l->turn);
}

/* ---- queues ---- */

static void queue_thread(void *arg)
{
	struct queue *q = arg;
	for (;;) {
		ak_down(q->ready, AK_FOREVER);
		uint64_t flags = spin_lock(&q->lock);
		struct item *i = q->first;
		q->first = i->next;
		if (!q->first)
			q->last = &q->first;
		void (*run)(void *) = i->run;
		void *data = i->arg;
		i->queued = 0;
		spin_unlock(&q->lock, flags);
		run(data);
	}
}
int queue_init(struct queue *q)
{
	*q = (struct queue){ .last = &q->first, .ready = ak_semaphore_new(0) };
	return q->ready && ak_thread(queue_thread, q);
}
void queue_put(struct queue *q, struct item *i)
{
	uint64_t flags = spin_lock(&q->lock);
	int fresh = !i->queued;
	if (fresh) {
		i->queued = 1;
		i->next = 0;
		*q->last = i;
		q->last = &i->next;
	}
	spin_unlock(&q->lock, flags);
	if (fresh)
		ak_up(q->ready);
}
static void signal(void *semaphore) { ak_up(semaphore); }
void queue_flush(struct queue *q)
{
	struct ak_semaphore *done = ak_semaphore_new(0);
	struct item mark = { .run = signal, .arg = done };
	queue_put(q, &mark);
	ak_down(done, AK_FOREVER);
	ak_semaphore_free(done);
}

/* ---- timers ---- */

static struct {
	struct spin lock;
	struct timer *first;
	struct timer *volatile running;
	uint32_t thread;
	struct ak_semaphore *changed;
} timers;

static void unlink(struct timer *t)
{
	for (struct timer **p = &timers.first; *p; p = &(*p)->next)
		if (*p == t) {
			*p = t->next;
			break;
		}
	t->due = 0;
}
static void timer_thread(void *arg)
{
	(void)arg;
	timers.thread = ak_thread_id();
	for (;;) {
		uint64_t now = ak_time_ns(), wait = AK_FOREVER;
		uint64_t flags = spin_lock(&timers.lock);
		struct timer *t = timers.first;
		void (*run)(void *) = 0;
		void *data = 0;
		if (t && t->due <= now) {
			unlink(t);
			run = t->run;
			data = t->arg;
			timers.running = t;
		} else if (t)
			wait = (t->due - now + 999) / 1000;
		spin_unlock(&timers.lock, flags);
		if (run) {
			run(data);
			timers.running = 0;
		} else
			ak_down(timers.changed, wait);
	}
}
int timers_init(void)
{
	timers.changed = ak_semaphore_new(0);
	return timers.changed && ak_thread(timer_thread, 0);
}
void timer_start(struct timer *t, uint64_t ns)
{
	uint64_t flags = spin_lock(&timers.lock);
	if (t->due)
		unlink(t);
	t->due = ak_time_ns() + ns;
	struct timer **p = &timers.first;
	while (*p && (*p)->due <= t->due)
		p = &(*p)->next;
	t->next = *p;
	*p = t;
	int first = timers.first == t;
	spin_unlock(&timers.lock, flags);
	if (first)
		ak_up(timers.changed);
}
void timer_stop(struct timer *t)
{
	uint64_t flags = spin_lock(&timers.lock);
	if (t->due)
		unlink(t);
	spin_unlock(&timers.lock, flags);
	while (timers.running == t && ak_thread_id() != timers.thread && may_sleep())
		ak_sleep_us(1000);
}
