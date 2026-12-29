// SPDX-License-Identifier: MIT
// Only indices, never pointers, in Win64's per-thread WXE scratch between
// the CRT errno (0x810) and the TLS generations (0x900).
typedef struct {
  uint64_t groups;
  uint64_t bits[(SURFACES + 63) / 64];
} PendingFrames;
_Static_assert(0x818 + sizeof(PendingFrames) <= 0x900, "pending display slots");
static PendingFrames *pending_frames(void) {
  uintptr_t teb;
  __asm__ volatile ("movq %%gs:0x30, %0" : "=r"(teb));
  return (PendingFrames *)(teb + 0x818);
}
static void queue_frame(unsigned i) {
  PendingFrames *p = pending_frames();
  p->bits[i / 64] |= UINT64_C(1) << (i % 64);
  p->groups |= UINT64_C(1) << (i / 64);
}

int wxe_dc_present(Handle);
static int present_fitted(Handle id);
// Only the calling thread's pending slots. A released or resized surface
// can already be clean and a destroyed slot may now belong to another UI.
void wxe_present_pending(void) {
  PendingFrames *p = pending_frames();
  uint64_t groups = p->groups;
  if (!groups) return;
  unsigned error = GetLastError(), tid = GetCurrentThreadId();
  p->groups = 0;
  for (; groups; groups &= groups - 1) {
    unsigned group = __builtin_ctzll(groups);
    if (group >= sizeof p->bits / sizeof p->bits[0]) break;
    uint64_t bits = p->bits[group];
    p->bits[group] = 0;
    for (; bits; bits &= bits - 1) {
      unsigned i = group * 64 + __builtin_ctzll(bits);
      if (i >= SURFACES) break;
      Surface *s = &surfaces[i];
      Handle id = __atomic_load_n(&s->owner, __ATOMIC_ACQUIRE);
      if (id && id != UINTPTR_MAX && __atomic_load_n(&s->writer, __ATOMIC_ACQUIRE) == tid &&
          s->dc.dirty && is_display_dc(id) && !present_fitted(id))
        queue_frame(i);
    }
  }
  SetLastError(error);
}
