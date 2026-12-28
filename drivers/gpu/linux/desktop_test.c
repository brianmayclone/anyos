/* SPDX-License-Identifier: MIT
 * Does the card copy the desktop correctly? For computers without a monitor, as
 * in the Hardware Lab: a picture that no screen shows, and a frame like the
 * compositor's, go through the same functions as the desktop. Runs only if
 * /System/etc/linuxkpi-desktop exists, see docs/hardware-lab.md. */
#include <linux/err.h>
#include <linux/slab.h>
#include <drm/drm_cache.h>
#include <drm/drm_client.h>
#include <drm/drm_fourcc.h>
#include <drm/drm_framebuffer.h>

#include "../../module/include/anyos_module.h"
#include "desktop.h"

enum { WIDTH = 1920, HEIGHT = 1080, OFFSET = 1024 /* the frame starts within a page */, AREAS = 300 };
#define BYTES (OFFSET + (size_t)WIDTH * HEIGHT * 4)
#define PAGES DIV_ROUND_UP(BYTES, PAGE_SIZE)

static u32 next(u32 *seed)
{
	*seed = *seed * 1664525u + 1013904223u;
	return *seed >> 8;
}

struct test {
	u32 *frame, *wanted; /* what the compositor wrote, what the picture has to be */
	struct iosys_map map;
	u32 pitch;
	uint64_t slowest;
};

/* New content in the frame, which the card copies. */
static bool area(struct test *t, const struct ak_display_copy *card, u32 x, u32 y, u32 w, u32 h, u32 *seed)
{
	for (u32 row = y; row < y + h; row++)
		for (u32 i = x; i < x + w; i++)
			t->frame[row * WIDTH + i] = t->wanted[row * WIDTH + i] = next(seed);
	uint64_t start = ak_time_ns();
	bool good = card->copy(card->context, x, y, w, h) == 1;
	t->slowest = max(t->slowest, ak_time_ns() - start);
	return good;
}
static u32 compare(struct test *t, u32 *line)
{
	u32 wrong = 0;
	/* No screen shows this picture, so parts may still be in a cache. */
	if (!t->map.is_iomem)
		drm_clflush_virt_range(t->map.vaddr, (size_t)t->pitch * HEIGHT);
	for (u32 y = 0; y < HEIGHT; y++) {
		memcpy(line, (const char *)t->map.vaddr + (size_t)y * t->pitch, WIDTH * 4);
		for (u32 x = 0; x < WIDTH; x++)
			wrong += line[x] != t->wanted[y * WIDTH + x];
	}
	return wrong;
}

static void run(struct test *t, const struct ak_display_copy *card, u32 *line)
{
	/* Corners, edges, one pixel, one row, one column */
	static const u16 special[][4] = {
		{ 0, 0, 1, 1 }, { WIDTH - 1, 0, 1, 1 }, { 0, HEIGHT - 1, 1, 1 }, { WIDTH - 1, HEIGHT - 1, 1, 1 },
		{ 0, 540, WIDTH, 1 }, { 961, 0, 1, HEIGHT }, { 1, 1, WIDTH - 2, HEIGHT - 2 }, { 15, 17, 1023, 767 },
	};
	u32 seed = 1, wrong = 0, copied = 0;
	bool good = true;

	/* Something else is there before, so that nothing is right by itself. */
	for (u32 y = 0; y < HEIGHT; y++) {
		memset32(line, 0x00555555, WIDTH);
		iosys_map_memcpy_to(&t->map, (size_t)y * t->pitch, line, WIDTH * 4);
	}
	memset32(t->wanted, 0x00555555, WIDTH * HEIGHT);
	/* The frame differs from the picture everywhere: a copy that is too large shows. */
	memset32(t->frame, 0x00AAAAAA, WIDTH * HEIGHT);
	for (u32 i = 0; good && i < ARRAY_SIZE(special); i++, copied++)
		good = area(t, card, special[i][0], special[i][1], special[i][2], special[i][3], &seed);
	wrong += compare(t, line);
	for (u32 i = 0; good && i < AREAS; i++, copied++) {
		u32 w = 1 + next(&seed) % (i % 3 == 0 ? WIDTH : 64), h = 1 + next(&seed) % (i % 3 == 0 ? HEIGHT : 64);
		good = area(t, card, next(&seed) % (WIDTH - w + 1), next(&seed) % (HEIGHT - h + 1), w, h, &seed);
	}
	wrong += compare(t, line);
	/* Whole pictures, as a program that fills the screen */
	uint64_t whole = 0;
	enum { ROUNDS = 20 };
	for (int i = 0; good && i < ROUNDS; i++, copied++) {
		t->slowest = 0;
		good = area(t, card, 0, 0, WIDTH, HEIGHT, &seed);
		whole += t->slowest;
	}
	wrong += compare(t, line);
	printf("desktop copies: %s, %u areas, %u pixels wrong, whole picture in %llu us\n",
	    good ? "result 0" : "failed", copied, wrong, (unsigned long long)whole / ROUNDS / 1000);
}

void desktop_test(struct drm_client_dev *client)
{
	size_t bytes;
	char *wanted = ak_file("/System/etc/linuxkpi-desktop", &bytes);
	if (wanted == NULL)
		return;
	ak_free(wanted);

	struct test t = { .wanted = kvmalloc((size_t)WIDTH * HEIGHT * 4, GFP_KERNEL) };
	uint64_t *pages = kvmalloc_array(PAGES, sizeof(*pages), GFP_KERNEL);
	u32 *line = kmalloc(WIDTH * 4, GFP_KERNEL);
	bool filled = pages != NULL && ak_pages_alloc(PAGES, 0, pages) == 1;
	void *frame = filled ? ak_map_pages(pages, PAGES, AK_CACHED) : NULL;
	struct drm_client_buffer *buffer = drm_client_framebuffer_create(client, WIDTH, HEIGHT, DRM_FORMAT_XRGB8888);
	bool given_back = true;
	if (IS_ERR(buffer)) {
		printf("desktop copies: failed, no picture (%ld)\n", PTR_ERR(buffer));
	} else if (frame == NULL || t.wanted == NULL || line == NULL || drm_client_buffer_vmap(buffer, &t.map) != 0) {
		printf("desktop copies: failed, no memory\n");
	} else {
		struct ak_display_copy card = desktop_functions(buffer->fb);
		t.frame = (u32 *)((char *)frame + OFFSET);
		t.pitch = buffer->fb->pitches[0];
		if (card.source(card.context, pages, PAGES, OFFSET, WIDTH * 4) == 1) {
			run(&t, &card, line);
			given_back = card.source(card.context, NULL, 0, 0, 0) == 1;
		} else {
			printf("desktop copies: failed, the card does not take the frame\n");
		}
		if (given_back)
			drm_client_buffer_vunmap(buffer);
	}
	/* A card that hangs may still write. Then the memory stays reserved. */
	if (given_back) {
		if (!IS_ERR(buffer))
			drm_client_framebuffer_delete(buffer);
		if (frame != NULL)
			ak_unmap(frame, PAGES * PAGE_SIZE);
		if (filled)
			ak_pages_free(PAGES, 0, pages);
	} else {
		printf("desktop copies: the card keeps the memory\n");
	}
	kvfree(pages);
	kvfree(t.wanted);
	kfree(line);
}
