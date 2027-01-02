/* SPDX-License-Identifier: MIT
 * A Storport driver that fails on purpose. The last letter of its service
 * name picks the place: e = DriverEntry, i = HwInitialize, s = HwStartIo,
 * h = never completes a request, f = fast fail as after a damaged stack,
 * l = DriverEntry never returns, n = DriverEntry succeeds and does nothing. */
typedef unsigned char u8; typedef unsigned short u16; typedef unsigned u32; typedef unsigned long long u64;
__declspec(dllimport) u32 StorPortInitialize(void *, void *, void *, void *);
#ifdef MISSING
__declspec(dllimport) u32 FunctionThatDoesNotExist(void);
#endif

static u8 mode;
/* Forces a relocation and a writable section. */
static u8 *volatile place = &mode;

static void crash(void) { *(volatile u32 *)8 = 1; }
static u32 find(void *x, void *a, void *b, char *c, u8 *config, u8 *again)
{
	config[0x48] = config[0x61] = config[0x92] = 1;
	*(u32 *)(config + 0x18) = 65536;
	return 1;
}
static u8 initialize(void *x)
{
	if (*place == 'i')
		crash();
	return 1;
}
static u8 start(void *x, void *srb)
{
	if (*place == 's')
		crash();
	if (*place == 'f')
		__asm__ volatile("mov $2, %%ecx\n int $0x29\n int3" ::: "ecx");
	return 1;
}
u32 DriverEntry(void *driver, void *path)
{
	static _Alignas(16) u8 data[0xd0];
	u16 length = *(u16 *)path;
	u16 *text = *(u16 **)((u8 *)path + 8);
	*place = (u8)text[length / 2 - 1];
	if (*place == 'e')
		crash();
	while (*place == 'l')
		__asm__ volatile("pause");
	if (*place == 'n')
		return 0;
#ifdef MISSING
	FunctionThatDoesNotExist();
#endif
	*(u32 *)data = sizeof(data);
	*(u32 *)(data + 4) = 5;
	*(void **)(data + 8) = initialize;
	*(void **)(data + 0x10) = start;
	*(void **)(data + 0x20) = find;
	*(u32 *)(data + 0x40) = 64;
	*(u32 *)(data + 0xbc) = 2;
	return StorPortInitialize(driver, path, data, 0);
}
