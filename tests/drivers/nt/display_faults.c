/* SPDX-License-Identifier: MIT
 * A display driver without a picture of its own, that fails on purpose. It
 * offers one mode of 1024x768 and takes every picture, but the card never sees
 * it. The last letter of its service name picks the place:
 * h = starting the card never ends, in a loop without a wait
 * s = the same at DISPATCH_LEVEL, waiting inside the kernel
 * f = starting the card fails
 * c = crashes some pictures after the first one
 * l = never comes back from such a picture */
typedef unsigned char u8; typedef unsigned short u16; typedef unsigned u32; typedef unsigned long long u64;
#define IMPORT __declspec(dllimport)
IMPORT u32 IoGetDeviceObjectPointer(void *name, u32 access, void **file, void **device);
IMPORT void *IoBuildDeviceIoControlRequest(u32 code, void *device, void *in, u32 in_size, void *out,
                                           u32 out_size, u8 internal, void *event, void *block);
IMPORT u32 IofCallDriver(void *device, void *irp);
IMPORT void KeStallExecutionProcessor(u32 microseconds);
IMPORT u8 KfRaiseIrql(u8 level);
#define AT(t, p, o) (*(t *)((u8 *)(p) + (o)))
enum { WIDTH = 1024, HEIGHT = 768 };
static u64 card;
static u8 mode, interface[0x400];
static volatile u32 never, shown;

static u32 add(void *object, void **device) { *device = &card; return 0; }
static u32 start(void *device, void *info, void *table, u32 *sources, u32 *children)
{
	if (mode == 'h') while (!never) ;
	if (mode == 's') for (KfRaiseIrql(2); !never;) KeStallExecutionProcessor(50);
	if (mode == 'f') return 0xc0000001;
	for (u32 i = 0; i < sizeof interface; i++) interface[i] = ((volatile u8 *)table)[i];
	*sources = *children = 1;
	return 0;
}
static u32 done(void) { return 0; }
static u8 no_interrupt(void *device, u32 message) { return 0; }
static u32 relations(void *device, u8 *list, u32 bytes)
{
	AT(u32, list, 0) = 1;                      /* TypeVideoOutput */
	AT(u32, list, 4) = 0x80000000;             /* D3DKMDT_VOT_INTERNAL */
	AT(u32, list, 24) = 0;
	return 0;
}
static u32 status(void *device, u8 *child, u8 not_destructive) { child[8] = 1; return 0; }
static u32 supported(void *device, u8 *argument) { argument[8] = 1; return 0; }

typedef u32 (*query_t)(void *, u32, void **);
typedef u32 (*create_t)(void *, u32, void **, void ***);
typedef u32 (*assign_t)(void *, u32, void *);
typedef u32 (*new_t)(void *, void **);
typedef u32 (*add_t)(void *, void *);
static u32 one_mode(void *network, void **calls, int target)
{
	void *set, **modes;
	u8 *m;
	u32 bad = ((create_t)calls[target ? 9 : 4])(network, 0, &set, &modes);
	if (bad || (bad = ((new_t)modes[5])(set, (void **)&m))) return bad;
	if (target) {
		AT(u32, m, 8) = 1;                     /* D3DKMDT_VSS_VESA_DMT */
		AT(u32, m, 12) = AT(u32, m, 20) = WIDTH;
		AT(u32, m, 16) = AT(u32, m, 24) = HEIGHT;
		AT(u32, m, 28) = 60, AT(u32, m, 32) = 1;
		AT(u32, m, 36) = 46080, AT(u32, m, 40) = 1;
		AT(u64, m, 48) = 47185920;
		AT(u32, m, 56) = 1;                    /* progressive */
		AT(u32, m, 64) = 1;                    /* preferred */
	} else {
		AT(u32, m, 4) = 1;                     /* graphics */
		AT(u32, m, 8) = AT(u32, m, 16) = WIDTH;
		AT(u32, m, 12) = AT(u32, m, 20) = HEIGHT;
		AT(u32, m, 24) = WIDTH * 4;
		AT(u32, m, 28) = 21;                   /* A8R8G8B8 */
		AT(u32, m, 32) = 1, AT(u32, m, 36) = 1;
	}
	if ((bad = ((add_t)modes[6])(set, m))) return bad;
	return ((assign_t)calls[target ? 10 : 5])(network, 0, set);
}
static u32 modality(void *device, void **argument)
{
	static u32 filled;
	void **calls;
	/* DxgkCbQueryVidPnInterface, one table entry after each version */
	u32 bad = AT(query_t, interface, 16 + 16 * 8)(argument[0], 1, (void **)&calls);
	if (bad || filled++) return bad;           /* The one mode is there already. */
	bad = one_mode(argument[0], calls, 0);
	return bad ? bad : one_mode(argument[0], calls, 1);
}
static u32 present(void *device, void *argument)
{
	if (++shown < 5) return 0;
	if (mode == 'c') *(volatile u32 *)8 = 1;
	if (mode == 'l') while (!never) ;
	return 0;
}

u32 DriverEntry(void *driver, void *path)
{
	static u16 text[] = L"\\Device\\DxgKrnl";
	static u64 data[42];
	struct { u16 bytes, room; u16 *text; } name = {sizeof text - 2, sizeof text, text};
	void *file, *device;
	u64 block[2];
	u32 (*enter)(void *, void *, void *) = 0;
	mode = (u8)AT(u16 *, path, 8)[AT(u16, path, 0) / 2 - 1];
	u32 bad = IoGetDeviceObjectPointer(&name, 0, &file, &device);
	if (bad) return bad;
	void *irp = IoBuildDeviceIoControlRequest(0x230043, device, 0, 0, &enter, sizeof enter, 1, 0, block);
	if (!irp) return 0xc000009a;
	bad = IofCallDriver(device, irp);
	if (bad || !enter) return bad ? bad : 0xc000000d;
	*(u32 *)data = 0x300e;
	for (int i = 1; i < 42; i++) data[i] = (u64)done;
	data[1 + 0] = (u64)add;
	data[1 + 1] = (u64)start;
	data[1 + 5] = (u64)no_interrupt;
	data[1 + 7] = (u64)relations;
	data[1 + 8] = (u64)status;
	data[1 + 22] = (u64)supported;
	data[1 + 24] = (u64)modality;
	data[1 + 31] = (u64)present;
	return enter(driver, path, data);
}
