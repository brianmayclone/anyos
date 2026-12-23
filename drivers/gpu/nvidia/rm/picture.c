/* SPDX-License-Identifier: MIT
 * The first picture. One screen, the built-in one first, gets its preferred
 * mode. It shows the desktop, if that was asked to use it, else a test pattern.
 * The order of the steps follows NVIDIA's own driver for Linux (nvidia-drm). */
#include "gpu.h"
#include "nvkms.h"
#include "nvkms-kapi.h"
#include "nvkms-kapi-private.h"

static struct NvKmsKapiFunctionsTable kms;

/* Large structures. They are too many bytes for a stack. */
struct work {
	struct NvKmsKapiDeviceResourcesInfo resources;
	struct NvKmsKapiDynamicDisplayParams state;
	struct NvKmsKapiStaticDisplayInfo display, chosen;
	struct NvKmsKapiDisplayMode mode, best;
	struct NvKmsKapiRequestedModeSetConfig config;
	struct NvKmsKapiModeSetReplyConfig reply;
	NvKmsKapiDisplay displays[NVKMS_KAPI_MAX_CONNECTORS];
};

/* Grey frame, eight colour bars and a ramp below them, as in gpu/linux/picture.c. */
static NvU32 colour(NvU32 x, NvU32 y, NvU32 w, NvU32 h)
{
	static const NvU32 bars[8] = { 0xffffff, 0xffff00, 0x00ffff, 0x00ff00, 0xff00ff, 0xff0000, 0x0000ff, 0 };
	if (x < 8 || y < 8 || x >= w - 8 || y >= h - 8)
		return 0x808080;
	return y < h * 3 / 4 ? bars[x * 8 / w] : x * 256 / w * 0x010101;
}

static int find_mode(struct NvKmsKapiDevice *device, NvKmsKapiDisplay display, struct work *w)
{
	int found = 0;
	for (NvU32 i = 0;; i++) {
		NvBool valid = NV_FALSE, preferred = NV_FALSE;
		if (kms.getDisplayMode(device, display, i, &w->mode, &valid, &preferred) <= 0)
			return found;
		if (!valid || (found && !preferred))
			continue;
		w->best = w->mode;
		found = 1;
		if (preferred)
			return 1;
	}
}
static int find_display(struct NvKmsKapiDevice *device, struct work *w)
{
	NvU32 count = ARRAY_LEN(w->displays);
	int found = 0;
	if (!kms.getDisplays(device, &count, w->displays))
		return 0;
	for (NvU32 i = 0; i < count && i < ARRAY_LEN(w->displays); i++) {
		memset(&w->state, 0, sizeof w->state);
		w->state.handle = w->displays[i];
		if (!kms.getStaticDisplayInfo(device, w->displays[i], &w->display) ||
		    !kms.getDynamicDisplayInfo(device, &w->state) || !w->state.connected || !w->display.headMask)
			continue;
		say("picture: display %x is connected%s", w->displays[i], w->display.internal ? ", built in" : "");
		if (!found || (w->display.internal && !w->chosen.internal)) {
			w->chosen = w->display;
			found = 1;
		}
	}
	return found;
}

static void show_on(struct gpu *g, struct NvKmsKapiDevice *device, struct work *w)
{
	if (!kms.getDeviceResourcesInfo(device, &w->resources) || !w->resources.caps.hasVideoMemory ||
	    !w->resources.caps.contiguousPhysicalMappings) {
		say("picture: no memory of the card to draw in");
		return;
	}
	if (!find_display(device, w) || !find_mode(device, w->chosen.handle, w)) {
		say("picture: no screen");
		return;
	}
	NvU32 width = w->best.timings.hVisible, height = w->best.timings.vVisible;
	NvU32 align = w->resources.caps.pitchAlignment ? w->resources.caps.pitchAlignment : 256;
	NvU32 pitch = (width * 4 + align - 1) / align * align;
	NvU64 bytes = ((NvU64)pitch * height + 4095) & ~4095ull;

	NvU8 compressible = 0;
	/* Without the cache of the display, writes show up by themselves. */
	struct NvKmsKapiAllocateMemoryParams memory = {
		.layout = NvKmsSurfaceMemoryLayoutPitch, .type = NVKMS_KAPI_ALLOCATION_TYPE_SCANOUT,
		.size = bytes, .noDisplayCaching = NV_TRUE, .useVideoMemory = NV_TRUE, .compressible = &compressible,
	};
	struct NvKmsKapiCreateSurfaceParams layout = {
		.width = width, .height = height, .format = NvKmsSurfaceMemoryFormatX8R8G8B8,
	};
	void *physical = NULL;
	NvU32 *picture = NULL;
	layout.planes[0].memory = kms.allocateMemory(device, &memory);
	layout.planes[0].pitch = pitch;
	/* This kind of mapping gives the physical address. */
	if (layout.planes[0].memory && kms.gc6BlockerRefCntInc(device) &&
	    kms.mapMemory(device, layout.planes[0].memory, NVKMS_KAPI_MAPPING_TYPE_USER, &physical))
		picture = ak_map_range((uintptr_t)physical, bytes, AK_COMBINED);
	struct NvKmsKapiSurface *surface = picture ? kms.createSurface(device, &layout) : NULL;
	if (!surface) {
		say("picture: no buffer of %ux%u", width, height);
		return; /* the card keeps the rest until power-off */
	}
	for (NvU32 y = 0; y < height; y++)
		for (NvU32 x = 0; x < width; x++)
			picture[y * (pitch / 4) + x] = colour(x, y, width, height);
	__sync_synchronize();

	/* The first head that can drive this screen. All others are switched off. */
	NvU32 head = __builtin_ctz(w->chosen.headMask);
	if (head >= w->resources.numHeads) {
		say("picture: no head for the screen");
		return;
	}
	for (NvU32 i = 0; i < w->resources.numHeads; i++) {
		struct NvKmsKapiHeadRequestedConfig *h = &w->config.headRequestedConfig[i];
		w->config.headsMask |= 1u << i;
		h->flags.activeChanged = h->flags.displaysChanged = h->flags.modeChanged = NV_TRUE;
		h->cursorRequestedConfig.flags.surfaceChanged = NV_TRUE;
		for (NvU32 l = 0; l < w->resources.numLayers[i]; l++) {
			struct NvKmsKapiLayerRequestedConfig *layer = &h->layerRequestedConfig[l];
			layer->config.csc = NVKMS_IDENTITY_CSC_MATRIX;
			layer->flags.surfaceChanged = layer->flags.srcXYChanged = layer->flags.srcWHChanged = NV_TRUE;
			layer->flags.dstXYChanged = layer->flags.dstWHChanged = layer->flags.cscChanged = NV_TRUE;
			if (i != head || l != NVKMS_KAPI_LAYER_PRIMARY_IDX)
				continue;
			layer->config.surface = surface;
			layer->config.compParams.compMode = NVKMS_COMPOSITION_BLENDING_MODE_OPAQUE;
			layer->config.minPresentInterval = 1;
			layer->config.srcWidth = layer->config.dstWidth = width;
			layer->config.srcHeight = layer->config.dstHeight = height;
		}
	}
	struct NvKmsKapiHeadModeSetConfig *set = &w->config.headRequestedConfig[head].modeSetConfig;
	set->bActive = NV_TRUE;
	set->numDisplays = 1;
	set->displays[0] = w->chosen.handle;
	set->mode = w->best;
	/* A trial first, so that a refusal leaves the firmware's picture alone. */
	if (!kms.applyModeSetConfig(device, &w->config, &w->reply, NV_FALSE)) {
		say("picture: %ux%u is refused", width, height);
		return;
	}
	if (ak_display_begin() < 0) {
		say("picture: too late, the desktop uses the screen as it is");
		return;
	}
	NvBool shown = kms.applyModeSetConfig(device, &w->config, &w->reply, NV_TRUE);
	say("picture: %ux%u, %u mHz wanted, %s", width, height, w->best.timings.refreshRate,
	    shown ? "shown" : "failed");
	struct ak_display display = {
		.name = "NVIDIA graphics driver", .picture = picture, .width = width, .height = height,
		.pitch = pitch, .card = g->pci,
	};
	if (shown && ak_display(&display))
		say("picture: shows the desktop");
}

static void event(const struct NvKmsKapiEvent *e) {}

void picture_show(void)
{
	/* The core compares versions, and names its own when they differ. */
	kms.versionString = "";
	if (!gpus || (!nvKmsKapiGetFunctionsTableInternal(&kms) && !nvKmsKapiGetFunctionsTableInternal(&kms)))
		return;
	for (struct gpu *g = gpus; g; g = g->next) {
		if (!g->started)
			continue;
		struct NvKmsKapiAllocateDeviceParams wanted = {
			.gpuId = g->nv.gpu_id, .migDevice = NO_MIG_DEVICE, .privateData = g, .eventCallback = event,
		};
		struct work *w = ak_alloc(sizeof *w);
		struct NvKmsKapiDevice *device = w ? kms.allocateDevice(&wanted) : NULL;
		if (!device)
			say("picture: card %u has no display part", g->index);
		else if (!kms.grabOwnership(device))
			say("picture: card %u belongs to another program", g->index);
		else
			show_on(g, device, w);
		ak_free(w);
	}
}
