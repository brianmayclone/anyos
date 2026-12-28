/* SPDX-License-Identifier: MIT
 * Ranges of numbers that do not overlap, each with a pointer. This has the names
 * and the results of Linux' maple tree, as far as nouveau uses them, on top of a
 * red-black tree. The caller holds a lock, as with MT_FLAGS_LOCK_EXTERN. */
#pragma once
#include <linux/err.h>
#include <linux/kernel.h>
#include <linux/rbtree.h>
#include <linux/slab.h>

struct maple_tree {
	struct rb_root root;
};
struct maple_range {
	struct rb_node node;
	unsigned long first, last;
	void *entry;
};
/* index and last are the range that was looked at, also if it is empty. */
struct ma_state {
	struct maple_tree *tree;
	unsigned long index, last;
	bool found; /* mas_find goes on behind last */
};

#define MT_FLAGS_LOCK_EXTERN 0
#define MA_STATE(name, mt, first, end) \
	struct ma_state name = { .tree = (mt), .index = (first), .last = (end) }

static inline void mt_init_flags(struct maple_tree *tree, unsigned flags)
{
	tree->root = RB_ROOT;
}

#define mt_set_external_lock(tree, lock) do { } while (0)

static inline bool mtree_empty(const struct maple_tree *tree)
{
	return !tree->root.rb_node;
}

/* The range with this number, else the one before and the one behind it. */
static inline struct maple_range *maple_at(struct maple_tree *tree, unsigned long number,
    struct maple_range **before, struct maple_range **behind)
{
	struct rb_node *node = tree->root.rb_node;

	*before = *behind = NULL;
	while (node) {
		struct maple_range *range = rb_entry(node, struct maple_range, node);

		if (number < range->first) {
			*behind = range;
			node = node->rb_left;
		} else if (number > range->last) {
			*before = range;
			node = node->rb_right;
		} else {
			return range;
		}
	}
	return NULL;
}

/* What is at index. Without an entry, index and last become the whole gap. */
static inline void *mas_walk(struct ma_state *mas)
{
	struct maple_range *before, *behind, *range = maple_at(mas->tree, mas->index, &before, &behind);

	if (range) {
		mas->index = range->first;
		mas->last = range->last;
		return range->entry;
	}
	mas->index = before ? before->last + 1 : 0;
	mas->last = behind ? behind->first - 1 : ULONG_MAX;
	return NULL;
}

/* Only for gaps, a used range is refused and stays. */
static inline int mas_store_gfp(struct ma_state *mas, void *entry, gfp_t flags)
{
	struct rb_node **link = &mas->tree->root.rb_node, *parent = NULL;
	struct maple_range *range = kmalloc(sizeof(*range), flags);

	if (!range)
		return -ENOMEM;
	*range = (struct maple_range){ .first = mas->index, .last = mas->last, .entry = entry };
	while (*link) {
		struct maple_range *other = rb_entry(*link, struct maple_range, node);

		parent = *link;
		if (range->last < other->first) {
			link = &parent->rb_left;
		} else if (range->first > other->last) {
			link = &parent->rb_right;
		} else {
			kfree(range);
			return -EEXIST;
		}
	}
	rb_link_node(&range->node, parent, link);
	rb_insert_color(&range->node, &mas->tree->root);
	return 0;
}

static inline void *mas_erase(struct ma_state *mas)
{
	struct maple_range *before, *behind, *range = maple_at(mas->tree, mas->index, &before, &behind);
	void *entry;

	if (!range)
		return NULL;
	entry = range->entry;
	mas->index = range->first;
	mas->last = range->last;
	rb_erase(&range->node, &mas->tree->root);
	kfree(range);
	return entry;
}

/* The next entry that touches index to max, NULL behind the last one. */
static inline void *mas_find(struct ma_state *mas, unsigned long max)
{
	struct maple_range *before, *behind, *range;
	unsigned long from = mas->index;

	if (mas->found) {
		if (mas->last >= max)
			return NULL;
		from = mas->last + 1;
	}
	range = maple_at(mas->tree, from, &before, &behind);
	if (!range)
		range = behind;
	if (!range || range->first > max)
		return NULL;
	mas->found = true;
	mas->index = range->first;
	mas->last = range->last;
	return range->entry;
}

#define mas_for_each(mas, entry, max) while (((entry) = mas_find((mas), (max))))

static inline void __mt_destroy(struct maple_tree *tree)
{
	struct rb_node *node;

	while ((node = rb_first(&tree->root))) {
		rb_erase(node, &tree->root);
		kfree(rb_entry(node, struct maple_range, node));
	}
}
