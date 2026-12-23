/* The first picture of the NVIDIA module against a display core made of a few
 * functions. Needs the source that scripts/build_nvidia_module.sh has unpacked:
 *
 *   tests/graphics/nvidia_picture.sh [build/nvidia] */
#include <assert.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "../../drivers/gpu/nvidia/rm/picture.c"

struct gpu *gpus;
static NvU32 vram[2048 * 1200];
static int trials, commits, offered, refuse, screens, take, late;
int ak_display_begin(void) { return late ? -1 : take; }
static char said[4000];

void say(const char *f, ...)
{
	va_list ap;
	va_start(ap, f);
	size_t n = strlen(said);
	n += vsnprintf(said + n, sizeof said - n, f, ap);
	snprintf(said + n, sizeof said - n, "\n");
	va_end(ap);
}
void *ak_alloc(size_t n) { return calloc(1, n); }
void ak_free(void *p) { free(p); }
void *ak_map_range(uint64_t physical, uint64_t bytes, int caching)
{
	assert(physical == 0xe0000000 && bytes <= sizeof vram && caching == AK_COMBINED);
	return vram;
}
int ak_display(const struct ak_display *d)
{
	assert(commits == 1 && d->picture == vram && d->card == gpus->pci);
	assert(d->width == 1920 && d->height == 1200 && d->pitch == 2048 * 4);
	offered++;
	return take;
}

#define DEVICE ((struct NvKmsKapiDevice *)0x1000)
#define SURFACE ((struct NvKmsKapiSurface *)0x3000)
static struct NvKmsKapiDevice *allocate(const struct NvKmsKapiAllocateDeviceParams *p)
{
	assert(p->gpuId == 0x100 && p->eventCallback);
	return DEVICE;
}
static NvBool own(struct NvKmsKapiDevice *d) { return NV_TRUE; }
static NvBool resources(struct NvKmsKapiDevice *d, struct NvKmsKapiDeviceResourcesInfo *r)
{
	r->numHeads = 4;
	for (int i = 0; i < 4; i++)
		r->numLayers[i] = 2;
	r->caps.hasVideoMemory = r->caps.contiguousPhysicalMappings = NV_TRUE;
	r->caps.pitchAlignment = 1024;
	return NV_TRUE;
}
static NvBool displays(struct NvKmsKapiDevice *d, NvU32 *count, NvKmsKapiDisplay *list)
{
	assert(*count >= 3);
	for (int i = 0; i < 3; i++)
		list[i] = 1u << i;
	*count = 3;
	return NV_TRUE;
}
/* 1 is not connected, 2 a monitor and 4 the built-in screen, on heads 1 and 2. */
static NvBool fixed(struct NvKmsKapiDevice *d, NvKmsKapiDisplay display, struct NvKmsKapiStaticDisplayInfo *i)
{
	memset(i, 0, sizeof *i);
	i->handle = display;
	i->internal = display == 4;
	i->headMask = display == 4 ? 6 : 1;
	return NV_TRUE;
}
static NvBool state(struct NvKmsKapiDevice *d, struct NvKmsKapiDynamicDisplayParams *p)
{
	p->connected = screens & p->handle ? 1 : 0;
	return NV_TRUE;
}
/* The preferred mode is neither the first nor valid the first time. */
static int modes(struct NvKmsKapiDevice *d, NvKmsKapiDisplay display, NvU32 i, struct NvKmsKapiDisplayMode *m,
		 NvBool *valid, NvBool *preferred)
{
	static const NvU32 size[][2] = { { 3840, 2400 }, { 1024, 768 }, { 1920, 1200 }, { 800, 600 } };
	if (i >= 4)
		return 0;
	m->timings.hVisible = size[i][0];
	m->timings.vVisible = size[i][1];
	*valid = i != 0;
	*preferred = i == 0 || i == 2;
	return 1;
}
static struct NvKmsKapiMemory *memory(struct NvKmsKapiDevice *d, struct NvKmsKapiAllocateMemoryParams *p)
{
	assert(p->noDisplayCaching && p->useVideoMemory && p->size == 2048 * 4 * 1200);
	return (struct NvKmsKapiMemory *)0x2000;
}
static NvBool awake(const struct NvKmsKapiDevice *d) { return NV_TRUE; }
static NvBool map(const struct NvKmsKapiDevice *d, const struct NvKmsKapiMemory *m, NvKmsKapiMappingType type, void **at)
{
	assert(type == NVKMS_KAPI_MAPPING_TYPE_USER);
	*at = (void *)0xe0000000;
	return NV_TRUE;
}
static struct NvKmsKapiSurface *surface(struct NvKmsKapiDevice *d, struct NvKmsKapiCreateSurfaceParams *p)
{
	assert(p->width == 1920 && p->height == 1200 && p->planes[0].pitch == 2048 * 4 && p->planes[0].memory);
	return SURFACE;
}
static NvBool apply(struct NvKmsKapiDevice *d, const struct NvKmsKapiRequestedModeSetConfig *c,
		    struct NvKmsKapiModeSetReplyConfig *reply, const NvBool commit)
{
	assert(c->headsMask == 15 && vram[600 * 2048 + 20] == 0xffffff && vram[0] == 0x808080);
	for (int i = 0; i < 4; i++) {
		const struct NvKmsKapiHeadRequestedConfig *h = &c->headRequestedConfig[i];
		assert(h->modeSetConfig.bActive == (i == 1) && h->modeSetConfig.numDisplays == (i == 1));
		assert(h->layerRequestedConfig[0].config.surface == (i == 1 ? SURFACE : NULL));
		assert(!h->layerRequestedConfig[1].config.surface);
	}
	const struct NvKmsKapiHeadRequestedConfig *h = &c->headRequestedConfig[1];
	assert(h->modeSetConfig.displays[0] == 4 && h->modeSetConfig.mode.timings.hVisible == 1920);
	assert(h->layerRequestedConfig[0].config.srcWidth == 1920 && h->layerRequestedConfig[0].config.dstHeight == 1200);
	if (!commit)
		return ++trials, !refuse;
	assert(trials == 1 && !refuse);
	return ++commits, NV_TRUE;
}
NvBool nvKmsKapiGetFunctionsTableInternal(struct NvKmsKapiFunctionsTable *t)
{
	if (strcmp(t->versionString, "1")) {
		t->versionString = "1";
		return NV_FALSE;
	}
	t->allocateDevice = allocate;
	t->grabOwnership = own;
	t->getDeviceResourcesInfo = resources;
	t->getDisplays = displays;
	t->getStaticDisplayInfo = fixed;
	t->getDynamicDisplayInfo = state;
	t->getDisplayMode = modes;
	t->allocateMemory = memory;
	t->gc6BlockerRefCntInc = awake;
	t->mapMemory = map;
	t->createSurface = surface;
	t->applyModeSetConfig = apply;
	return NV_TRUE;
}
static void run(int connected, int refused, int wanted)
{
	trials = commits = offered = said[0] = 0;
	screens = connected;
	refuse = refused;
	take = wanted;
	picture_show();
}

int main(void)
{
	run(6, 0, 1); /* no card */
	assert(!said[0]);
	static struct ak_pci pci;
	static struct gpu card = { .pci = &pci };
	card.nv.gpu_id = 0x100;
	gpus = &card;
	run(6, 0, 1); /* did not start */
	assert(!said[0]);
	card.started = 1;
	run(6, 0, 1);
	assert(trials == 1 && commits == 1 && offered == 1 && strstr(said, "shows the desktop"));
	run(6, 0, 0);
	assert(commits == 1 && offered == 1 && !strstr(said, "shows the desktop"));
	run(6, 1, 1);
	assert(trials == 1 && !commits && !offered && strstr(said, "refused"));
	late = 1;
	run(6, 0, 1);
	assert(trials == 1 && !commits && !offered && strstr(said, "too late"));
	late = 0;
	run(1 << 5, 0, 1);
	assert(!trials && !offered && strstr(said, "no screen"));
	puts("nvidia picture: 7 cases passed");
}
