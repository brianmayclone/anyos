// SPDX-License-Identifier: MIT
// One output of the model card, for its driver in a VM. It takes part in choosing a
// mode as a driver does, and checks that the picture is memory of the card. Nothing
// is seen anywhere: what arrives there is read back by the kernel.
typedef u32 (API *give1_t)(u64);
typedef u32 (API *call2_t)(u64, void *);
typedef u32 (API *call3_t)(u64, u64, void *);
typedef u32 (API *query_t)(u64, u32, void *);
typedef u32 (API *take_t)(u64, u32, void *, void *);
typedef u32 (API *give_t)(u64, u64);
typedef u32 (API *assign_t)(u64, u32, u64);
enum { CHILD_STATUS = 2 };     // DxgkCbIndicateChildStatus
#define F(t, table, i) AT(t, table, (i) * 8)

static const u32 sizes[][2] = {{160, 100}, {320, 200}};
_Static_assert(2 * ((320 * 4 * 200 + PAGE - 1) / PAGE) <= SHOWN, "the largest picture fits twice");
static struct { u64 allocation, address; u32 width, height, lit; } out;

static int first_pixel(u8 *target) {
	return out.lit && out.address < VRAM && target == vram + out.address;
}

static API u32 child_relations(void *device, u8 *list, u32 bytes) {
	if (bytes < 2 * 28) return INVALID;
	AT(u32, list, 0) = 1;       // a video output
	AT(u32, list, 4) = 5;
	AT(u32, list, 24) = 7;      // its number
	if (fault == 'a') {         // and one more, that never answers
		if (bytes < 3 * 28) return INVALID;
		AT(u32, list, 28) = 1;
		AT(u32, list, 32) = 5;
		AT(u32, list, 52) = 8;
	}
	return OK;
}
static API u32 child_status(void *device, void *status, u8 only) {
	if (AT(u32, status, 0) != 1 || AT(u32, status, 4) != 7) return INVALID;
	if (fault == 'a') { AT(u8, status, 8) = 0; return OK; }
	// At first it finds the monitor only while it is asked, and its answer is too old.
	static int found;
	// This one looks for it only when pictures may be disturbed, and reports nothing.
	if (fault == 'u' && !only) found = 1;
	AT(u8, status, 8) = found;
	if (fault == 'o') found = 1;       // the same without a report
	if (!found && fault != 'u') {
		u32 news[4] = {1, 7, 1, 0};
		found = 1;
		CB(call2_t, CHILD_STATUS)(AT(u64, interface, 8), news);
		if (fault == 'e') return INVALID;  // a report, but no answer
	}
	return OK;
}
static API u32 is_supported(void *device, void *a) { AT(u8, a, 8) = fault != 'y'; return OK; }

// Place 0 of this table is its version. The modes of the source and of the target, unless one is pinned
// As drivers since WDDM 2.2 it tells signals only after the system has read what the monitor says
// about itself. '3' = it also waits until the picture is chosen.
static int described, chosen, sends;
static u32 fill(void *table, u64 network, int target) {
	u64 set = 0, modes = 0, pinned = 0, mode;
	if (!target) chosen = 0;
	else if (!described || (fault == '3' && !chosen)) return OK;
	u32 number = target ? 7 : 0, at = target ? 7 : 2;
	if (F(take_t, table, at)(network, number, &set, &modes)) return INVALID;
	F(call2_t, modes, 3)(set, &pinned);
	if (pinned) F(give_t, modes, 4)(set, pinned);
	F(give_t, table, at + 1)(network, set);
	if (pinned) { chosen = 1; return OK; }
	if (F(take_t, table, at + 2)(network, number, &set, &modes)) return INVALID;
	for (int i = 0; i < 2; i++) {
		u32 w = sizes[i][0], h = sizes[i][1];
		if (F(call2_t, modes, 5)(set, &mode)) return INVALID;
		if (target) {
			AT(u32, mode, 8) = 255;
			AT(u32, mode, 12) = AT(u32, mode, 20) = w; AT(u32, mode, 16) = AT(u32, mode, 24) = h;
			AT(u32, mode, 28) = 75; AT(u32, mode, 32) = 1; AT(u32, mode, 64) = 2;
		} else {
			AT(u32, mode, 4) = 1;
			AT(u32, mode, 8) = AT(u32, mode, 16) = w; AT(u32, mode, 12) = AT(u32, mode, 20) = h;
			AT(u32, mode, 24) = w * 4; AT(u32, mode, 28) = 21; AT(u32, mode, 32) = 3; AT(u32, mode, 36) = 1;
		}
		if (F(give_t, modes, 6)(set, mode)) return INVALID;
	}
	return F(assign_t, table, at + 3)(network, number, set);
}
static API u32 modality(void *device, void *a) {
	void *table = 0;
	if (CB(query_t, 16)(AT(u64, a, 0), 1, &table) || !table) return INVALID;
	return fill(table, AT(u64, a, 0), 0) || fill(table, AT(u64, a, 0), 1) ? INVALID : OK;
}
static API u32 visibility(void *device, void *a) {
	if (AT(u32, a, 0)) return INVALID;
	if (AT(u8, a, 4) && !out.address) return INVALID;
	out.lit = AT(u8, a, 4);
	if (!out.lit) out.address = 0;
	return OK;
}
static API u32 commit(void *device, void *a) {
	u64 slot = ((AT(u64, a, 16)) - (u64)allocations) / 16;
	if (out.lit || slot >= 256 || !allocations[slot].used) return INVALID;
	out.allocation = AT(u64, a, 16);
	out.address = 0;
	return OK;
}
static API u32 source_address(void *device, void *a) {
	if (fault != '4') return INVALID;     // as a driver that takes planes: this is never called
	if (out.lit || AT(u32, a, 0) || AT(u32, a, 4) != CARD || (out.allocation && AT(u64, a, 16) != out.allocation) || AT(u32, a, 24) || AT(u32, a, 552) != 1) return INVALID;
	if (!AT(u64, a, 8) || AT(u64, a, 8) >= VRAM) return INVALID;
	out.address = AT(u64, a, 8);
	out.allocation = AT(u64, a, 16);
	return OK;
}
// The picture as the only plane. At first it is not ready.
static u64 turned;       // number of the last picture
static int turns;        // two pictures take turns
static API u32 planes(void *device, void *a) {
	static int ready;
	if (fault == '4' || AT(u32, a, 0) || AT(u32, a, 12) != 1) return INVALID;
	if (!ready++) return 0xc000022d;
	if (ready == 2 && AT(u32, a, 4) != 8) return INVALID;
	u8 *plane = AT(u8 **, a, 16)[0], *from = AT(u8 **, plane, 32)[0];
	if (AT(u32, plane, 16) != 5 || AT(u32, plane, 28) != 1 || AT(u32, plane, 108) != 1) return INVALID;
	if (AT(u32, plane, 84) != AT(u32, plane, 68) || !AT(u32, plane, 84) || !AT(u32, plane, 88)) return INVALID;
	if (!AT(u64, from, 0) || AT(u16, from, 16) != CARD || !AT(u64, from, 24) || AT(u64, from, 24) >= VRAM) return INVALID;
	// While it is lit, only a picture that is not the one on the monitor may come.
	if (out.lit && (out.address == AT(u64, from, 24) || AT(u64, plane, 8) != turned + 1)) return INVALID;
	turns = out.lit;
	turned = AT(u64, plane, 8);
	out.allocation = AT(u64, from, 8);
	out.address = AT(u64, from, 24);
	if (fault == '6') return OK;                 // never says that it is seen
	u64 seen[3], data[16];
	for (int i = 0; i < 16; i++) ((volatile u64 *)data)[i] = 0;
	seen[0] = seen[2] = 0;
	seen[1] = turned;
	AT(u32, data, 0) = 10;
	AT(u32, data, 8) = 7;
	AT(u32, data, 16) = 1;
	AT(u64, data, 24) = (u64)seen;
	CB(notify_t, 14)(AT(void *, interface, 8), (void *)data);
	return OK;
}
// Whether a picture that goes to the allocation of the output goes where it reads
static int seen_there(u64 opened, u64 address) {
	// With two pictures nothing is drawn into the one that is seen.
	if (turns && out.lit) return (opened ^ 1) != out.allocation;
	return !out.lit || (opened ^ 1) != out.allocation || address == out.address;
}
static int detects, reported = 1;
static API u32 detect(void *device, u32 *what) {
	u32 kind = *what >> 24 & 15;
	if (kind == 3 || kind == 4) { detects = kind == 3; return OK; }
	if (kind != 2 || !detects) return INVALID;
	// These cases test discovery by child_status alone. An independent
	// monitor report would supply output 7 even after a failed query.
	if (fault == 'a' || fault == 'e' || fault == 'o' || fault == 'u') {
		reported = 1;
		return OK;
	}
	reported = 0;
	return CB(give1_t, 40)(AT(u64, interface, 8));
}
static API u32 connection(void *device, void *a) {
	static u64 number;
	if (reported++) return 0xff;     // every report was taken
	AT(u64, a, 0) = ++number;
	AT(u32, a, 8) = 7 | 10 << 24; // there is a monitor at output 7
	AT(u32, a, 12) = 5;
	return OK;
}
static API u32 descriptor(void *device, u32 output, void *a) {
	u8 *to = AT(u8 *, a, 8);
	if (output != 7 || AT(u32, a, 4) != 128) return INVALID;
	if (AT(u32, a, 0)) return 0xc01d0002;        // the monitor has no more
	for (int i = 0; i < 128; i++) to[i] = i == 127 ? 255 : i == 0;
	if (fault == '5') {                          // it fits the small picture, not the large one
		to[54] = 1; to[56] = sizes[0][0]; to[59] = sizes[0][1];
		to[127] = 255 - 1 - sizes[0][0] - sizes[0][1];
	}
	described = 1;
	return OK;
}
static API u32 signal(void *device, void *a) {
	u32 *path = AT(u32 *, a, 32), flags = path[3];
	if (AT(u32, a, 24) != 1 || path[0] != 7 || path[2] != 8) return INVALID;
	sends = flags >> 2 & 1;
	static int removed;
	if (!sends) {                                // without a signal, and then not at all
		if (out.lit || ((flags & 3) == 3 && removed)) return INVALID;
		removed = (flags & 3) == 3;
		return OK;
	}
	removed = 0;
	if ((flags & 3) != 1 || out.lit) return INVALID;
	out.allocation = out.address = 0;
	return OK;
}
static void output_table(u64 *f) {
	f[9] = (u64)descriptor; f[118] = (u64)signal; f[123] = (u64)detect; f[124] = (u64)connection;
	f[7] = (u64)child_relations; f[8] = (u64)child_status; f[36] = (u64)is_supported; f[38] = (u64)modality;
	f[39] = (u64)source_address; f[104] = (u64)planes; f[40] = (u64)visibility; f[41] = (u64)commit;
}
