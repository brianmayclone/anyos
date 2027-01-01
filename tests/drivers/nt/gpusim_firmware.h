// SPDX-License-Identifier: MIT
// The driver asks the firmware for the first bytes of its card's BIOS, in both ways that
// Windows has. Zero, or the number of the first answer that was wrong.
__declspec(dllimport) void *IoBuildDeviceIoControlRequest(u32 code, void *device, void *in, u32 in_bytes, void *out, u32 out_bytes, u8 internal, void *event, void *block);
__declspec(dllimport) u32 IofCallDriver(void *device, void *irp);
static u32 firmware(void) {
	typedef API u32 (*method_t)(void *, u32, void *, u32, void *, u32);
	method_t method = CB(method_t, 0);
	u32 out[16], block[4] = {0};
	// 'AeiC', _ROM, 16 bytes, two arguments: the numbers 0 and 16
	u32 in[8] = {0x43696541, 0x4d4f525f, 16, 2, 4 << 16, 0, 4 << 16, 16};
	for (int i = 0; i < 16; i++) out[i] = 0;
	if (method(SELF, ~0u, in, sizeof in, out, sizeof out)) return 1;
	// 'AeoB', 12 and 4 bytes of heads and 16 of data, one argument: a buffer
	if (out[0] != 0x426f6541 || out[1] != 32 || out[2] != 1 || out[3] != (16 << 16 | 2) || out[4] != 0x420caa55) return 2;
	if (method(SELF, ~0u, in, sizeof in, out, 12) != 0x80000005 || out[1] != 32 || out[2]) return 3;
	in[1] = 0x5a5a5a5a;
	if (method(SELF, ~0u, in, sizeof in, out, sizeof out) != 0xc0000034) return 4;
	in[1] = 0x4d4f525f;
	void *irp = IoBuildDeviceIoControlRequest(0x32c004, board, in, sizeof in, out, sizeof out, 0, 0, block);
	out[4] = 0;
	if (!irp || IofCallDriver(board, irp) || block[2] != 32 || out[4] != 0x420caa55) return 5;
	return 0;
}
