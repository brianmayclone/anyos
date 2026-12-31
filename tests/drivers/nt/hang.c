/* SPDX-License-Identifier: MIT
 * A display driver that registers and then never comes back from starting its
 * card. It loops without a wait, the hardest case for the kernel. */
typedef unsigned char u8; typedef unsigned short u16; typedef unsigned u32; typedef unsigned long long u64;
__declspec(dllimport) u32 IoGetDeviceObjectPointer(void *name, u32 access, void **file, void **device);
__declspec(dllimport) void *IoBuildDeviceIoControlRequest(u32 code, void *device, void *in, u32 in_size, void *out,
                                                          u32 out_size, u8 internal, void *event, void *block);
__declspec(dllimport) u32 IofCallDriver(void *device, void *irp);
static u64 card;
static volatile u32 never;

static u32 add(void *object, void **device) { *device = &card; return 0; }
static u32 start(void *device, void *info, void *interface, u32 *sources, u32 *children)
{
	while (!never) ;
	return 0;
}
static u32 done(void) { return 0; }

u32 DriverEntry(void *driver, void *path)
{
	static u16 text[] = L"\\Device\\DxgKrnl";
	static u64 data[42];
	struct { u16 bytes, room; u16 *text; } name = {sizeof text - 2, sizeof text, text};
	void *file, *device;
	u64 block[2];
	u32 (*enter)(void *, void *, void *) = 0;
	u32 status = IoGetDeviceObjectPointer(&name, 0, &file, &device);
	if (status) return status;
	void *irp = IoBuildDeviceIoControlRequest(0x230043, device, 0, 0, &enter, sizeof enter, 1, 0, block);
	if (!irp) return 0xc000009a;
	status = IofCallDriver(device, irp);
	if (status || !enter) return status ? status : 0xc000000d;
	*(u32 *)data = 0x300e;
	for (int i = 1; i < 42; i++) data[i] = (u64)done;
	data[1] = (u64)add;
	data[2] = (u64)start;
	return enter(driver, path, data);
}
