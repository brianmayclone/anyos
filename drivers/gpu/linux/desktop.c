/* SPDX-License-Identifier: MIT
 * The card fetches what has changed on the desktop from the compositor's memory.
 * That memory reaches the driver like a buffer of another device, by dma-buf, so
 * the driver needs nothing special for it. */
#include <linux/dma-buf.h>
#include <linux/err.h>
#include <linux/scatterlist.h>
#include <linux/slab.h>
#include <drm/drm_client.h>
#include <drm/drm_drv.h>
#include <drm/drm_framebuffer.h>
#include <drm/drm_gem.h>

#include "../../module/include/anyos_module.h"
#include "desktop.h"

/* The frame: runs of pages, without struct page */
struct frame {
	unsigned runs;
	struct { u64 address, bytes; } run[];
};
static struct sg_table *frame_map(struct dma_buf_attachment *attachment, enum dma_data_direction direction)
{
	const struct frame *f = attachment->dmabuf->priv;
	struct sg_table *table = kzalloc(sizeof(*table), GFP_KERNEL);
	if (table == NULL || sg_alloc_table(table, f->runs, GFP_KERNEL) != 0) {
		kfree(table);
		return ERR_PTR(-ENOMEM);
	}
	struct scatterlist *sg;
	int i;
	for_each_sg(table->sgl, sg, f->runs, i) {
		sg->length = f->run[i].bytes;
		sg_dma_len(sg) = f->run[i].bytes;
		sg_dma_address(sg) = f->run[i].address;
	}
	return table;
}
static void frame_unmap(struct dma_buf_attachment *attachment, struct sg_table *table, enum dma_data_direction direction)
{
	sg_free_table(table);
	kfree(table);
}
static void frame_release(struct dma_buf *buffer)
{
	kvfree(buffer->priv);
}
static const struct dma_buf_ops frame_ops = {
	.map_dma_buf = frame_map, .unmap_dma_buf = frame_unmap, .release = frame_release,
};
static struct dma_buf *export(const u64 *pages, size_t count)
{
	struct frame *f = kvzalloc(struct_size(f, run, count), GFP_KERNEL);
	if (f == NULL)
		return ERR_PTR(-ENOMEM);
	for (size_t i = 0; i < count; i++) {
		if (f->runs != 0 && f->run[f->runs - 1].address + f->run[f->runs - 1].bytes == pages[i]
		    && f->run[f->runs - 1].bytes < 1 << 30) {
			f->run[f->runs - 1].bytes += PAGE_SIZE;
			continue;
		}
		f->run[f->runs].address = pages[i];
		f->run[f->runs++].bytes = PAGE_SIZE;
	}
	DEFINE_DMA_BUF_EXPORT_INFO(info);
	info.ops = &frame_ops;
	info.size = count * PAGE_SIZE;
	info.flags = O_RDWR;
	info.priv = f;
	struct dma_buf *buffer = dma_buf_export(&info);
	if (IS_ERR(buffer))
		kvfree(f);
	return buffer;
}

static struct {
	struct drm_framebuffer *screen;
	struct drm_gem_object *source;
	u32 offset, pitch;
	void *card;
} desktop;

static int take_away(void)
{
	if (desktop.source == NULL)
		return 1;
	if (card_copy_stop(desktop.card) != 0)
		return 0;
	drm_gem_object_put(desktop.source);
	desktop.source = NULL;
	return 1;
}
static int source(void *context, const uint64_t *pages, size_t count, uint32_t offset, uint32_t pitch)
{
	if (!take_away())
		return 0;
	if (pages == NULL)
		return 1;
	struct drm_device *dev = desktop.screen->dev;
	struct dma_buf *buffer = export(pages, count);
	if (IS_ERR(buffer)) {
		printf("desktop: no buffer for the frame (%ld)\n", PTR_ERR(buffer));
		return 0;
	}
	struct drm_gem_object *object = dev->driver->gem_prime_import(dev, buffer);
	dma_buf_put(buffer); /* the object has its own reference */
	if (IS_ERR(object)) {
		printf("desktop: the driver does not take the frame (%ld)\n", PTR_ERR(object));
		return 0;
	}
	int error = card_copy_start(desktop.screen->obj[0], object, &desktop.card);
	if (error != 0) {
		printf("desktop: the card cannot copy (%d)\n", error);
		drm_gem_object_put(object);
		return 0;
	}
	desktop.source = object;
	desktop.offset = offset;
	desktop.pitch = pitch;
	return 1;
}
static int copy(void *context, uint32_t x, uint32_t y, uint32_t width, uint32_t height)
{
	const struct drm_framebuffer *fb = desktop.screen;
	if (desktop.source == NULL || width == 0 || height == 0 || x + width > fb->width || y + height > fb->height)
		return 0;
	struct card_copy c = {
		.from = desktop.offset + (u64)y * desktop.pitch + x * 4, .from_pitch = desktop.pitch,
		.to = fb->offsets[0] + (u64)y * fb->pitches[0] + x * 4, .to_pitch = fb->pitches[0],
		.bytes = width * 4, .rows = height,
	};
	int error = card_copy(desktop.card, &c);
	if (error != 0)
		printf("desktop: copying failed (%d)\n", error);
	return error == 0;
}
struct ak_display_copy desktop_functions(struct drm_framebuffer *picture)
{
	desktop.screen = picture;
	return (struct ak_display_copy){ source, copy, NULL };
}
void desktop_copies(struct drm_client_buffer *buffer)
{
	struct ak_display_copy functions = desktop_functions(buffer->fb);
	ak_display_copy(&functions);
}
