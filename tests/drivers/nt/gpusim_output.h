// SPDX-License-Identifier: MIT
// One output of the model card, for its driver in a VM. It takes part in choosing a
// mode as a driver does, and checks that the picture is memory of the card. Nothing
// is seen anywhere: what arrives there is read back by the kernel.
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
static u32 fill(void *table, u64 network, int target) {
	u64 set = 0, modes = 0, pinned = 0, mode;
	u32 number = target ? 7 : 0, at = target ? 7 : 2;
	if (F(take_t, table, at)(network, number, &set, &modes)) return INVALID;
	F(call2_t, modes, 3)(set, &pinned);
	if (pinned) F(give_t, modes, 4)(set, pinned);
	F(give_t, table, at + 1)(network, set);
	if (pinned) return OK;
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
	if (out.lit || AT(u32, a, 0) || AT(u32, a, 4) != CARD || AT(u64, a, 16) != out.allocation || AT(u32, a, 24) || AT(u32, a, 552) != 1) return INVALID;
	if (!AT(u64, a, 8) || AT(u64, a, 8) >= VRAM) return INVALID;
	out.address = AT(u64, a, 8);
	return OK;
}
// Whether a picture that goes to the allocation of the output goes where it reads
static int seen_there(u64 opened, u64 address) {
	return !out.lit || (opened ^ 1) != out.allocation || address == out.address;
}
static void output_table(u64 *f) {
	f[7] = (u64)child_relations; f[8] = (u64)child_status; f[36] = (u64)is_supported; f[38] = (u64)modality;
	f[39] = (u64)source_address; f[40] = (u64)visibility; f[41] = (u64)commit;
}
