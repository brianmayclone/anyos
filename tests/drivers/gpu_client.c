/* SPDX-License-Identifier: MIT
 * A Linux program that uses an Intel graphics card through /dev/dri the way
 * OpenGL and Vulkan drivers do. No C library, so it runs in a bare guest. */
#include "linux_program.h"
#include <linux/dma-buf.h>
#include <linux/sysinfo.h>
#include <drm/drm.h>
#include <drm/i915_drm.h>

#define SIZE (1u << 20)
#define WORDS (SIZE / 4)
#define ETIME 62

static int card;
static long request(unsigned long number, void *p) { return SYS(ioctl, card, number, p); }

static uint32_t create(void)
{
	struct drm_i915_gem_create c = {.size = SIZE};
	OK("create buffer", request(DRM_IOCTL_I915_GEM_CREATE, &c));
	return c.handle;
}
static uint32_t *map(uint32_t handle, unsigned kind)
{
	struct drm_i915_gem_mmap_offset m = {.handle = handle, .flags = kind};
	if (OK("offset for mapping", request(DRM_IOCTL_I915_GEM_MMAP_OFFSET, &m)) < 0)
		return NULL;
	long p = map_file(SIZE, PROT_READ | PROT_WRITE, card, m.offset);
	check("map", FAILED(p) ? p : 0, !FAILED(p));
	return FAILED(p) ? NULL : (uint32_t *)p;
}

/* The path below /sys from which libdrm learns what kind of card this is. */
#define CARD "/sys/dev/char/226:128/device/"
static int same(const char *a, const char *b, int n)
{
	for (int i = 0; i < n; i++) {
		if (a[i] != b[i])
			return 0;
	}
	return 1;
}
static void r_only(const char *path)
{
	long r = SYS(open, path, O_RDWR, 0);
	check("cannot be written", r, r == -13 || r == -30);
}
static void describe(void)
{
	char text[256];
	struct stat st;
	OK("card's directory", SYS(FILE_STATUS, CARD "drm", &st, 0));
	check("is a directory", st.st_mode, (st.st_mode & 0170000) == 0040000);
	long n = SYS(readlink, CARD "subsystem", text, sizeof(text));
	check("subsystem", n, n > 4 && same(text + n - 4, "/pci", 4));
	int fd = OK("vendor", SYS(open, CARD "vendor", O_RDONLY, 0));
	n = SYS(read, fd, text, sizeof(text));
	check("vendor is Intel", n, n == 7 && same(text, "0x8086\n", 7));
	SYS(close, fd, 0, 0);
	fd = OK("uevent", SYS(open, CARD "uevent", O_RDONLY, 0));
	n = SYS(read, fd, text, sizeof(text));
	int found = 0;
	for (int i = 0; i + 26 <= n; i++)
		found |= same(text + i, "PCI_SLOT_NAME=0000:00:02.0", 26);
	check("address", n, found);
	SYS(close, fd, 0, 0);
	r_only(CARD "vendor");
	fd = OK("directory", SYS(open, "/sys/class/drm", O_RDONLY | O_DIRECTORY, 0));
	check("both nodes", 0, SYS(getdents64, fd, text, sizeof(text)) >= 4 * 24);
	SYS(close, fd, 0, 0);
}

/* Copies 1 MiB as a picture of 256 lines with 1024 pixels. */
static int copy(uint32_t from, uint32_t to, uint32_t commands)
{
	enum { FROM = 0x10000000, TO = 0x20000000, BATCH = 0x30000000 };
	uint32_t *b = map(commands, I915_MMAP_OFFSET_WC);
	if (b == NULL)
		return -1;
	int n = 0;
	b[n++] = 2u << 29 | 0x42 << 22 | 8; /* XY_FAST_COPY_BLT, 32 bits per pixel */
	b[n++] = 3 << 24 | 4096;
	b[n++] = 0;
	b[n++] = 256 << 16 | 1024;
	b[n++] = TO;
	b[n++] = 0;
	b[n++] = 0;
	b[n++] = 4096;
	b[n++] = FROM;
	b[n++] = 0;
	b[n++] = 0x0a << 23; /* end */
	b[n++] = 0;
	SYS(munmap, b, SIZE, 0);
	const uint64_t wide = EXEC_OBJECT_PINNED | EXEC_OBJECT_SUPPORTS_48B_ADDRESS;
	struct drm_i915_gem_exec_object2 list[] = {
		{.handle = from, .offset = FROM, .flags = wide},
		{.handle = to, .offset = TO, .flags = wide | EXEC_OBJECT_WRITE},
		{.handle = commands, .offset = BATCH, .flags = wide},
	};
	struct drm_i915_gem_execbuffer2 run = {
		.buffers_ptr = (uintptr_t)list, .buffer_count = 3, .batch_len = n * 4,
		.flags = I915_EXEC_BLT | I915_EXEC_NO_RELOC | I915_EXEC_FENCE_OUT,
	};
	if (OK("run commands", request(DRM_IOCTL_I915_GEM_EXECBUFFER2_WR, &run)) < 0)
		return -1;
	return run.rsvd2 >> 32;
}
static long wrong(const uint32_t *p, uint32_t factor)
{
	long n = 0;
	for (uint32_t i = 0; i < WORDS; i++)
		n += p[i] != i * factor;
	return n;
}

/* A display server gets buffers over a socket and maps them without the card. */
static void send_and_map(int buffer)
{
	int pair[2] = {-1, -1};
	char byte = 'b';
	struct { long len; int level, type, fd, pad; } control = {sizeof(long) + 12, 1, 1, buffer, 0}; /* SCM_RIGHTS */
	struct { void *base; long len; } part = {&byte, 1};
	struct {
		void *name; long name_len; void *parts; long count; void *control; long control_len; int flags;
	} message = {.parts = &part, .count = 1, .control = &control, .control_len = sizeof(long) == 8 ? 24 : 16};
	OK("socket pair", call(__NR_socketpair, 1, 1, 0, (long)pair, 0, 0));
	OK("send buffer", SYS(sendmsg, pair[0], &message, 0));
	control.fd = -1;
	OK("receive buffer", SYS(recvmsg, pair[1], &message, 0));
	SYS(close, pair[0], 0, 0);
	SYS(close, pair[1], 0, 0);
	int fd = control.fd;
	OK("received", fd);
	struct dma_buf_sync sync = {DMA_BUF_SYNC_START | DMA_BUF_SYNC_READ};
	OK("wait for the card", SYS(ioctl, fd, DMA_BUF_IOCTL_SYNC, &sync));
	check("beyond its end", 0, map_file(2 * SIZE, PROT_READ, fd, 0) == -22);
	long p = map_file(SIZE, PROT_READ, fd, 0);
	check("map received buffer", FAILED(p) ? p : 0, !FAILED(p));
	SYS(close, fd, 0, 0);
	if (FAILED(p))
		return;
	long r = wrong((uint32_t *)p, 2654435761u);
	check("wrong words in it", r, r == 0);
	OK("unmap", SYS(munmap, p, SIZE, 0));
}

static void fill(uint32_t *p, uint32_t factor)
{
	for (uint32_t i = 0; i < WORDS; i++)
		p[i] = i * factor;
}
static int copied(uint32_t from, uint32_t to, uint32_t commands)
{
	struct pollfd wait = {.fd = copy(from, to, commands), .events = POLLIN};
	if (wait.fd < 0)
		return 0;
	long r = SYS(poll, &wait, 1, 5000);
	SYS(close, wait.fd, 0, 0);
	return r == 1;
}
static long wrap(void *p, size_t bytes, uint32_t *handle)
{
	struct drm_i915_gem_userptr u = {.user_ptr = (uintptr_t)p, .user_size = bytes, .flags = I915_USERPTR_PROBE};
	long r = request(DRM_IOCTL_I915_GEM_USERPTR, &u);
	*handle = u.handle;
	return r;
}
static void drop(uint32_t handle)
{
	struct drm_gem_close gone = {.handle = handle};
	OK("close buffer", request(DRM_IOCTL_GEM_CLOSE, &gone));
}
/* Has the driver take the pages without running commands. */
static long take(uint32_t handle)
{
	struct drm_i915_gem_set_domain d = {.handle = handle, .read_domains = I915_GEM_DOMAIN_CPU};
	return request(DRM_IOCTL_I915_GEM_SET_DOMAIN, &d);
}
static long unused_memory(void)
{
	struct sysinfo info;
	SYS(sysinfo, &info, 0, 0);
	return info.freeram / 1024 * info.mem_unit;
}

/* The card reads and writes the program's own memory. */
static void own_memory(uint32_t *buffer, uint32_t handle, uint32_t commands)
{
	long p = map_memory(NULL, SIZE), q = map_memory(NULL, SIZE);
	uint32_t *in = (uint32_t *)p, *out = (uint32_t *)q, from, to, other;
	if (check("memory", 0, !FAILED(p) && !FAILED(q)) || failures)
		return;
	fill(in, 5);
	OK("wrap memory", wrap(in, SIZE, &from));
	OK("wrap untouched memory", wrap(out, SIZE, &to));
	check("copy", 0, copied(from, to, commands));
	long r = wrong(out, 5);
	check("wrong words in own memory", r, r == 0);

	/* A child gets copies. The card stays with the parent's pages. */
	int status = -1;
	fill(in, 7);
	long child = SYS(fork, 0, 0, 0);
	if (child == 0) {
		int bad = wrong(in, 7) != 0;
		fill(in, 1);
		fill(out, 1);
		bad |= take(from) != -14 ? 2 : 0; /* not this process' memory */
		SYS(exit_group, bad, 0, 0);
	}
	OK("child", SYS(wait4, child, &status, 0));
	check("child's result", status, status == 0);
	check("copy", 0, copied(from, to, commands));
	r = wrong(out, 7);
	check("wrong words after a fork", r, r == 0);

	/* Other pages at the same address. */
	check("replace memory", 0, map_memory(in, SIZE) == p);
	fill(in, 11);
	check("copy", 0, copied(from, to, commands));
	r = wrong(out, 11);
	check("wrong words from the new pages", r, r == 0);

	/* The old pages may not reach the program's new ones. */
	check("replace memory", 0, map_memory(out, SIZE) == q);
	check("copy", 0, copied(from, handle, commands));
	r = wrong(buffer, 11);
	check("wrong words in the card's buffer", r, r == 0);
	for (uint32_t i = 0; i < WORDS; i++)
		r += out[i] != 0;
	check("new memory is empty", r, r == 0);

	/* Gone, while the buffer still exists. */
	OK("unmap", SYS(munmap, in, SIZE, 0));
	r = take(from);
	check("take unmapped memory", r, r == -14);
	r = wrap(in, SIZE, &other);
	check("wrap unmapped memory", r, r == -14);
	r = wrap(buffer, SIZE, &other);
	check("wrap a mapping of the card", r, r == -14);
	r = wrap((char *)out + 4, SIZE, &other);
	check("wrap a crooked address", r, r == -22);
	drop(from);
	drop(to);

	/* Nothing may stay behind, in either order. */
	long before = unused_memory();
	for (int i = 0; i < 400 && failures == 0; i++) {
		p = map_memory(NULL, SIZE);
		r = wrap((void *)p, SIZE, &other) | take(other);
		if (FAILED(p) || r < 0)
			check("round", i, 0);
		if (i % 2)
			SYS(munmap, p, SIZE, 0);
		drop(other);
		if (i % 2 == 0)
			SYS(munmap, p, SIZE, 0);
	}
	r = before - unused_memory();
	for (int i = 0; i < 30 && r >= 1024; i++) { /* the driver frees later */
		sleep_ms(100);
		r = before - unused_memory();
	}
	check("KiB lost in 400 rounds", r, r < 1024);
	SYS(munmap, out, SIZE, 0);
}

__attribute__((force_align_arg_pointer)) void _start(void)
{
	struct stat st;
	card = open_device("/dev/dri/renderD128");
	OK("stat", SYS(FILE_STATUS, "/dev/dri/renderD128", &st, 0));
	check("device number", st.st_rdev, st.st_rdev == (226 << 8 | 128));

	char name[16] = "";
	struct drm_version version = {.name = name, .name_len = sizeof(name) - 1};
	OK("version", request(DRM_IOCTL_VERSION, &version));
	check("driver is i915", version.version_major, name[0] == 'i' && name[3] == '5' && name[4] == 0);
	int id = 0;
	struct drm_i915_getparam param = {.param = I915_PARAM_CHIPSET_ID, .value = &id};
	OK("chip", request(DRM_IOCTL_I915_GETPARAM, &param));
	say("chip number", id);

	describe();

	/* What must fail, with Linux' numbers. */
	long r = request(DRM_IOW(0x99, int), &id);
	check("unknown request", r, r == -22 || r == -25);
	r = request(DRM_IOCTL_SET_MASTER, NULL);
	check("control the picture", r, r == -13);
	r = request(DRM_IOCTL_VERSION, (void *)16);
	check("bad address", r, r == -14);

	uint32_t from = create(), to = create(), commands = create();
	uint32_t *a = map(from, I915_MMAP_OFFSET_WB), *b = map(to, I915_MMAP_OFFSET_WC);
	if (a == NULL || b == NULL)
		goto end;
	for (uint32_t i = 0; i < WORDS; i++)
		a[i] = i * 2654435761u;
	int fence = copy(from, to, commands);
	if (fence < 0)
		goto end;
	struct pollfd wait = {.fd = fence, .events = POLLIN};
	r = SYS(poll, &wait, 1, 5000);
	check("fence", r, r == 1 && wait.revents == POLLIN);
	OK("close fence", SYS(close, fence, 0, 0));
	struct drm_i915_gem_wait done = {.bo_handle = to, .timeout_ns = 5000000000};
	OK("wait", request(DRM_IOCTL_I915_GEM_WAIT, &done));
	r = wrong(b, 2654435761u);
	check("wrong words after copying", r, r == 0);

	/* The same through system calls instead of a mapping. */
	static uint32_t words[1024];
	struct drm_i915_gem_pread get = {.handle = to, .size = sizeof(words), .data_ptr = (uintptr_t)words};
	OK("read buffer", request(DRM_IOCTL_I915_GEM_PREAD, &get));
	check("word", words[1000], words[1000] == 1000 * 2654435761u);

	/* A shared buffer is the same buffer. */
	struct drm_prime_handle share = {.handle = to, .flags = DRM_CLOEXEC | DRM_RDWR};
	OK("share", request(DRM_IOCTL_PRIME_HANDLE_TO_FD, &share));
	r = SYS(lseek, share.fd, 0, 2);
	check("size of shared buffer", r, r == SIZE);
	struct drm_prime_handle back = {.fd = share.fd};
	OK("take shared buffer", request(DRM_IOCTL_PRIME_FD_TO_HANDLE, &back));
	check("same buffer", back.handle, back.handle == to);
	send_and_map(share.fd);
	OK("close shared buffer", SYS(close, share.fd, 0, 0));

	/* A child sees the mapping, and its changes arrive. */
	int status = -1;
	long child = SYS(fork, 0, 0, 0);
	if (child == 0) {
		int bad = wrong(b, 2654435761u) != 0;
		for (uint32_t i = 0; i < WORDS; i++)
			b[i] = i * 3;
		SYS(exit_group, bad, 0, 0);
	}
	OK("child", SYS(wait4, child, &status, 0));
	check("child's result", status, status == 0);
	r = wrong(b, 3);
	check("wrong words after the child", r, r == 0);

	own_memory(b, to, commands);
	fill(b, 3);

	/* Waiting for something that never happens. */
	struct drm_syncobj_create event = {0};
	OK("event", request(DRM_IOCTL_SYNCOBJ_CREATE, &event));
	struct drm_syncobj_wait never = {.handles = (uintptr_t)&event.handle, .count_handles = 1,
		.flags = DRM_SYNCOBJ_WAIT_FLAGS_WAIT_FOR_SUBMIT};
	r = request(DRM_IOCTL_SYNCOBJ_WAIT, &never);
	check("timeout", r, r == -ETIME);
	child = SYS(fork, 0, 0, 0);
	if (child == 0) {
		never.timeout_nsec = INT64_MAX;
		request(DRM_IOCTL_SYNCOBJ_WAIT, &never);
		SYS(exit_group, 1, 0, 0);
	}
	sleep_ms(200);
	OK("kill the waiting child", SYS(kill, child, 9, 0));
	OK("child", SYS(wait4, child, &status, 0));
	check("child was killed", status, (status & 127) == 9);

	/* The mapping outlives the handle and the file. */
	struct drm_gem_close gone = {.handle = to};
	OK("close buffer", request(DRM_IOCTL_GEM_CLOSE, &gone));
	OK("close card", SYS(close, card, 0, 0));
	r = wrong(b, 3);
	check("wrong words after closing", r, r == 0);
	OK("unmap", SYS(munmap, a, SIZE, 0));
	OK("unmap", SYS(munmap, b, SIZE, 0));

	/* Again and again, nothing may stay behind. */
	for (int i = 0; i < 50 && failures == 0; i++) {
		card = SYS(open, "/dev/dri/renderD128", O_RDWR, 0);
		struct drm_i915_gem_create c = {.size = SIZE};
		struct drm_i915_gem_mmap_offset m = {.flags = I915_MMAP_OFFSET_WB};
		r = request(DRM_IOCTL_I915_GEM_CREATE, &c);
		m.handle = c.handle;
		r |= request(DRM_IOCTL_I915_GEM_MMAP_OFFSET, &m);
		long p = map_file(SIZE, PROT_READ | PROT_WRITE, card, m.offset);
		if (card < 0 || r < 0 || FAILED(p) || ((uint32_t *)p)[WORDS - 1] != 0)
			check("round", i, 0);
		else
			((uint32_t *)p)[i] = 1;
		if (!FAILED(p))
			SYS(munmap, p, SIZE, 0);
		SYS(close, card, 0, 0);
	}
end:
	finish();
}
