/* SPDX-License-Identifier: MIT
 * The first picture. The driver calls drm_client_setup once a card is ready:
 * every connected screen gets its preferred mode. The desktop takes the first
 * one, if it was asked to, all others show a test pattern. */
#include <linux/delay.h>
#include <linux/device.h>
#include <linux/iosys-map.h>
#include <linux/ktime.h>
#include <linux/slab.h>
#include <drm/clients/drm_client_setup.h>
#include <drm/drm_client.h>
#include <drm/drm_connector.h>
#include <drm/drm_crtc.h>
#include <drm/drm_device.h>
#include <drm/drm_drv.h>
#include <drm/drm_fourcc.h>
#include <drm/drm_framebuffer.h>
#include <drm/drm_modes.h>
#include <drm/drm_vblank.h>

#include "../../module/include/anyos_module.h"
#include "desktop.h"
const struct ak_pci *pci_function(void *device); /* drivers/linuxkpi/bus.c */

/* One buffer per screen, given back when the card goes away. */
struct picture {
	struct drm_client_dev client;
	struct drm_client_buffer *buffers[8];
	int screens;
	struct drm_client_buffer *desktop; /* the one in use there */
};
static void unregister(struct drm_client_dev *client)
{
	struct picture *p = container_of(client, struct picture, client);
	/* The desktop goes on drawing, so its memory is never given back. */
	for (int i = 0; i < p->screens; i++)
		if (p->buffers[i] != p->desktop)
			drm_client_framebuffer_delete(p->buffers[i]);
	drm_client_release(client);
	kfree(p);
}
static const struct drm_client_funcs functions = { .unregister = unregister };

/* Grey frame, eight colour bars and a ramp below them. */
static u32 colour(int x, int y, int w, int h)
{
	static const u32 bars[8] = { 0xffffff, 0xffff00, 0x00ffff, 0x00ff00, 0xff00ff, 0xff0000, 0x0000ff, 0 };
	if (x < 8 || y < 8 || x >= w - 8 || y >= h - 8)
		return 0x808080;
	return y < h * 3 / 4 ? bars[x * 8 / w] : x * 256 / w * 0x010101;
}
static struct drm_client_buffer *paint(struct drm_client_dev *client, int w, int h)
{
	struct drm_client_buffer *buffer = drm_client_framebuffer_create(client, w, h, DRM_FORMAT_XRGB8888);
	if (IS_ERR(buffer))
		return buffer;
	struct iosys_map map;
	int error = drm_client_buffer_vmap(buffer, &map);
	u32 *line = error == 0 ? kmalloc(w * 4, GFP_KERNEL) : NULL;
	for (int y = 0; line != NULL && y < h; y++) {
		for (int x = 0; x < w; x++)
			line[x] = colour(x, y, w, h);
		iosys_map_memcpy_to(&map, (size_t)y * buffer->fb->pitches[0], line, w * 4);
	}
	kfree(line);
	if (error == 0)
		drm_client_buffer_vunmap(buffer);
	return buffer;
}
/* The mapping stays as long as the buffer, in RAM or on the card. */
static bool give_to_desktop(struct drm_client_dev *client, struct drm_client_buffer *buffer)
{
	static const char *const kinds[] = { "i915", "amdgpu" };
	static const char *const names[] = { "Intel graphics driver (i915)", "AMD graphics driver (amdgpu)" };
	const char *name = "graphics driver module";
	for (int i = 0; i < ARRAY_SIZE(kinds); i++)
		if (strcmp(client->dev->driver->name, kinds[i]) == 0)
			name = names[i];
	struct iosys_map map;
	int error = card_hold_picture(buffer->gem, true);
	if (error != 0) {
		printf("picture: does not stay in its place (%d)\n", error);
		return false;
	}
	if (drm_client_buffer_vmap(buffer, &map) != 0) {
		card_hold_picture(buffer->gem, false);
		return false;
	}
	struct ak_display display = {
		.name = name, .picture = map.vaddr, .width = buffer->fb->width, .height = buffer->fb->height,
		.pitch = buffer->fb->pitches[0], .card = pci_function(client->dev->dev->bsddev),
	};
	desktop_copies(buffer);
	if (display.card != NULL && ak_display(&display))
		return true;
	drm_client_buffer_vunmap(buffer);
	card_hold_picture(buffer->gem, false);
	return false;
}
static bool built_in(const struct drm_mode_set *set)
{
	int type = set->num_connectors != 0 ? set->connectors[0]->connector_type : DRM_MODE_CONNECTOR_Unknown;
	return type == DRM_MODE_CONNECTOR_eDP || type == DRM_MODE_CONNECTOR_LVDS || type == DRM_MODE_CONNECTOR_DSI;
}
void drm_client_setup(struct drm_device *dev, const struct drm_format_info *format)
{
	struct picture *p = kzalloc(sizeof(*p), GFP_KERNEL);
	if (p == NULL)
		return;
	struct drm_client_dev *client = &p->client;
	int error = drm_client_init(dev, client, "anyos", &functions);
	if (error != 0) {
		printf("picture: no access to the card (%d)\n", error);
		kfree(p);
		return;
	}
	drm_client_register(client);
	struct drm_connector *connector;
	struct drm_connector_list_iter list;
	error = drm_client_modeset_probe(client, 0, 0);
	drm_connector_list_iter_begin(dev, &list);
	drm_for_each_connector_iter(connector, &list)
		printf("picture: %s %s\n", connector->name, connector->status == connector_status_connected ?
		    "connected" : "not connected");
	drm_connector_list_iter_end(&list);

	struct drm_mode_set *set, *first = NULL;
	mutex_lock(&client->modeset_mutex);
	drm_client_for_each_modeset(set, client) {
		if (set->mode == NULL || set->num_connectors == 0 || p->screens == ARRAY_SIZE(p->buffers))
			continue;
		struct drm_client_buffer *buffer = paint(client, set->mode->hdisplay, set->mode->vdisplay);
		if (IS_ERR(buffer)) {
			printf("picture: no buffer (%ld)\n", PTR_ERR(buffer));
			continue;
		}
		set->fb = buffer->fb;
		set->x = set->y = 0;
		p->buffers[p->screens++] = buffer;
	}
	mutex_unlock(&client->modeset_mutex);
	drm_client_for_each_modeset(set, client)
		if (set->fb != NULL && (first == NULL || (!built_in(first) && built_in(set))))
			first = set;
	if (p->screens == 0) {
		printf("picture: no screen (%d)\n", error);
		return;
	}
	if (ak_display_begin() < 0) {
		printf("picture: too late, the desktop uses the screen as it is\n");
		return;
	}
	error = drm_client_modeset_commit(client);
	/* Only a picture that is on a screen */
	for (int i = 0; error == 0 && i < p->screens; i++)
		if (p->buffers[i]->fb == first->fb && give_to_desktop(client, p->buffers[i]))
			p->desktop = p->buffers[i];
	/* AMD's display engine shows a still picture from a cache of its own, unless
	 * somebody waits for the next one. */
	if (p->desktop != NULL && strcmp(dev->driver->name, "amdgpu") == 0 && drm_crtc_vblank_get(first->crtc) != 0)
		printf("picture: the desktop may stand still\n");
	if (p->desktop != NULL)
		printf("picture: %s shows the desktop\n", first->connectors[0]->name);
	drm_client_for_each_modeset(set, client) {
		if (set->fb == NULL)
			continue;
		u64 before = 0, after = 0;
		if (error == 0 && drm_crtc_vblank_get(set->crtc) == 0) {
			before = drm_crtc_vblank_count(set->crtc);
			msleep(1000);
			after = drm_crtc_vblank_count(set->crtc);
			drm_crtc_vblank_put(set->crtc);
		}
		printf("picture: %s %dx%d, %d Hz wanted, result %d, %llu pictures in one second\n",
		    set->connectors[0]->name, set->mode->hdisplay, set->mode->vdisplay,
		    drm_mode_vrefresh(set->mode), error, after - before);
	}
}
