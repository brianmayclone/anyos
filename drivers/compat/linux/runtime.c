/* SPDX-License-Identifier: MIT */
#include "device.h"
#include "host.h"

/* ---- memory ---- */
void *lx_alloc(size_t n) { return host_alloc(n ? n : 1); }
void lx_free(const void *p) { if (p) host_free((void *)p); }

/* First-fit allocator over the DMA area, 64-byte granularity. */
struct block { u32 size; u32 used; struct block *prev; u8 pad[48]; };
_Static_assert(sizeof(struct block) == 64, "block header");
static struct { u8 *base; u64 bus; size_t size; } area;
static u64 reach = DMA_BIT_MASK(32); /* highest address the adapter can form */
void wlan_memory(void *p, u64 bus, size_t n)
{
	area.base = p; area.bus = bus; area.size = n & ~63ul;
	struct block *b = p;
	*b = (struct block){ .size = area.size };
}
static struct block *after(struct block *b)
{
	u8 *n = (u8 *)b + b->size;
	return n < area.base + area.size ? (struct block *)n : NULL;
}
static void *dma_take(size_t n)
{
	n = ALIGN(n, 64) + sizeof(struct block);
	for (struct block *b = (struct block *)area.base; b; b = after(b)) {
		if (b->used || b->size < n)
			continue;
		if (b->size - n >= 2 * sizeof(struct block)) {
			struct block *r = (struct block *)((u8 *)b + n);
			*r = (struct block){ .size = b->size - n, .prev = b };
			b->size = n;
			if (after(r))
				after(r)->prev = r;
		}
		b->used = 1;
		return b + 1;
	}
	lx_log(0, "wlan: DMA area exhausted, %zu bytes\n", n);
	return NULL;
}
static void dma_give(void *p)
{
	struct block *b = (struct block *)p - 1, *n;
	if (!p)
		return;
	b->used = 0;
	if ((n = after(b)) && !n->used) {
		b->size += n->size;
		if (after(b))
			after(b)->prev = b;
	}
	if ((n = b->prev) && !n->used) {
		n->size += b->size;
		if (after(n))
			after(n)->prev = n;
	}
}
dma_addr_t lx_dma_map(void *p, size_t n)
{
	u8 *b = p;
	if (b < area.base || b + n > area.base + area.size) {
		lx_log(0, "wlan: buffer outside the DMA area\n");
		return 0;
	}
	/* Drivers cut addresses to the width they asked for. */
	if (area.bus + (b - area.base) + n - 1 > reach) {
		lx_log(0, "wlan: DMA area out of reach of the adapter\n");
		return 0;
	}
	return area.bus + (b - area.base);
}
void *lx_dma_alloc(size_t n, dma_addr_t *bus)
{
	void *p = dma_take(n);
	if (p) {
		memset(p, 0, n);
		*bus = lx_dma_map(p, n);
		if (!*bus) {
			dma_give(p);
			return NULL;
		}
	}
	return p;
}
void lx_dma_free(void *p, size_t n) { (void)n; dma_give(p); }

struct sk_buff *lx_skb_alloc(u32 size, u32 headroom)
{
	struct sk_buff *s = lx_alloc(sizeof(*s));
	u32 room = size + headroom;
	if (!s)
		return NULL;
	s->head = dma_take(room);
	if (!s->head) {
		lx_free(s);
		return NULL;
	}
	s->data = s->tail = s->head + headroom;
	s->end = s->head + ALIGN(room, 64);
	s->truesize = room;
	return s;
}
void lx_skb_free(struct sk_buff *s)
{
	if (!s)
		return;
	/* A driver may purge a pending TX queue without issuing status.
	 * Only the original packet owns the outstanding host notification. */
	if (s->cookie)
		host_sent(s->cookie, false);
	dma_give(s->head);
	lx_free(s);
}
void lx_skb_bounds(const char *what)
{
	lx_log(0, "wlan: packet buffer %s out of bounds\n", what);
	__builtin_trap();
}

/* ---- text ---- */
static void put(char **p, char *end, char c) { if (*p < end) **p = c; (*p)++; }
static void number(char **p, char *end, u64 v, bool neg, int base, bool caps, int width, bool zero, bool left)
{
	char t[24]; int n = 0;
	do { int d = v % base; t[n++] = d < 10 ? '0' + d : (caps ? 'A' : 'a') + d - 10; v /= base; } while (v);
	int fill = width - n - neg;
	if (!zero && !left) while (fill-- > 0) put(p, end, ' ');
	if (neg) put(p, end, '-');
	if (zero) while (fill-- > 0) put(p, end, '0');
	while (n) put(p, end, t[--n]);
	if (left) while (fill-- > 0) put(p, end, ' ');
}
int lx_vsnprintf(char *buf, size_t size, const char *f, va_list a)
{
	char *p = buf, *end = size ? buf + size - 1 : buf;
	for (; *f; f++) {
		if (*f != '%') { put(&p, end, *f); continue; }
		bool zero = false, left = false, alt = false, sign = false;
		int width = 0, prec = -1, lng = 0;
		for (f++;; f++) {
			if (*f == '0') zero = true; else if (*f == '-') left = true; else if (*f == '#') alt = true;
			else if (*f == '+' || *f == ' ') sign = true; else break;
		}
		if (*f == '*') { width = va_arg(a, int); f++; } else while (*f >= '0' && *f <= '9') width = width * 10 + *f++ - '0';
		if (*f == '.') { f++; prec = 0; if (*f == '*') { prec = va_arg(a, int); f++; } else while (*f >= '0' && *f <= '9') prec = prec * 10 + *f++ - '0'; }
		while (*f == 'l' || *f == 'z' || *f == 'h' || *f == 't') { if (*f == 'l' || *f == 'z' || *f == 't') lng++; f++; }
		(void)sign;
		switch (*f) {
		case 'd': case 'i': { s64 v = lng ? va_arg(a, s64) : va_arg(a, int); number(&p, end, v < 0 ? -(u64)v : v, v < 0, 10, false, width, zero, left); break; }
		case 'u': number(&p, end, lng ? va_arg(a, u64) : va_arg(a, unsigned), false, 10, false, width, zero, left); break;
		case 'x': case 'X': if (alt) { put(&p, end, '0'); put(&p, end, 'x'); } number(&p, end, lng ? va_arg(a, u64) : va_arg(a, unsigned), false, 16, *f == 'X', width, zero, left); break;
		case 'c': put(&p, end, va_arg(a, int)); break;
		case 's': { const char *s = va_arg(a, const char *); if (!s) s = "(null)"; int n = 0; while ((prec < 0 || n < prec) && s[n]) n++; for (int i = n; !left && i < width; i++) put(&p, end, ' '); for (int i = 0; i < n; i++) put(&p, end, s[i]); for (int i = n; left && i < width; i++) put(&p, end, ' '); break; }
		case 'p': {
			const u8 *v = va_arg(a, const u8 *);
			/* Addresses of stations and memory stay out of logs. */
			if (f[1] == 'M') { f++; for (const char *s = "<address>"; *s; s++) put(&p, end, *s); }
			else if (f[1] == 'h') { f++; for (int i = 0; i < width; i++) { if (i) put(&p, end, ' '); number(&p, end, v[i], false, 16, false, 2, true, false); } }
			else for (const char *s = "<pointer>"; *s; s++) put(&p, end, *s);
			break;
		}
		case '%': put(&p, end, '%'); break;
		default: put(&p, end, '?'); if (!*f) f--; break;
		}
	}
	if (size)
		*(p < end ? p : end) = 0;
	return p - buf;
}
int lx_snprintf(char *b, size_t n, const char *f, ...)
{
	va_list a; va_start(a, f); int r = lx_vsnprintf(b, n, f, a); va_end(a);
	return n && r >= (int)n ? (int)n - 1 : r;
}
void lx_log(int level, const char *f, ...)
{
	char line[256]; va_list a;
	va_start(a, f); lx_vsnprintf(line, sizeof(line), f, a); va_end(a);
	host_log(level, line);
}
u32 lx_random(void) { return host_random(); }

/* ---- interrupts, polling, time ---- */
static struct { irq_handler_t hard, thread; void *arg; } irq;
static struct napi_struct *napi;
static bool polling;
int lx_irq_request(irq_handler_t hard, irq_handler_t thread, void *arg) { irq.hard = hard; irq.thread = thread; irq.arg = arg; return 0; }
void lx_irq_free(void *arg) { (void)arg; irq.hard = NULL; }
void lx_napi_add(struct napi_struct *n, int (*poll)(struct napi_struct *, int)) { n->poll = poll; n->scheduled = n->enabled = false; napi = n; }
void lx_napi_del(struct napi_struct *n) { if (napi == n) napi = NULL; }
static void poll_device(void)
{
	/* A wait inside the receive path must not enter it again. */
	if (polling || !irq.hard)
		return;
	polling = true;
	if (irq.hard(0, irq.arg) == IRQ_WAKE_THREAD && irq.thread)
		irq.thread(0, irq.arg);
	for (int i = 0; i < 16 && napi && napi->enabled && napi->scheduled; i++)
		napi->poll(napi, NAPI_POLL_WEIGHT);
	polling = false;
}
u64 lx_now_us(void) { return host_us(); }
void lx_wait_us(u64 us)
{
	u64 end = host_us() + us;
	if (us >= 2000)
		host_pause(us - 1000);
	while (host_us() < end)
		__builtin_ia32_pause();
}
void lx_sleep_us(u64 us)
{
	u64 end = host_us() + us, now;
	while ((now = host_us()) < end) {
		poll_device();
		if (end - now >= 1000)
			host_pause(500);
	}
}
extern bool lx_probing;
static void run_due(void);
unsigned long lx_wait_done(struct completion *c, unsigned long ms)
{
	return lx_wait_until(c, host_us() + (u64)ms * 1000);
}
unsigned long lx_wait_until(struct completion *c, u64 end)
{
	while (!c->done) {
		u64 now = host_us();
		if (now >= end)
			return 0;
		poll_device();
		if (lx_probing)
			run_due();
		if (!c->done && (now = host_us()) < end)
			host_pause(min_t(u64, 100, end - now));
	}
	c->done--;
	return max_t(s64, 1, (s64)(end - host_us()) / 1000);
}

/* ---- work ---- */
struct workqueue_struct *system_wq;
static LIST_HEAD(works);
static struct work_struct *running;
/* Nothing else is active during probe, and drivers wait there for work
 * that loads their firmware. */
bool lx_probing;
static void run_due(void);
void lx_work_init(struct work_struct *w, void (*f)(struct work_struct *)) { INIT_LIST_HEAD(&w->entry); w->func = f; w->queued = false; }
bool lx_work_queue(struct work_struct *w, u64 delay, bool move)
{
	if (w->queued && !move)
		return false;
	bool fresh = !w->queued;
	if (w->queued)
		list_del(&w->entry);
	w->due = host_us() + delay;
	w->queued = true;
	list_add_tail(&w->entry, &works);
	return fresh;
}
bool lx_work_cancel(struct work_struct *w)
{
	bool q = w->queued;
	if (q)
		list_del(&w->entry);
	w->queued = false;
	return q;
}
static bool run_work(struct work_struct *w)
{
	struct work_struct *outer = running;
	list_del(&w->entry);
	w->queued = false;
	running = w;
	w->func(w);
	running = outer;
	return true;
}
void lx_work_flush(struct work_struct *w) { if (w->queued && running != w) run_work(w); }
void wlan_poll(void) { poll_device(); run_due(); }
static void run_due(void)
{
	/* Items queued by an item wait for the next round. */
	u64 now = host_us();
	for (int n = 0; n < 64; n++) {
		struct work_struct *w, *next = NULL;
		list_for_each_entry(w, &works, entry)
			if (w->due <= now && (!next || w->due < next->due))
				next = w;
		if (!next)
			return;
		run_work(next);
	}
}

/* ---- PCI and firmware ---- */
int lx_pci_read(struct pci_dev *p, int o, int n, u32 *v) { return host_config_read(o, n, v); }
int lx_pci_write(struct pci_dev *p, int o, int n, u32 v) { return host_config_write(o, n, v); }
static int pcie_capability(void)
{
	u32 at = 0, v = 0;
	if (host_config_read(0x34, 1, &at))
		return -EIO;
	for (int i = 0; i < 48 && at >= 0x40; i++) {
		if (host_config_read(at & 0xfc, 2, &v))
			return -EIO;
		if ((v & 0xff) == 0x10)
			return at & 0xfc;
		at = v >> 8;
	}
	return -EINVAL;
}
int lx_pcie_capability(struct pci_dev *p, int reg, u16 *out)
{
	u32 v = 0;
	int at = pcie_capability();
	*out = 0;
	if (at < 0)
		return at;
	int r = host_config_read(at + reg, 2, &v);
	*out = v;
	return r;
}
int lx_pcie_capability_set(struct pci_dev *p, int reg, u16 bits)
{
	u16 v;
	int r = lx_pcie_capability(p, reg, &v);
	return r ? r : host_config_write(pcie_capability() + reg, 2, v | bits);
}
int lx_pci_ext_capability(struct pci_dev *p, int id)
{
	u32 v; int at = 0x100;
	for (int i = 0; i < 480 && at >= 0x100; i++) {
		if (host_config_read(at, 4, &v) || !v || v == 0xffffffff)
			return 0;
		if ((v & 0xffff) == (u32)id)
			return at;
		at = v >> 20 & 0xffc;
	}
	return 0;
}
void *lx_pci_iomap(struct pci_dev *p, int bar) { return host_bar(bar); }
int lx_firmware(const struct firmware **out, const char *name)
{
	struct firmware *f = lx_alloc(sizeof(*f));
	*out = NULL;
	if (!f)
		return -ENOMEM;
	f->data = host_firmware(name, &f->size);
	if (!f->data) {
		lx_free(f);
		return -ENOENT;
	}
	*out = f;
	return 0;
}
void lx_firmware_release(const struct firmware *f)
{
	if (f)
		lx_free(f->data);
	lx_free(f);
}

/* Probe waits run the same work list as the station worker. The caller
 * keeps its context alive until completion and owns any returned file. */
struct firmware_request {
	struct work_struct work;
	lx_firmware_callback callback;
	void *arg;
	char name[];
};

static bool closing;

static void load_firmware(struct work_struct *work)
{
	struct firmware_request *r = container_of(work, struct firmware_request, work);
	const struct firmware *file = NULL;
	if (!closing)
		lx_firmware(&file, r->name);
	r->callback(file, r->arg);
	lx_free(r);
}

/* Resolve pending requests before the driver frees callback contexts.
 * A callback can change the work list, so look up the next request afresh.
 * Refuse resubmission until the entire remove sequence has finished. */
void lx_firmware_closing(bool stop)
{
	closing = stop;
	while (closing) {
		struct work_struct *w, *next = NULL;
		list_for_each_entry(w, &works, entry) {
			if (w->func == load_firmware) {
				next = w;
				break;
			}
		}
		if (!next)
			break;
		run_work(next);
	}
}

int lx_request_firmware(const char *name, void *arg, lx_firmware_callback callback)
{
	if (closing)
		return -EBUSY;
	if (!name || !*name || !callback)
		return -EINVAL;
	size_t len = strlen(name) + 1;
	if (len > SIZE_MAX - sizeof(struct firmware_request))
		return -EINVAL;
	struct firmware_request *r = lx_alloc(sizeof(*r) + len);
	if (!r)
		return -ENOMEM;
	INIT_WORK(&r->work, load_firmware);
	r->callback = callback;
	r->arg = arg;
	memcpy(r->name, name, len);
	schedule_work(&r->work);
	return 0;
}

int lx_dma_mask(u64 mask)
{
	if (area.bus + area.size - 1 > mask)
		return -EIO;
	reach = mask;
	return 0;
}
void lx_dma_reset(void) { reach = DMA_BIT_MASK(32); }
