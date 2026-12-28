/* SPDX-License-Identifier: MIT
 * The guest program of platform.py. It stands in for the text console, tries
 * one kind of device with the calls of anyOS and writes lines that begin with
 * "LAB" to the serial log. TEST names the kind. */
#include <stddef.h>
#include <stdint.h>

#define USB 1
#define DISK 2
#define LAN 3
enum { WRITE = 2, SLEEP = 8, UPTIME = 35, NET_CONFIG = 40, PING = 41, DNS = 43, CONNECT = 100, SEND, RECV, CLOSE,
       DISK_LIST = 270, DISK_READ = 272, DISK_WRITE = 273, SERIAL_VERBOSE = 283,
       SYNC = 284 };
#define NONE UINT32_MAX

static uint32_t call(uint64_t nr, uint64_t a, uint64_t b, uint64_t c, uint64_t d, uint64_t e)
{
	register uint64_t r10 __asm__("r10") = b, r8 __asm__("r8") = e;
	__asm__ volatile("push %%rbx; mov %1, %%rbx; syscall; pop %%rbx" : "+a"(nr)
	    : "r"(a), "r"(r10), "d"(c), "S"(d), "D"(e), "r"(r8) : "rcx", "r11", "memory");
	return nr;
}
/* The compiler calls it for the zeros of local arrays. */
void *memset(void *to, int value, size_t n)
{
	for (size_t i = 0; i < n; i++)
		((volatile char *)to)[i] = value;
	return to;
}
static void pause(int ms)
{
	call(SLEEP, ms, 0, 0, 0, 0);
}
static void say(const char *text, uint64_t value)
{
	char line[200] = "LAB ", digits[20], *p = line + 4;
	int n = 0;
	while (*text && p < line + 170)
		*p++ = *text++;
	*p++ = ' ';
	do
		digits[n++] = '0' + value % 10;
	while (value /= 10);
	while (n)
		*p++ = digits[--n];
	*p++ = '\n';
	call(WRITE, 1, (uint64_t)line, p - line, 0, 0);
}
static _Noreturn void end(const char *text, uint64_t value)
{
	say(text, value);
	for (;;)
		pause(1000);
}

#if TEST == DISK
#define COUNT 2048u /* sectors in a buffer, 1 MiB */
#define AREA (64 * COUNT)
#define MAGIC 0x61626c2d73796e61ull
struct entry {
	uint8_t id, disk, partition, flags, transport, reserved[3];
	uint64_t start, sectors;
	char label[40];
};
static struct entry list[64];
static uint64_t data[COUNT * 64];

static void move(int nr, uint32_t id, uint32_t lba, uint32_t count)
{
	if (call(nr, id, lba, count, (uint64_t)data, sizeof data) != count)
		end(nr == DISK_READ ? "FAIL: cannot read sector" : "FAIL: cannot write sector", lba);
}
static uint64_t word(uint64_t seed, uint32_t lba, uint32_t at)
{
	uint64_t v = seed ^ ((uint64_t)lba << 32 | at);
	v = (v ^ v >> 30) * 0xbf58476d1ce4e5b9ull;
	return (v ^ v >> 27) * 0x94d049bb133111ebull;
}
/* Every sector has its own contents, so one at the wrong place is noticed. */
static void area(int write, uint32_t id, uint32_t from, uint64_t seed)
{
	for (uint32_t lba = from; lba < from + AREA; lba += COUNT) {
		if (!write)
			move(DISK_READ, id, lba, COUNT);
		for (uint32_t i = 0; i < COUNT * 64; i++) {
			uint64_t right = word(seed, lba + i / 64, i % 64);
			if (write)
				data[i] = right;
			else if (data[i] != right)
				end("FAIL: wrong contents in sector", lba + i / 64);
		}
		if (write)
			move(DISK_WRITE, id, lba, COUNT);
	}
}
static int named(const char *label, const char *model)
{
	for (int i = 0; model[i]; i++)
		if (i == 40 || label[i] != model[i])
			return 0;
	return 1;
}
static int empty(uint32_t id)
{
	move(DISK_READ, id, 0, COUNT);
	for (uint32_t i = 0; i < COUNT * 64; i++)
		if (data[i])
			return 0;
	return 1;
}
/* Only a disk of the right model whose first MiB is empty is written to. The disk of the
 * computer's own Linux has a partition table there, whatever address was given. */
static void test(void)
{
	uint32_t n = call(DISK_LIST, (uint64_t)list, sizeof list, 0, 0, 0);
	struct entry *disk = NULL;
	for (uint32_t i = 0; i < n && i < 64; i++) {
		struct entry *e = &list[i];
		if (e->partition != 0xff || e->transport != TRANSPORT)
			continue;
		say("sectors of a disk:", e->sectors);
		if (!named(e->label, MODEL)) {
			say("left alone, another model: disk", e->disk);
			continue;
		}
		if (!empty(e->id)) {
			say("left alone, its first MiB is not empty: disk", e->disk);
			continue;
		}
		if (disk)
			end("REFUSED: more than one empty disk, number", e->disk);
		disk = e;
	}
	if (!disk)
		end("REFUSED: no empty disk, devices", n);
	uint64_t last = disk->sectors < NONE ? disk->sectors : NONE;
	if (last < 8 * AREA)
		end("REFUSED: the disk is too small", last);
	uint32_t areas[] = {2 * COUNT, last / 2 / COUNT * COUNT, (last / COUNT - 1) * COUNT - AREA};
	move(DISK_READ, disk->id, COUNT, COUNT);
	uint64_t seed = data[1];
	int back = data[0] == MAGIC && data[2] == disk->sectors;
	if (!back) {
		uint32_t lo, hi;
		__asm__ volatile("rdtsc" : "=a"(lo), "=d"(hi));
		seed = (uint64_t)hi << 32 | lo;
	}
	uint32_t begin = call(UPTIME, 0, 0, 0, 0, 0);
	if (!back)
		for (int i = 0; i < 3; i++)
			area(1, disk->id, areas[i], seed);
	for (int i = 0; i < 3; i++)
		area(0, disk->id, areas[i], seed);
	/* The mark comes last when writing. After the check it goes, so the next run writes again. */
	for (uint32_t i = 0; i < COUNT * 64; i++)
		data[i] = 0;
	if (!back) {
		data[0] = MAGIC;
		data[1] = seed;
		data[2] = disk->sectors;
	}
	move(DISK_WRITE, disk->id, COUNT, COUNT);
	call(SYNC, 0, 0, 0, 0, 0);
	say("milliseconds:", call(UPTIME, 0, 0, 0, 0, 0) - begin);
	end(back ? "VERIFIED after a new start, sectors:" : "WRITTEN and read back, sectors:", 3 * AREA);
}
#elif TEST == LAN
struct adapter { /* one row of command 37 */
	uint8_t ip[4], mask[4], gateway[4], dns[4], mac[6], link, wifi, generation[8], preferred, fixed, enabled;
	uint8_t name[13], driver[48];
};
_Static_assert(sizeof(struct adapter) == 96, "row");
static struct adapter rows[8];
static uint8_t buffer[16384];

static void test(void)
{
	uint32_t n = 0;
	for (int i = 0; i < 300; i++, pause(100)) {
		n = call(NET_CONFIG, 37, (uint64_t)rows, 0, 0, 0);
		if (n == NONE || (n && rows[0].link))
			break;
	}
	if (n != 1)
		end("FAIL: network adapters:", n);
	rows[0].driver[1 + rows[0].driver[0] % 46] = 0;
	say((char *)rows[0].driver + 1, 0);
	if (!rows[0].link)
		end("FAIL: no link after 30 seconds", 0);
	int answers = 0;
	for (int i = 0; i < 5; i++, pause(500))
		answers += call(PING, (uint64_t)rows[0].gateway, i + 1, 2000, 0, 0) != NONE;
	say("answers of the gateway to 5 pings:", answers);
	struct { uint8_t ip[4]; uint16_t port, pad; uint32_t timeout; } to = {{0}, PORT, 0, 5000};
	if (call(DNS, (uint64_t)HOST, (uint64_t)to.ip, 0, 0, 0))
		end("FAIL: the name of the server is not found", 0);
	static const char request[] = "GET " PATH " HTTP/1.0\r\nHost: " HOST "\r\nConnection: close\r\n\r\n";
	uint32_t s = call(CONNECT, (uint64_t)&to, 0, 0, 0, 0);
	if (s == NONE)
		end("FAIL: no connection to the server", 0);
	if (call(SEND, s, (uint64_t)request, sizeof request - 1, 0, 0) != sizeof request - 1)
		end("FAIL: the request was not sent", 0);
	uint64_t sum = 0xcbf29ce484222325ull, size = 0;
	uint32_t begin = call(UPTIME, 0, 0, 0, 0, 0), head = 0;
	int body = 0;
	/* Lines about single segments would slow the transfer down. */
	int quiet = call(SERIAL_VERBOSE, 0, 0, 0, 0, 0) == 0;
	while (size < SIZE) {
		n = call(RECV, s, (uint64_t)buffer, sizeof buffer, 0, 0);
		if (n == 0 || n > sizeof buffer)
			break;
		for (uint32_t i = 0; i < n; i++) {
			if (!body) {
				head = head << 8 | buffer[i];
				body = head == 0x0d0a0d0a;
				continue;
			}
			sum = (sum ^ buffer[i]) * 0x100000001b3ull;
			size++;
		}
	}
	call(CLOSE, s, 0, 0, 0, 0);
	uint32_t took = call(UPTIME, 0, 0, 0, 0, 0) - begin;
	call(SERIAL_VERBOSE, 1, 0, 0, 0, 0);
	say(quiet ? "milliseconds:" : "milliseconds, with the detailed log:", took);
	if (size != SIZE || sum != SUM)
		end("FAIL: another file, bytes:", size);
	/* A router may leave pings alone, the file is what counts. */
	end("LOADED the right file, bytes:", size);
}
#else
static void test(void)
{
	/* The kernel names every device by itself. */
	pause(15000);
	end("WAITED for USB devices, seconds:", 15);
}
#endif

__attribute__((used)) static _Noreturn void start(void)
{
	test();
	end("END", 0);
}
__asm__(".globl _start\n_start: and $-16, %rsp\n call start");
