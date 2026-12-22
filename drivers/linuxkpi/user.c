/* SPDX-License-Identifier: MIT
 * Memory of programs that a card reads and writes directly. */
#include <sys/param.h>
#include <linux/mmu_notifier.h>
#include <linux/sched.h>
#include "anyos_module.h"

int mmu_interval_notifier_insert(struct mmu_interval_notifier *n, struct mm_struct *mm, unsigned long start,
    unsigned long bytes, const struct mmu_interval_notifier_ops *ops)
{
	n->mm = mm;
	n->process = ak_process(NULL);
	return n->process != 0 ? 0 : -EINVAL;
}
bool anyos_user_owner(const struct mmu_interval_notifier *n) { return n->process == ak_process(NULL); }

enum { PART = 64 };

/* Read-only memory is not supported, so write does not matter. */
int __get_user_pages_fast(unsigned long start, int count, int write, struct page **pages)
{
	uint64_t at[PART];
	size_t want = MIN(count, PART), held = ak_user_hold(start, want, at);
	for (size_t i = 0; i < held; i++) {
		pages[i] = PHYS_TO_VM_PAGE(at[i]);
		if (pages[i] == NULL) {
			ak_user_release(held - i, at + i);
			held = i;
		}
	}
	return held != 0 ? (int)held : -EFAULT;
}
void anyos_user_unpin(struct page **pages, size_t count)
{
	for (size_t i = 0; i < count; i++) {
		uint64_t at = VM_PAGE_TO_PHYS(pages[i]);
		ak_user_release(1, &at);
	}
}
bool anyos_user_same(unsigned long start, size_t count, struct page **pages)
{
	for (size_t i = 0; i < count; i++) {
		uint64_t at = VM_PAGE_TO_PHYS(pages[i]);
		if (!ak_user_same(start + ptoa(i), 1, &at))
			return false;
	}
	return true;
}
int anyos_user_probe(unsigned long start, unsigned long bytes)
{
	uint64_t at[PART];
	for (size_t left = atop(bytes); left != 0;) {
		size_t want = MIN(left, PART), held = ak_user_hold(start, want, at);
		ak_user_release(held, at);
		if (held != want)
			return -EFAULT;
		start += ptoa(held);
		left -= held;
	}
	return 0;
}
