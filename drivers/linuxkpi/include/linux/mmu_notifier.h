/* SPDX-License-Identifier: MIT
 * Memory of programs for i915 (userptr). Held pages stay allocated, whatever
 * the program does, so nobody has to be told when it unmaps them. The driver
 * compares them before each use instead, see user-memory.patch. */
#ifndef ANYOS_LINUX_MMU_NOTIFIER_H
#define ANYOS_LINUX_MMU_NOTIFIER_H
#include <linux/mm.h>

struct mmu_notifier {
};
struct mmu_notifier_range {
	unsigned long start, end;
};
struct mmu_interval_notifier;
struct mmu_interval_notifier_ops {
	bool (*invalidate)(struct mmu_interval_notifier *, const struct mmu_notifier_range *, unsigned long);
};
struct mmu_interval_notifier {
	struct mm_struct *mm;
	uint32_t process;
};
int mmu_interval_notifier_insert(struct mmu_interval_notifier *, struct mm_struct *, unsigned long start,
    unsigned long bytes, const struct mmu_interval_notifier_ops *);
static inline void mmu_interval_notifier_remove(struct mmu_interval_notifier *n) {}
static inline void mmu_interval_set_seq(struct mmu_interval_notifier *n, unsigned long seq) {}
static inline unsigned long mmu_interval_read_begin(struct mmu_interval_notifier *n) { return 0; }
static inline bool mmu_interval_read_retry(struct mmu_interval_notifier *n, unsigned long seq) { return seq != 0; }

/* Whether the calling program is the one that the memory belongs to. */
bool anyos_user_owner(const struct mmu_interval_notifier *);
bool anyos_user_same(unsigned long start, size_t count, struct page **);
/* 0 when all of this could be held. */
int anyos_user_probe(unsigned long start, unsigned long bytes);

/* These pages belong to a program and not to the allocator of this layer. */
void anyos_user_unpin(struct page **, size_t count);
#undef unpin_user_pages
#define unpin_user_pages(pages, count) anyos_user_unpin(pages, count)
#endif
