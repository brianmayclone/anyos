/* SPDX-License-Identifier: MIT
 * The first picture. The driver calls drm_client_setup once a card is ready:
 * every connected screen gets its preferred mode. The desktop takes the first
 * one, if it was asked to, all others show a test pattern. */
#include <linux/delay.h>
#include <linux/device.h>
#include <linux/iosys-map.h>
#include <linux/ktime.h>
#include <linux/slab.h>
#include <linux/workqueue.h>
#include <drm/clients/drm_client_setup.h>
#include <drm/drm_client.h>
#include <drm/drm_connector.h>
#include <drm/drm_crtc.h>
#include <drm/drm_device.h>
#include <drm/drm_drv.h>
#include <drm/drm_fourcc.h>
#include <drm/drm_framebuffer.h>
#include <drm/drm_modes.h>
#include <drm/drm_print.h>
#include <drm/drm_vblank.h>

#include "../../module/include/anyos_module.h"
#include "desktop.h"
const struct ak_pci *pci_function(void *device); /* drivers/linuxkpi/bus.c */

#define MOST (64 << 20) /* bytes of the desktop's picture */
#define SIZES 32 /* as many as the desktop can list */

/* One buffer per screen, given back when the card goes away. */
struct picture {
	struct drm_client_dev client;
	struct drm_client_buffer *buffers[8];
	int screens;
	struct drm_client_buffer *desktop; /* the one in use there */
	struct drm_mode_set *set; /* its screen */
	struct drm_display_mode modes[SIZES]; /* one of each size, largest first */
	int sizes, preferred;
	int width, height; /* what the desktop uses */
	struct drm_crtc *awake; /* AMD: runs its interrupt for each picture */
	struct mutex lock; /* the desktop's screen, its sizes and its mode */
	struct delayed_work plugged;
};
static void unregister(struct drm_client_dev *client)
{
	struct picture *p = container_of(client, struct picture, client);
	cancel_delayed_work_sync(&p->plugged);
	/* The desktop goes on drawing, so its memory is never given back. */
	for (int i = 0; i < p->screens; i++)
		if (p->buffers[i] != p->desktop)
			drm_client_framebuffer_delete(p->buffers[i]);
	drm_client_release(client);
	kfree(p);
}
/* The driver still holds locks here. Plugs bounce, so wait a moment. */
static int hotplug(struct drm_client_dev *client)
{
	struct picture *p = container_of(client, struct picture, client);
	if (p->desktop != NULL)
		mod_delayed_work(system_wq, &p->plugged, HZ / 2);
	return 0;
}
static const struct drm_client_funcs functions = { .unregister = unregister, .hotplug = hotplug };

/* Grey frame, eight colour bars and a ramp below them. */
static u32 colour(int x, int y, int w, int h)
{
	static const u32 bars[8] = { 0xffffff, 0xffff00, 0x00ffff, 0x00ff00, 0xff00ff, 0xff0000, 0x0000ff, 0 };
	if (x < 8 || y < 8 || x >= w - 8 || y >= h - 8)
		return 0x808080;
	return y < h * 3 / 4 ? bars[x * 8 / w] : x * 256 / w * 0x010101;
}
/* The pattern has the size of the screen, the buffer may be larger. */
static struct drm_client_buffer *paint(struct drm_client_dev *client, int w, int h, int width, int height)
{
	struct drm_client_buffer *buffer = drm_client_framebuffer_create(client, width, height, DRM_FORMAT_XRGB8888);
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

static bool built_in(const struct drm_mode_set *set)
{
	int type = set->num_connectors != 0 ? set->connectors[0]->connector_type : DRM_MODE_CONNECTOR_Unknown;
	return type == DRM_MODE_CONNECTOR_eDP || type == DRM_MODE_CONNECTOR_LVDS || type == DRM_MODE_CONNECTOR_DSI;
}
/* Of two modes of one size: the one the monitor prefers, then the fastest that is
 * not faster than what the screen runs at now. */
static int rank(const struct drm_display_mode *m, const struct drm_display_mode *now)
{
	int rate = drm_mode_vrefresh(m);
	if (drm_mode_equal(m, now))
		return 10000;
	return rate <= drm_mode_vrefresh(now) ? rate : -rate;
}
static void add_size(struct picture *p, const struct drm_display_mode *m, const struct drm_display_mode *now)
{
	int at = 0;
	if (m->status != MODE_OK || m->flags & (DRM_MODE_FLAG_INTERLACE | DRM_MODE_FLAG_DBLSCAN)
	    || m->hdisplay < 640 || m->vdisplay < 480 || (u64)m->hdisplay * m->vdisplay * 4 > MOST)
		return;
	while (at < p->sizes && (p->modes[at].hdisplay > m->hdisplay
	    || (p->modes[at].hdisplay == m->hdisplay && p->modes[at].vdisplay > m->vdisplay)))
		at++;
	if (at < p->sizes && p->modes[at].hdisplay == m->hdisplay && p->modes[at].vdisplay == m->vdisplay) {
		if (rank(m, now) > rank(&p->modes[at], now))
			drm_mode_copy(&p->modes[at], m);
		return;
	}
	if (at == SIZES)
		return;
	if (p->sizes < SIZES)
		p->sizes++;
	for (int i = p->sizes - 1; i > at; i--)
		drm_mode_copy(&p->modes[i], &p->modes[i - 1]);
	drm_mode_init(&p->modes[at], m);
}
/* What the desktop can choose from. A built-in panel names only its own size, but
 * the card enlarges smaller ones. */
static void collect_sizes(struct picture *p, struct drm_mode_set *set)
{
	static const u16 common[][2] = { { 2560, 1600 }, { 2560, 1440 }, { 1920, 1200 }, { 1920, 1080 }, { 1680, 1050 },
	    { 1600, 900 }, { 1440, 900 }, { 1366, 768 }, { 1280, 800 }, { 1280, 720 }, { 1024, 768 }, { 800, 600 } };
	struct drm_device *dev = p->client.dev;
	struct drm_display_mode *m;
	const int width = set->mode->hdisplay, height = set->mode->vdisplay;
	p->sizes = 0;
	add_size(p, set->mode, set->mode);
	mutex_lock(&dev->mode_config.mutex);
	list_for_each_entry(m, &set->connectors[0]->modes, head)
		add_size(p, m, set->mode);
	mutex_unlock(&dev->mode_config.mutex);
	for (int i = 0; built_in(set) && i < ARRAY_SIZE(common); i++) {
		if (common[i][0] > set->mode->hdisplay || common[i][1] > set->mode->vdisplay)
			continue;
		m = drm_cvt_mode(dev, common[i][0], common[i][1], 60, false, false, false);
		if (m != NULL)
			add_size(p, m, set->mode);
		drm_mode_destroy(dev, m);
	}
	for (int i = 0; i < p->sizes; i++)
		if (p->modes[i].hdisplay == width && p->modes[i].vdisplay == height)
			p->preferred = i;
}
/* The largest of all sizes, so that the picture keeps its place for each. */
static struct drm_client_buffer *paint_desktop(struct picture *p, const struct drm_display_mode *now)
{
	int width = 0, height = 0;
	for (int i = 0; i < p->sizes; i++) {
		width = max_t(int, width, p->modes[i].hdisplay);
		height = max_t(int, height, p->modes[i].vdisplay);
	}
	if ((u64)width * height * 4 <= MOST) {
		struct drm_client_buffer *buffer = paint(&p->client, now->hdisplay, now->vdisplay, width, height);
		if (!IS_ERR(buffer))
			return buffer;
	}
	return paint(&p->client, now->hdisplay, now->vdisplay, now->hdisplay, now->vdisplay);
}

/* AMD's display engine shows a still picture from a cache of its own, unless
 * somebody waits for the next one. */
static void stay_awake(struct picture *p)
{
	struct drm_crtc *now = p->set->crtc;
	if (strcmp(now->dev->driver->name, "amdgpu") != 0 || p->awake == now)
		return;
	if (drm_crtc_vblank_get(now) != 0) {
		printf("picture: the desktop may stand still\n");
		return;
	}
	if (p->awake != NULL)
		drm_crtc_vblank_put(p->awake);
	p->awake = now;
}
/* The desktop asks from a program's thread. A mode is set in a worker, as the
 * drivers do it themselves: it calculates with floating point and needs stack. */
struct change {
	struct work_struct work;
	struct picture *picture;
	const struct drm_display_mode *mode;
	int error;
};
static void change_mode(struct work_struct *work)
{
	struct change *c = container_of(work, struct change, work);
	struct drm_client_dev *client = &c->picture->client;
	struct drm_mode_set *set = c->picture->set;
	struct drm_display_mode *new = drm_mode_duplicate(client->dev, c->mode), *old;
	c->error = -ENOMEM;
	if (new == NULL)
		return;
	if (set->fb == NULL) { /* no monitor */
		drm_mode_destroy(client->dev, new);
		c->error = -ENODEV;
		return;
	}
	mutex_lock(&client->modeset_mutex);
	old = set->mode;
	set->mode = new;
	mutex_unlock(&client->modeset_mutex);
	c->error = drm_client_modeset_check(client);
	bool touched = c->error == 0;
	if (touched)
		c->error = drm_client_modeset_commit(client);
	if (c->error != 0) {
		mutex_lock(&client->modeset_mutex);
		set->mode = old;
		mutex_unlock(&client->modeset_mutex);
		old = new;
		if (touched && drm_client_modeset_commit(client) != 0)
			printf("picture: the old size does not come back\n");
	}
	drm_mode_destroy(client->dev, old);
	if (c->error == 0) {
		c->picture->width = c->mode->hdisplay;
		c->picture->height = c->mode->vdisplay;
		stay_awake(c->picture);
	}
}
static int set_size(void *context, uint32_t width, uint32_t height)
{
	struct change c = { .picture = context, .error = -EINVAL };
	mutex_lock(&c.picture->lock);
	for (int i = 0; i < c.picture->sizes; i++)
		if (c.picture->modes[i].hdisplay == width && c.picture->modes[i].vdisplay == height)
			c.mode = &c.picture->modes[i];
	if (c.mode != NULL) {
		INIT_WORK_ONSTACK(&c.work, change_mode);
		schedule_work(&c.work);
		flush_work(&c.work);
		destroy_work_on_stack(&c.work);
	}
	printf("picture: %ux%u, %d Hz wanted, result %d\n", width, height,
	    c.mode != NULL ? drm_mode_vrefresh(c.mode) : 0, c.error);
	mutex_unlock(&c.picture->lock);
	return c.error == 0;
}
static void offer_sizes(struct picture *p, const struct drm_framebuffer *fb)
{
	uint32_t sizes[SIZES][2];
	struct ak_display_modes modes = { .sizes = sizes, .set = set_size, .context = p };
	for (int turn = -1; turn < p->sizes; turn++) { /* the preferred one first */
		const struct drm_display_mode *m = &p->modes[turn < 0 ? p->preferred : turn];
		if (p->sizes == 0 || turn == p->preferred || m->hdisplay > fb->width || m->vdisplay > fb->height)
			continue;
		sizes[modes.count][0] = m->hdisplay;
		sizes[modes.count++][1] = m->vdisplay;
	}
	struct mutex *described = &p->client.dev->mode_config.mutex;
	mutex_lock(described);
	const struct drm_property_blob *edid = p->set->connectors[0]->edid_blob_ptr;
	uint8_t *copy = edid != NULL ? kmemdup(edid->data, edid->length, GFP_KERNEL) : NULL;
	modes.edid = copy;
	modes.edid_size = copy != NULL ? edid->length : 0;
	mutex_unlock(described);
	mutex_unlock(&p->lock);
	ak_display_modes(&modes);
	kfree(copy);
	mutex_lock(&p->lock);
}
/* Another monitor, or the same one again. If the desktop's connector is empty and
 * another one is not, the desktop moves there. Without any monitor the picture
 * stays as it is, and set_size fails until there is one. */
static bool choose_screen(struct picture *p)
{
	struct drm_client_dev *client = &p->client;
	struct drm_device *dev = client->dev;
	struct drm_mode_set *set, *first = NULL;
	drm_client_modeset_probe(client, 0, 0);
	mutex_lock(&client->modeset_mutex);
	drm_client_for_each_modeset(set, client)
		if (set->mode != NULL && set->num_connectors != 0 && (first == NULL || (!built_in(first) && built_in(set))))
			first = set;
	drm_client_for_each_modeset(set, client) {
		if (set == first || set->mode == NULL)
			continue;
		/* The test pictures of other screens end here. */
		drm_mode_destroy(dev, set->mode);
		set->mode = NULL;
		for (int i = 0; i < set->num_connectors; i++)
			drm_connector_put(set->connectors[i]);
		set->num_connectors = 0;
	}
	if (first != NULL) {
		first->fb = p->desktop->fb;
		first->x = first->y = 0;
		p->set = first;
	}
	mutex_unlock(&client->modeset_mutex);
	return first != NULL;
}
static void plugged(struct work_struct *work)
{
	struct picture *p = container_of(to_delayed_work(work), struct picture, plugged);
	mutex_lock(&p->lock);
	int width = p->width, height = p->height;
	if (choose_screen(p)) {
		collect_sizes(p, p->set);
		/* The desktop stays as large as it is, if the monitor can show that. */
		struct change c = { .picture = p, .error = -EINVAL };
		for (int i = 0; i < p->sizes; i++)
			if (p->modes[i].hdisplay == width && p->modes[i].vdisplay == height)
				c.mode = &p->modes[i];
		if (c.mode != NULL)
			change_mode(&c.work);
		printf("picture: %s, %d sizes, the present one %s\n", p->set->connectors[0]->name, p->sizes,
		    c.mode == NULL ? "is missing" : c.error != 0 ? "is refused" : "stays");
		offer_sizes(p, p->desktop->fb);
	}
	mutex_unlock(&p->lock);
}
/* The mapping stays as long as the buffer, in RAM or on the card. */
static bool give_to_desktop(struct picture *p, struct drm_client_buffer *buffer, int width, int height)
{
	struct drm_client_dev *client = &p->client;
	static const char *const kinds[] = { "i915", "amdgpu", "nouveau" };
	static const char *const names[] = { "Intel graphics driver (i915)", "AMD graphics driver (amdgpu)",
	    "NVIDIA graphics driver (nouveau)" };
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
		.name = name, .picture = map.vaddr, .width = width, .height = height,
		.pitch = buffer->fb->pitches[0], .card = pci_function(client->dev->dev->bsddev),
	};
	desktop_copies(buffer);
	if (p->set != NULL)
		offer_sizes(p, buffer->fb);
	if (display.card != NULL && ak_display(&display))
		return true;
	drm_client_buffer_vunmap(buffer);
	card_hold_picture(buffer->gem, false);
	return false;
}
/* Computers in a data centre have no monitor. /System/etc/linuxkpi-screen, only in
 * test images, says what to do then: with the name of a connector, such as
 * HDMI-A-1, the card sends its picture there as if there was a monitor. With
 * anything else the desktop gets a picture that no screen shows. Without the
 * file the desktop stays on the firmware's picture. */
enum { NO_SCREEN_WIDTH = 1920, NO_SCREEN_HEIGHT = 1080 };
static bool without_monitor(struct drm_device *dev)
{
	size_t bytes;
	char *text = ak_file("/System/etc/linuxkpi-screen", &bytes);
	if (text == NULL)
		return false;
	struct drm_connector *connector;
	struct drm_connector_list_iter list;
	drm_connector_list_iter_begin(dev, &list);
	drm_for_each_connector_iter(connector, &list) {
		size_t length = strlen(connector->name);
		if (length > bytes || memcmp(connector->name, text, length) != 0 || (length < bytes && text[length] > ' '))
			continue;
		printf("picture: %s is used without asking for a monitor\n", connector->name);
		mutex_lock(&dev->mode_config.mutex);
		connector->force = DRM_FORCE_ON;
		connector->cmdline_mode = (struct drm_cmdline_mode){ .specified = true, .refresh_specified = true,
		    .xres = NO_SCREEN_WIDTH, .yres = NO_SCREEN_HEIGHT, .refresh = 60 };
		mutex_unlock(&dev->mode_config.mutex);
	}
	drm_connector_list_iter_end(&list);
	ak_free(text);
	return true;
}
static void show_without_screen(struct picture *p)
{
	if (ak_display_begin() != 1)
		return;
	struct drm_client_buffer *buffer = paint(&p->client, NO_SCREEN_WIDTH, NO_SCREEN_HEIGHT, NO_SCREEN_WIDTH, NO_SCREEN_HEIGHT);
	if (IS_ERR(buffer)) {
		printf("picture: no buffer (%ld)\n", PTR_ERR(buffer));
		return;
	}
	mutex_lock(&p->lock);
	p->buffers[p->screens++] = buffer;
	p->width = NO_SCREEN_WIDTH;
	p->height = NO_SCREEN_HEIGHT;
	if (give_to_desktop(p, buffer, p->width, p->height))
		p->desktop = buffer;
	mutex_unlock(&p->lock);
	printf("picture: %s\n", p->desktop != NULL ? "the desktop is in memory, no screen shows it" : "the desktop does not take it");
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
	mutex_init(&p->lock);
	INIT_DELAYED_WORK(&p->plugged, plugged);
	/* Test images: everything the driver tells about screens goes into the log. */
	size_t bytes;
	char *wanted = ak_file("/System/etc/linuxkpi-debug", &bytes);
	if (wanted != NULL)
		__drm_debug = DRM_UT_DRIVER | DRM_UT_KMS;
	ak_free(wanted);
	desktop_test(client);
	bool alone = without_monitor(dev);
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
	drm_client_for_each_modeset(set, client)
		if (set->mode != NULL && set->num_connectors != 0 && (first == NULL || (!built_in(first) && built_in(set))))
			first = set;
	if (first != NULL)
		collect_sizes(p, first);
	drm_client_for_each_modeset(set, client) {
		if (set->mode == NULL || set->num_connectors == 0 || p->screens == ARRAY_SIZE(p->buffers))
			continue;
		struct drm_client_buffer *buffer = set == first ? paint_desktop(p, set->mode) :
		    paint(client, set->mode->hdisplay, set->mode->vdisplay, set->mode->hdisplay, set->mode->vdisplay);
		if (IS_ERR(buffer)) {
			printf("picture: no buffer (%ld)\n", PTR_ERR(buffer));
			continue;
		}
		set->fb = buffer->fb;
		set->x = set->y = 0;
		p->buffers[p->screens++] = buffer;
	}
	mutex_unlock(&client->modeset_mutex);
	if (first != NULL && first->fb == NULL) { /* another one that has a buffer */
		first = NULL;
		drm_client_for_each_modeset(set, client)
			if (set->fb != NULL && first == NULL)
				first = set;
		p->sizes = 0;
	}
	p->set = first;
	if (p->screens == 0) {
		printf("picture: no screen (%d)\n", error);
		if (alone)
			show_without_screen(p);
		return;
	}
	if (ak_display_begin() < 0) {
		printf("picture: too late, the desktop uses the screen as it is\n");
		return;
	}
	error = drm_client_modeset_commit(client);
	mutex_lock(&p->lock);
	p->width = first->mode->hdisplay;
	p->height = first->mode->vdisplay;
	/* Only a picture that is on a screen */
	for (int i = 0; error == 0 && i < p->screens; i++)
		if (p->buffers[i]->fb == first->fb && give_to_desktop(p, p->buffers[i], p->width, p->height))
			p->desktop = p->buffers[i];
	if (p->desktop != NULL)
		stay_awake(p);
	mutex_unlock(&p->lock);
	if (p->desktop != NULL)
		printf("picture: %s shows the desktop\n", first->connectors[0]->name);
	drm_client_for_each_modeset(set, client) {
		u64 before = 0, after = 0;
		mutex_lock(&p->lock); /* the desktop may already change its mode */
		bool shown = set->fb != NULL && set->mode != NULL && set->num_connectors != 0;
		int width = shown ? set->mode->hdisplay : 0, height = shown ? set->mode->vdisplay : 0;
		int rate = shown ? drm_mode_vrefresh(set->mode) : 0;
		const char *name = shown ? set->connectors[0]->name : NULL;
		mutex_unlock(&p->lock);
		if (!shown)
			continue;
		if (error == 0 && drm_crtc_vblank_get(set->crtc) == 0) {
			before = drm_crtc_vblank_count(set->crtc);
			msleep(1000);
			after = drm_crtc_vblank_count(set->crtc);
			drm_crtc_vblank_put(set->crtc);
		}
		printf("picture: %s %dx%d, %d Hz wanted, result %d, %llu pictures in one second\n",
		    name, width, height, rate, error, after - before);
	}
}
