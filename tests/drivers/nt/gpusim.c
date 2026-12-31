// SPDX-License-Identifier: MIT
// A display driver with a card that exists only in its memory: page tables of
// its own format, an address cache that has to be flushed, an aperture, copies,
// fills, hangs and resets. For the memory and work parts of WDDM in anyOS. It
// follows Microsoft's public description and has nothing from another driver.
// On the host it is linked to the test, with the calling convention of Windows.
typedef unsigned char u8;
typedef unsigned short u16;
typedef unsigned int u32;
typedef unsigned long long u64;
#ifdef _WIN32
#define API
#else
#define API __attribute__((ms_abi))
#endif
#define AT(t, p, o) (*(t *)((u8 *)(p) + (o)))
enum { PAGE = 4096, MOST = 4 << 20, WINDOW = 96, CACHE = 4096 };
enum { OK = 0, INVALID = 0xc000000d, FULL = 0xc01e0001, NO_MEMORY = 0xc000009a };

#ifdef _WIN32
// Last letter of the name of its service: what goes wrong with the first picture.
// h = the card hangs for ever, c = the driver crashes, w = nothing is drawn
static u8 fault;
static u8 *vram;
static u64 direct;                         // from an address of the computer's memory to where it is seen
#else
u8 *gpusim_vram;
#define vram gpusim_vram
enum { direct = 0 };
int memfd_create(const char *name, u32 flags);
int ftruncate(int file, long bytes);
void *mmap(void *at, u64 bytes, int rights, int flags, int file, long offset);
static int file;
static u8 *seen;                           // addresses in which the processor sees parts of the card
#endif
// 1: a card as some large ones are. The processor sees its memory only through a
// window with pages of 64 KiB, the end is kept for protected video, the aperture is
// the first segment, and an entry above the pages names two tables.
int gpusim_large;
enum { STEP = 65536, KEPT = 1 << 20 };
static u8 mapped[MOST / STEP];
#define VRAM (gpusim_large ? MOST : 2 << 20)
#define CARD (gpusim_large ? 2 : 1)
#define APERTURE (gpusim_large ? 1 : 2)
#define OWN(system) (gpusim_large && (system) ? 1ull << 30 : 7ull << 33)
#define SHOWN (gpusim_large ? WINDOW : 24)
#define SWAP(s) (gpusim_large ? (s) >> 1 & 1 | (s) << 1 & 2 : (s))    // the test always calls the card 1
static u64 window[WINDOW];                 // pages of the computer, 0 is none
static struct { u64 root, page, entry; } cache[CACHE];
static struct context { u64 root; u32 system, used, slot, node, works; u64 state, saved, kept; u32 shown; } contexts[16];
static struct context *creating;
enum { PRIVATE = 24, PRESENT = 0x5c5c5c5c };                    // bytes that go with each work of a program
enum { SAVED = 3 };                       // pages for the state of a context
#define STATE(c) (0x5a5a000000000000ull + ((c) - contexts))
static struct { u64 bytes; u32 used, pitch; } allocations[256];
static u32 hung, processes;               // hung: 1 for ever, 2 until it is stopped, 3 even after a reset
static void *interface;                    // DXGKRNL_INTERFACE
typedef API void (*notify_t)(void *, void *);
typedef API void (*done_t)(void *);
typedef API u8 (*queue_t)(void *);
typedef API u32 (*ask_t)(void *);
typedef API u64 (*name_t)(void *);
typedef API u32 (*ask2_t)(void *, void *);
typedef API u64 (*ask3_t)(void *, void *);
#define CB(t, i) AT(t, interface, 16 + (i) * 8)
#define SELF AT(void *, interface, 8)

// ---- card --------------------------------------------------------------------
// Entry: 1 valid, 2 zero, 4 read only, 8 memory of the computer, 16 aperture
static u8 *look(u64 root, u64 address, int write) {
	u64 page = address >> 12, entry;
	u32 slot = (page ^ page >> 6 ^ root >> 6) % CACHE;
	if (address >> 39) return 0;
	if (cache[slot].entry && cache[slot].root == root && cache[slot].page == page) entry = cache[slot].entry;
	else {
		u64 table = root;
		for (int level = 2; ; level--) {
			if (table + PAGE > VRAM) return 0;
			entry = AT(u64, vram, table + (page >> 9 * level & 511) * 8);
			if (!(entry & 1)) return 0;
			if (!level) break;
			table = entry & ~4095ull;
		}
		cache[slot].root = root; cache[slot].page = page; cache[slot].entry = entry;
	}
	if (write && entry & 4) return 0;
	u64 at = entry & ~4095ull;
	if (entry & 16) { at = at >> 12 < SHOWN ? window[at >> 12] : 0; return at ? (u8 *)(at + direct) : 0; }
	if (entry & 8) return (u8 *)(at + direct);
	return at < VRAM ? vram + at : 0;
}
enum { SET = 1, REPEAT, FLUSH, COPY, FILL, SHOW, HANG, SLOW, BROKEN, PART };
static u32 again;                          // the work is one that was stopped before
struct line { u32 kind, count; u64 a, b, c; };
// 0 done, 1 hangs, otherwise the address that failed
static u64 execute(struct context *c, struct line *l) {
	if (!c->system && l->kind != COPY && l->kind != FILL && l->kind < HANG) return ~0ull;
	switch (l->kind) {
	case SET: case REPEAT:
		for (u32 i = 0; i < l->count; i++) {
			if (l->a + 8 * i + 8 > VRAM) return ~0ull;
			AT(u64, vram, l->a + 8 * i) = l->b;
		}
		return 0;
	case FLUSH:
		for (u32 i = 0; i < CACHE; i++)
			if (cache[i].root == l->a && cache[i].page >= l->b >> 12 && cache[i].page < l->c >> 12) cache[i].entry = 0;
		return 0;
	case COPY: case FILL:
		for (u32 i = 0; i < l->count; i++) {
			u64 *to = (u64 *)look(c->root, l->b + (u64)i * PAGE, 1), *from = 0;
			if (!to) return l->b + (u64)i * PAGE;
			if (l->kind == COPY && !(from = (u64 *)look(c->root, l->a + (u64)i * PAGE, 0))) return l->a + (u64)i * PAGE;
			for (int j = 0; j < PAGE / 8; j++) to[j] = from ? from[j] : l->c;
		}
		return 0;
	case SHOW:
		if (l->count >= SHOWN) return ~0ull;
		window[l->count] = l->a;
		return 0;
	case PART:                              // rows of c: bytes, distance at the source, at the target
		for (u64 y = 0; y < l->count; y++) for (u64 x = 0; x < (l->c & 0xfffff); x += 4) {
			u64 a = l->a + y * (l->c >> 20 & 0xfffff) + x, b = l->b + y * (l->c >> 40) + x;
			u8 *from = look(c->root, a, 0), *to = look(c->root, b, 1);
			if (!from || !to) return from ? b : a;
			AT(u32, to, b & 4095) = AT(u32, from, a & 4095);
		}
		return 0;
	case HANG: return 1;
	case SLOW: return again ? 0 : 2;
	case BROKEN: return 3;
	}
	return ~0ull;
}

// ---- reports -----------------------------------------------------------------
static u32 node;                           // that works now
static void report(u32 kind, u32 number, u64 address) {
	u8 data[128];
	for (int i = 0; i < 128; i++) ((volatile u8 *)data)[i] = 0;
	AT(u32, data, 0) = kind;
	AT(u32, data, 8) = number;
	if (kind == 9) AT(u64, data, 40) = address;
	if (kind == 2) AT(u32, data, 12) = address;
	AT(u32, data, kind == 1 ? 12 : kind == 9 ? 48 : 16) = node;
	void *handle = AT(void *, interface, 8);
	AT(notify_t, interface, 16 + 14 * 8)(handle, data);
	AT(queue_t, interface, 16 + 4 * 8)(handle);
}
static u64 told[256];                      // places of allocations, and 1
static u32 finished[32], stuck;                 // of each node the last work, and the node that hangs
static void work(struct context *c, struct line *l, u32 count, u32 number) {
	node = c->node;
	// A context cannot work without its state.
	// That of the system on the large card is written by its first work.
	for (u32 i = 0; (!c->system || gpusim_large) && i < SAVED; i++) {
		u64 *state = (u64 *)look(c->root, c->state + i * PAGE, 1);
		if (state && c->system && !c->works) continue;
		if (!state || state[0] != STATE(c) || state[511] != STATE(c)) { report(4, number, 0); return; }
	}
	if (!c->system && (!told[c->slot] || vram + told[c->slot] - 1 != look(c->root, c->state, 1))) { report(4, number, 0); return; }
	// The card keeps the address of the system for the state, too.
	for (int i = 0; c->kept && i < 16; i++)
		if (contexts[i].used && contexts[i].system && contexts[i].root != ~0ull)
			if (look(contexts[i].root, c->kept, 1) != look(c->root, c->state, 1)) { report(4, number, 0); return; }
	// Its program has it there as well if the driver asked for that, and no other one has.
	for (int i = 0; c->kept && i < 16; i++)
		if (contexts[i].used && !contexts[i].system && contexts[i].root != ~0ull) {
			int own = contexts[i].root == c->root;
			if ((look(contexts[i].root, c->kept, 1) == look(c->root, c->state, 1)) != (own && c->shown)) { report(4, number, 0); return; }
		}
	for (u32 i = 0; i < count; i++) {
		u64 result = execute(c, l + i);
		if (result && result <= 3) { hung = result; stuck = c->node; return; }
		if (result) { report(9, number, result); return; }
	}
	finished[c->node & 31] = number;
	c->works++;
	report(1, number, 0);
}

// ---- driver ------------------------------------------------------------------
static API u32 start(void *device, void *info, void *kernel, u32 *sources, u32 *children) {
	static u8 copy[16 + 70 * 8];
	for (int i = 0; i < sizeof copy; i++) copy[i] = AT(u8, kernel, i);
	interface = copy;
	*sources = *children = 0;
	return OK;
}
static API u32 add(void *object, void **device) { *device = &hung; return OK; }
static API u32 fine(void *device) { return OK; }
static API u8 interrupt(void *device, u32 message) { return 0; }
static API void dpc(void *device) { AT(done_t, interface, 16 + 15 * 8)(AT(void *, interface, 8)); }
static API u32 query(void *device, void *q) {
	u8 *in = AT(u8 *, q, 8), *out = AT(u8 *, q, 24);
	u32 room = AT(u32, q, 32);
	switch (AT(u32, q, 0)) {
	case 11: {
		u8 *list = AT(u8 *, out, 8);
		if (room < 40) return INVALID;
		AT(u32, out, 0) = 2;
		if (!list) return OK;
		AT(u32, out, 16) = gpusim_large;               // paging buffers in memory of the computer, or so to speak in the aperture
		AT(u32, out, 20) = 8192;
		AT(u32, out, 24) = 256;
		u8 *card = list + (CARD - 1) * AT(u64, out, 32), *aperture = list + (APERTURE - 1) * AT(u64, out, 32);
		AT(u32, card, 0) = 4;                          // seen by the processor
		AT(u64, card, 16) = VRAM;
		AT(u64, card, 40) = (u64)vram - direct;
#ifndef _WIN32
		if (gpusim_large) {
			AT(u32, card, 0) = 1 << 11 | 1 << 13;
			AT(u64, card, 40) = (u64)seen;
			AT(u32, card, 48) = sizeof mapped;
			AT(u64, card, 64) = VRAM - KEPT;
			AT(u64, card, 72) = KEPT;
		}
#endif
		AT(u32, aperture, 0) = 1;
		AT(u64, aperture, 16) = AT(u64, aperture, 24) = SHOWN * PAGE;
		return OK;
	}
	case 13:
		if (room < 24) return INVALID;
		AT(u32, out, 0) = gpusim_large ? 0xdd : 1 | 4; // read only, zero, and for the large one coherent and two tables
		AT(u32, out, 4) = 2;                           // tables by physical address
		AT(u32, out, 8) = 39;
		AT(u32, out, 16) = 3;
		return OK;
	case 14:
		if (room < 20 || AT(u16, in, 0) > 2) return INVALID;
		AT(u32, out, 0) = 9;
		AT(u32, out, 4) = AT(u32, out, 8) = CARD;
		AT(u32, out, 12) = AT(u32, out, 16) = PAGE;
		return OK;
	case 15:
		if (room < 32) return INVALID;
		AT(u16, out, 0) = gpusim_large ? 21 : 1;
		AT(u16, out, 2) = gpusim_large ? 16 : 0;       // moves memory
		return OK;
	}
	return 0xc00000bb;
}
static API u32 create_process(void *device, void *p) {
	// Addresses of its own in every process, also in that of the system
	u8 range[48];
	for (int i = 0; i < 48; i++) ((volatile u8 *)range)[i] = 0;
	AT(u64, range, 0) = AT(u64, p, 0);
	AT(u64, range, 8) = SAVED * 16 * PAGE;
	// On the large card the system has to give it these, and not where it wants to be itself.
	u64 base = OWN(AT(u32, p, 16) & 1);
	AT(u64, range, 32) = base;
	u32 status = CB(ask2_t, 33)(SELF, range);
	if (status || AT(u64, range, 24) != base) return status ? status : INVALID;
	AT(u64, p, 8) = ++processes;
	return OK;
}
static struct { u64 used, ours; } devices[16];
static API u32 create_device(void *adapter, void *d) {
	for (int i = 0; i < 16; i++) if (!devices[i].used) {
		devices[i].used = 1;
		devices[i].ours = AT(u64, d, 0);
		AT(void *, d, 0) = devices + i;
		return OK;
	}
	return NO_MEMORY;
}
static API u32 destroy_device(void *device) { AT(u64, device, 0) = 0; return OK; }
// NumAllocations, pOpenAllocation: a driver only gets our numbers here
static API u32 open_allocation(void *device, void *o) {
	u8 *info = AT(u8 *, o, 8);
	if (AT(u32, o, 28) != 1) return INVALID;  // new ones, not shared ones
	for (u32 i = 0; i < AT(u32, o, 0); i++, info += 32) {
		u32 ask[3] = {AT(u32, info, 0), 0, 0};
		u64 name = CB(name_t, 11)(ask);
		if (AT(u32, info, 16) != 16 || !AT(u64, info, 8) || AT(u64, AT(u8 *, info, 8), 0) != AT(u64, name, 0)) return INVALID;
		if (name < (u64)allocations || name >= (u64)(allocations + 256) || !AT(u32, name, 8)) return 0xc0000008;
		AT(u64, info, 24) = name ^ 1;
	}
	return OK;
}
static API u32 close_allocation(void *device, void *c) {
	u64 name = AT(u64 *, c, 8)[0] ^ 1;
	return name >= (u64)allocations && name < (u64)(allocations + 256) && AT(u32, name, 8) ? OK : INVALID;
}
// Data of no length is a null pointer, and drivers rely on that.
#define EMPTY(p, at, bytes) (!AT(u32, p, bytes) && AT(u64, p, at))
static API u32 create_context(void *device, void *c) {
	if (EMPTY(c, 24, 32)) return INVALID;
	for (int i = 0; i < 16; i++) if (!contexts[i].used) {
		contexts[i].used = 1;
		contexts[i].root = ~0ull;
		contexts[i].system = AT(u32, c, 16) & 1;
		contexts[i].node = AT(u32, c, 8);
		contexts[i].works = 0;
		if (!contexts[i].system || gpusim_large) {
			u8 wish[96], map[64], update[24];
			for (int j = 0; j < 96; j++) ((volatile u8 *)wish)[j] = 0;
			for (int j = 0; j < 64; j++) ((volatile u8 *)map)[j] = 0;
			u32 slot = 0;
			while (slot < 256 && allocations[slot].used) slot++;
			if (slot == 256) return NO_MEMORY;
			allocations[slot].used = 1;
			allocations[slot].bytes = SAVED * PAGE;
			AT(void *, wish, 8) = SELF;
			AT(u64, wish, 16) = AT(u64, device, 8);
			AT(u64, wish, 24) = AT(u64, c, 0);
			AT(void *, wish, 32) = allocations + slot;
			AT(u64, wish, 40) = SAVED * PAGE;
			AT(u32, wish, 48) = PAGE;
			AT(u32, wish, 52) = SWAP(1);
			if (!contexts[i].system) AT(u32, wish, 68) = 3 << 15;  // the card uses its place, so it has to be told
			told[slot] = 0;
			creating = contexts + i;
			contexts[i].shown = !contexts[i].system && i % 3;
			AT(u32, wish, 0) = contexts[i].shown ? 2 : 0;
			u32 status = CB(ask_t, 21)(wish);
			if (status) { creating = 0; contexts[i].used = allocations[slot].used = 0; return status; }
			contexts[i].saved = AT(u64, wish, 72);
			contexts[i].slot = slot;
			AT(u64, map, 0) = OWN(contexts[i].system) + i * SAVED * PAGE;
			AT(u64, map, 24) = contexts[i].saved;
			AT(u64, map, 40) = SAVED;
			AT(u64, map, 48) = 1;
			contexts[i].state = CB(ask3_t, 31)(SELF, map);
			u64 pattern = STATE(contexts + i);
			AT(u64, update, 0) = contexts[i].saved;
			AT(void *, update, 8) = &pattern;
			AT(u32, update, 16) = 8;
			contexts[i].kept = 0;
			status = contexts[i].state ? CB(ask2_t, 32)(SELF, update) : INVALID;
			creating = 0;
			if (status) {
				CB(ask3_t, 22)(SELF, (void *)contexts[i].saved);
				contexts[i].used = allocations[slot].used = 0;
				return status;
			}
		}
		AT(void *, c, 0) = contexts + i;
		AT(u32, c, 36) = contexts[i].system ? 8192 : 4 * sizeof(struct line);
		AT(u32, c, 44) = contexts[i].system ? 0 : PRIVATE;
		return OK;
	}
	return NO_MEMORY;
}
static API u32 destroy_context(struct context *c) {
	if (!c->system || gpusim_large) {
		CB(ask3_t, 22)(SELF, (void *)c->saved);
		allocations[c->slot].used = 0;
	}
	c->used = 0;
	return OK;
}
static API void set_root(void *adapter, void *s) {
	struct context *c = AT(struct context *, s, 0);
	c->root = AT(u32, s, 8) == CARD ? AT(u64, s, 16) : ~0ull;
}
// Private data of a program: bytes, segments
u64 gpusim_resources;                      // those that are not destroyed yet
enum { RESOURCE = 0x7e500001 };
static API u32 create_allocation(void *adapter, void *c) {
	if (AT(u32, c, 32) & 1) { gpusim_resources++; AT(u64, c, 24) = RESOURCE; }
	u8 *info = AT(u8 *, c, 16);
	for (u32 i = 0; i < AT(u32, c, 12); i++, info += 88) {
		u8 *wish = AT(u8 *, info, 0);
		u32 slot = 0;
		while (slot < 256 && allocations[slot].used) slot++;
		if (slot == 256) return NO_MEMORY;
		if (AT(u32, info, 8) != 16) return INVALID;
		allocations[slot].used = 1;
		allocations[slot].bytes = AT(u64, wish, 0);
		allocations[slot].pitch = AT(u32, wish, 12);
		AT(u32, info, 12) = PAGE;
		AT(u64, info, 16) = AT(u64, wish, 0);
		AT(u32, info, 40) = AT(u32, info, 44) = SWAP(AT(u32, wish, 8));
		AT(void *, info, 56) = allocations + slot;
		// NVIDIA's driver clears its data here, and needs it again when it opens this.
		AT(u64, info, 0) = AT(u32, info, 8) = 0;
		// Programs may look at it. Of what is only on the card, the card also uses its place.
		AT(u32, info, 64) = AT(u32, wish, 8) == 1 ? 1 | 3 << 15 : 1;
		told[slot] = 0;
	}
	return OK;
}
// The picture of an output has other rows than the one that the system writes to.
static API u32 standard(void *adapter, void *s) {
	u32 *what = AT(u32 *, s, 8), kind = AT(u32, s, 0), row = (what[0] * 4 + 255) & ~255u;
	u8 *out = AT(u8 *, s, 16);
	if (kind != 1 && kind != 2 || what[2] != 22) return INVALID;
	AT(u32, s, 24) = 16;
	AT(u32, s, 40) = 0;
	if (!out) return OK;
	if (kind == 1) row += 256; else what[3] = row;
	AT(u64, out, 0) = (u64)row * what[1];
	AT(u32, out, 8) = kind == 1 || what[1] & 1 ? 1 : 2;  // some are written on the card, some in an aperture
	AT(u32, out, 12) = row;
	return OK;
}
int gpusim_lazy;                                                     // says that it has copied, and has not
static API u32 present(struct context *c, void *p) {
	if (gpusim_lazy) return OK;
	struct line *l = AT(struct line *, p, 0);
	u32 room = AT(u32, p, 8) / sizeof *l, *done = &AT(u32, p, 52);
	u8 *list = AT(u8 *, p, 32);
	if (AT(u32, p, 24) != PRIVATE || AT(u32, p, 108) != 1 || AT(u64, list, 0) || !AT(u16, list, 56) || !AT(u16, list, 88)) return INVALID;
	u32 notes = AT(u32, p, 48);
	if (notes < 16) return INVALID;
	for (u32 i = 0; i < notes * 24; i++) AT(u8 *, p, 40)[i] = 0xee;  // as many as it may write
	AT(u8 *, p, 40) += notes * 24;
	AT(u64, AT(u8 *, p, 16), 0) = PRESENT;
	u64 from = allocations[((AT(u64, list, 32) ^ 1) - (u64)allocations) / 16].pitch, to = allocations[((AT(u64, list, 64) ^ 1) - (u64)allocations) / 16].pitch;
	for (; *done < AT(u32, p, 92); ++*done) {
		int *r = AT(int *, p, 96) + 4 * *done;
		if (!room--) { AT(void *, p, 0) = l; return 0xc01e0001; }
		*l++ = (struct line){PART, r[3] - r[1], AT(u64, list, 40) + r[1] * from + r[0] * 4, AT(u64, list, 72) + r[1] * to + r[0] * 4, (u64)(r[2] - r[0]) * 4 | from << 20 | to << 40};
	}
	AT(void *, p, 0) = l;
	return OK;
}
// NumAllocations, pAllocationList
static API u32 destroy_allocation(void *adapter, void *d) {
	if (AT(u32, d, 24) & 1) {
		if (AT(u64, d, 16) != RESOURCE) return INVALID;
		gpusim_resources--;
	}
	for (u32 i = 0; i < AT(u32, d, 0); i++) AT(u32, AT(u8 **, d, 8)[i], 8) = 0;
	return OK;
}
static u64 own(u64 flags, u64 page) {
	u32 segment = flags >> 5 & 31;
	if (!(flags & 1) || flags & (gpusim_large ? 16 : 4 | 16)) return 0;  // bits that this card does not have
	if (segment == APERTURE) return 0;     // pages of the computer are named directly
	if (gpusim_large && segment == CARD && page >= VRAM - KEPT >> 12) return 0;
	return 1 | (flags & 8 ? 4 : 0) | (segment == 0 ? 8 : 0) | page << 12;
}
static API u32 build(void *adapter, u8 *p) {
	u8 *w = p + 40;
	u32 kind = AT(u32, p, 28), count = 0;
	u64 *entries = AT(u64 *, w, 32);
	int repeat = AT(u32, w, 52) & 1;
	// A context that is there has to know its tables before anything else happens.
	for (int i = 0; i < 16; i++)
		if (contexts[i].used && !contexts[i].system && contexts[i].root == ~0ull && contexts + i != creating) return INVALID;
	if (kind == 11 && gpusim_large && AT(u32, w, 0) == 1) {
		// The second table of each entry, and nobody uses large pages
		u64 *second = AT(u64 *, w, 88);
		if (!second) return INVALID;
		for (u32 i = 0; i < (repeat ? 1 : AT(u32, w, 44)); i++) if (second[2 * i] & 1) return INVALID;
	}
	if (gpusim_large && (kind == 5 || kind == 6)) return INVALID;  // nothing here is used without page tables
	if (kind == 11 && !AT(void *, p, 0)) {                 // at once, by the processor
		if (AT(u32, w, 80)) return INVALID;
		// The large one says nothing about it, and writes nothing.
		if (gpusim_large && !AT(void *, p, 296)) return OK;
		if (gpusim_large) {
			if (AT(u32, p, 24) != 256) return INVALID;
			for (u32 i = 0; i < 256; i++) AT(volatile u8 *, p, 16)[i] = 0;
		}
		for (u32 i = 0; i < AT(u32, w, 44); i++)
			AT(u64 *, w, 16)[AT(u32, w, 40) + i] = own(entries[repeat ? 0 : i * 2], entries[repeat ? 1 : i * 2 + 1]);
		return OK;
	}
	if (kind == 15) {                                      // where an allocation lies now
		u64 slot = ((u64)AT(void *, w, 0) - (u64)allocations) / sizeof *allocations;
		if (slot >= 256 || !allocations[slot].used || !told[slot] == !(AT(u32, w, 24) & 1)) return INVALID;
		told[slot] = AT(u32, w, 24) & 1 ? AT(u64, w, 16) + 1 : 0;
		return OK;
	}
	if (kind == 11) count = repeat ? 1 : AT(u32, w, 44);
	else if (kind == 8 || kind == 9 || kind == 10 || kind == 12 || kind == 13) count = 1;
	else if (kind == 5 || kind == 6) count = AT(u64, w, 32);
	else return INVALID;
	// The card has to see the buffer where the system says it is.
	struct context *c = AT(struct context *, p, 296);
	u8 *there = look(c->root, AT(u64, p, 304), 0);
	if (AT(u64, p, 304) & 4095 || there + AT(u32, p, 312) != AT(u8 *, p, 0)) return INVALID;
	for (; AT(u32, p, 32) < count; AT(u32, p, 32)++) {
		u32 i = AT(u32, p, 32);
		struct line l = {0};
		if (AT(u32, p, 8) < sizeof l) return FULL;
		if (kind == 11) {
			if (AT(u32, w, 80) != 2 || AT(u32, w, 16) != CARD) return INVALID;
			l.kind = repeat ? REPEAT : SET;
			l.count = repeat ? AT(u32, w, 44) : 1;
			l.a = AT(u64, w, 24) + 8ull * (AT(u32, w, 40) + i);
			l.b = own(entries[2 * i], entries[2 * i + 1]);
		} else if (kind == 12) {
			l.kind = FLUSH; l.a = AT(u64, w, 8); l.b = AT(u64, w, 24); l.c = AT(u64, w, 32);
		} else if (kind == 8) {
			l.kind = COPY; l.count = AT(u64, w, 16) / PAGE; l.a = AT(u64, w, 24); l.b = AT(u64, w, 32);
		} else if (kind == 9) {
			l.kind = FILL; l.count = AT(u64, w, 16) / PAGE; l.b = AT(u64, w, 32); l.c = AT(u32, w, 24);
		} else if (kind == 10) {
			l.kind = FILL; l.count = AT(u64, AT(u8 *, w, 0), 0) / PAGE; l.b = AT(u64, w, 32);
		} else if (kind == 13) {
			if (creating && !creating->system) creating->kept = AT(u64, w, 0);
			l.kind = FILL; l.count = AT(u64, w, 8) / PAGE; l.b = AT(u64, w, 0); l.c = AT(u64, AT(u8 *, w, 16), 0);
		} else {
			// The list of an MDL starts at 48.
			l.kind = SHOW;
			l.count = AT(u64, w, 24) + i;
			l.a = kind == 6 ? 0 : AT(u64, AT(u8 *, w, 40), 48 + 8ull * (AT(u32, w, 52) + i)) << 12;
		}
		*AT(struct line *, p, 0) = l;
		AT(u8 *, p, 0) += sizeof l;
		AT(u32, p, 8) -= sizeof l;
	}
	return OK;
}
static API u32 submit_virtual(void *adapter, void *s) {
	struct context *c = AT(struct context *, s, 0);
	u64 at = AT(u64, s, 8);
	u32 number = AT(u32, s, 40);
	if (AT(u32, s, 52) & 1) {                        // of the system: moves memory
		u32 bytes = AT(u32, s, 16);
		u8 *first = look(c->root, at, 0);
		// Another node goes on while one hangs.
		if (!c->system || hung && stuck == c->node) return INVALID;
		for (u32 i = 0; i < bytes; i += PAGE)
			if (!first || look(c->root, at + i, 0) != first + i) { report(9, number, at + i); return OK; }
		work(c, (struct line *)first, bytes / sizeof(struct line), number);
		return OK;
	}
	if (hung || AT(u32, s, 32) != PRIVATE || AT(u32, s, 36) > PRIVATE) return INVALID;
	again = AT(u32, s, 52) >> 7 & 1;
	struct line *l = (struct line *)look(c->root, at, 0);
	if (!l || (at & 4095) + AT(u32, s, 16) > PAGE) { report(9, number, at); return OK; }
	l = (struct line *)((u8 *)l + (at & 4095));
	if (l->kind == PART && (AT(u64, AT(u8 *, s, 24), 0) != PRESENT || AT(u32, s, 36))) { report(4, number, 0); return OK; }
#ifdef _WIN32
	// The first picture of a program, so the proof of the card
	if (l->kind == PART && fault == 'h') { hung = 3; stuck = c->node; return OK; }
	if (l->kind == PART && fault == 'c') *(volatile u32 *)8 = 1;
	if (l->kind == PART && fault == 'w') { finished[c->node & 31] = number; report(1, number, 0); return OK; }
#endif
	work(c, l, AT(u32, s, 16) / sizeof *l, number);
	return OK;
}
static API u32 nothing(void *adapter, void *p) { return OK; }
static API u32 preempt(void *adapter, void *p) {
	if (hung == 1 || hung == 3) return OK;           // it does not listen
	hung = 0;
	node = stuck;
	report(2, AT(u32, p, 0), finished[stuck & 31]);
	return OK;
}
// Pages of 64 KiB of the card in the addresses that the processor sees
int gpusim_windows;                                  // how many of them are in use
#ifdef _WIN32
static API u32 show(void *adapter, void *m) { return INVALID; }
static API u32 hide(void *adapter, void *u) { return INVALID; }
static void hide_all(void) {}
#else
static void see(u32 at, long from) {                 // from: -1 for nothing
	mmap(seen + (u64)at * STEP, STEP, from < 0 ? 0 : 3, from < 0 ? 0x32 : 0x11, from < 0 ? -1 : file, from < 0 ? 0 : from * STEP);
	gpusim_windows += (from >= 0) - mapped[at];
	mapped[at] = from >= 0;
}
static API u32 show(void *adapter, void *m) {
	u64 name = AT(u64, m, 0), count = AT(u64, m, 16);
	u32 *at = AT(u32 *, m, 24);
	u64 *from = AT(u64 *, m, 32);
	if (!gpusim_large || AT(u16, m, 8) != CARD || AT(u16, m, 10) || !count) return INVALID;
	if (name && (name < (u64)allocations || name >= (u64)(allocations + 256) || !AT(u32, name, 8))) return INVALID;
	for (u64 i = 0; i < count; i++)
		if (at[i] >= sizeof mapped || mapped[at[i]] || from[i] >= (VRAM - KEPT) / STEP) return INVALID;
	for (u64 i = 0; i < count; i++) see(at[i], from[i]);
	return OK;
}
static API u32 hide(void *adapter, void *u) {
	u32 *at = AT(u32 *, u, 8);
	if (!gpusim_large || AT(u16, u, 16) != CARD || AT(u16, u, 18)) return INVALID;
	for (u64 i = 0; i < AT(u64, u, 0); i++) {
		if (at[i] >= sizeof mapped) return INVALID;
		see(at[i], -1);
	}
	return OK;
}
static void hide_all(void) { for (u32 i = 0; i < sizeof mapped; i++) see(i, -1); }
#endif
static API u32 reset(void *adapter) {
	if (hung == 3) return INVALID;
	hide_all();
	for (int i = 0; i < 16; i++) contexts[i].works = 0;
	for (int i = 0; i < VRAM / 8; i++) ((u64 *)vram)[i] = 0xa5a5a5a5a5a5a5a5;
	for (int i = 0; i < WINDOW; i++) window[i] = 0;
	for (int i = 0; i < CACHE; i++) cache[i].entry = 0;
	hung = 0;
	return OK;
}

// Only with names of ours. The program gets each byte back changed.
static API u32 escape(void *adapter, void *e) {
	u64 device = AT(u64, e, 0), context = AT(u64, e, 32);
	u8 *data = AT(u8 *, e, 16);
	if (device && (device < (u64)devices || device >= (u64)(devices + 16) || !AT(u64, device, 0))) return INVALID;
	if (context && (context < (u64)contexts || context >= (u64)(contexts + 16))) return INVALID;
	if (device && !AT(u64, e, 40)) return INVALID;
	for (u32 i = 0; i < AT(u32, e, 24); i++) data[i] ^= device ? context ? 0xff : 0x0f : 0xf0;
	return OK;
}

void gpusim_table(u64 *f) {
#ifndef _WIN32
	if (!vram) {
		file = memfd_create("card", 0);
		ftruncate(file, MOST);
		vram = mmap(0, MOST, 3, 1, file, 0);
		seen = mmap(0, MOST, 0, 0x22, -1, 0);
	}
	for (int i = 0; i < 16; i++) contexts[i].used = devices[i].used = 0;
	for (int i = 0; i < 256; i++) allocations[i].used = 0;
	hung = 0;
#endif
	reset(0);
	f[92] = (u64)show; f[93] = (u64)hide;
	f[0] = (u64)add; f[1] = (u64)start; f[2] = f[3] = (u64)fine; f[7] = f[13] = (u64)fine; f[5] = (u64)interrupt; f[6] = (u64)dpc;
	f[16] = (u64)query; f[17] = (u64)create_device; f[18] = (u64)create_allocation; f[19] = (u64)destroy_allocation;
	f[26] = (u64)preempt; f[27] = (u64)build; f[31] = (u64)reset; f[32] = (u64)fine; f[33] = (u64)escape;
	f[49] = (u64)destroy_device; f[50] = (u64)open_allocation; f[51] = (u64)close_allocation; f[57] = (u64)create_context; f[58] = (u64)destroy_context;
	f[21] = (u64)standard; f[53] = (u64)present;
	f[89] = (u64)submit_virtual; f[90] = (u64)set_root; f[95] = (u64)create_process; f[96] = (u64)nothing;
}

#ifdef _WIN32
// ---- as a driver of its own ----------------------------------------------------
__declspec(dllimport) u32 IoGetDeviceObjectPointer(void *name, u32 access, void **file, void **device);
__declspec(dllimport) void *IoBuildDeviceIoControlRequest(u32 code, void *device, void *in, u32 in_bytes, void *out, u32 out_bytes, u8 internal, void *event, void *block);
__declspec(dllimport) u32 IofCallDriver(void *device, void *irp);
__declspec(dllimport) void *MmAllocateContiguousMemory(u64 bytes, u64 highest);
__declspec(dllimport) u64 MmGetPhysicalAddress(void *address);

void *memset(void *to, int value, u64 bytes) { for (u64 i = 0; i < bytes; i++) ((volatile u8 *)to)[i] = value; return to; }
void *memcpy(void *to, const void *from, u64 bytes) { for (u64 i = 0; i < bytes; i++) ((volatile u8 *)to)[i] = ((u8 *)from)[i]; return to; }

u32 DriverEntry(void *driver, void *path) {
	static u16 text[] = L"\\Device\\DxgKrnl";
	static u64 data[193];
	struct { u16 bytes, room; u16 *text; } name = {sizeof text - 2, sizeof text, text};
	void *file, *device;
	u64 block[2] = {0};
	u32 (*enter)(void *, void *, void *) = 0;
	fault = (u8)AT(u16 *, path, 8)[AT(u16, path, 0) / 2 - 1];
	vram = MmAllocateContiguousMemory(VRAM, ~0ull);
	if (!vram) return NO_MEMORY;
	direct = (u64)vram - MmGetPhysicalAddress(vram);
	u32 status = IoGetDeviceObjectPointer(&name, 0, &file, &device);
	if (status) return status;
	void *irp = IoBuildDeviceIoControlRequest(0x23003f, device, 0, 0, &enter, sizeof enter, 1, 0, block);
	if (!irp) return NO_MEMORY;
	status = IofCallDriver(device, irp);
	if (status || !enter) return status ? status : INVALID;
	AT(u32, data, 0) = 0xc004;                         // WDDM 2.7
	gpusim_table(data + 1);
	return enter(driver, path, data);
}
#endif
