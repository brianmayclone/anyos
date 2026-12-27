// QEMU virt / AAVMF only. All addresses below are physical, identity mapped.
#include "kernel.h"

typedef unsigned long long u64;
typedef unsigned int u32;
typedef unsigned char u8;

enum {
    RAM = 0x40000000, HANDOFF = 0x403ff000, KERNEL = 0x40400000,
    PAGE = 4096,
    AllocateAddress = 2, LoaderData = 2, BootCode = 3, BootData = 4,
    Conventional = 7, Acpi = 9, Nvs = 10
};
#define LIMIT 0x80000000ULL
#define EFI_ERROR(n) ((1ULL << 63) | (n))

typedef struct {
    u32 type, pad;
    u64 phys, virt, pages, attrs;
} Descriptor;

typedef struct {
    u64 header[3];
    void *tpl[2];
    u64 (*allocate)(u32, u32, u64, u64 *);
    u64 (*release)(u64, u64);
    u64 (*map)(u64 *, void *, u64 *, u64 *, u32 *);
    void *pool_to_unload[21];
    u64 (*exit_boot_services)(void *, u64);
} Services;

typedef struct {
    u64 guid[2], address;
} Config;

typedef struct {
    u64 header[3], vendor, revision, console[6], runtime;
    Services *boot;
    u64 count;
    Config *config;
} System;
_Static_assert(__builtin_offsetof(System, boot) == 96, "EFI system layout");
_Static_assert(__builtin_offsetof(Services, exit_boot_services) == 232, "EFI boot layout");

extern const u8 payload[], payload_end[];
_Noreturn void enter_kernel(u64, u64, u64);

// The fixed PL011 avoids any allocation or EFI service calls during exit.
static void put(u8 c) {
    volatile u32 *uart = (volatile u32 *)0x09000000;
    while (uart[6] & 32) {}
    *uart = c;
}
static void print(const char *s) {
    while (*s) put(*s++);
}
static void hex(u64 n) {
    print("0x");
    for (int i = 28; i >= 0; i -= 4) put("0123456789abcdef"[n >> i & 15]);
}
static u64 fail(const char *msg) {
    print("anyOS EFI: ");
    print(msg);
    print("\r\n");
    return EFI_ERROR(1);
}

static u64 acpi_root(System *sys) {
    // EFI_ACPI_20_TABLE_GUID 8868e871-e4f1-11d3-bc22-0080c73c8881
    for (u64 i = 0; i < sys->count; i++) {
        Config c = sys->config[i];
        if (c.guid[0] == 0x11d3e4f18868e871ULL && c.guid[1] == 0x81883cc7800022bcULL)
            return c.address;
    }
    return 0;
}

static _Alignas(8) u8 map[128 * 1024];
static u64 key;

// AAVMF supplies ascending descriptors. Reject overlaps and stop the usable
// prefix at any gap or foreign reservation. Boot services occupy pages as low
// as RAM+64MiB, but become reclaimable once ExitBootServices succeeds.
static u64 inspect(Services *bs, u64 reserved_end, u64 root) {
    u64 size = sizeof map, step = 0;
    u32 version = 0;
    if (bs->map(&size, map, &key, &step, &version) || version != 1 ||
        step < sizeof(Descriptor) || step % 8 || size > sizeof map || size % step)
        return 0;
    u64 *out = (u64 *)HANDOFF;
    u64 previous = 0, end = HANDOFF, count = 0;
    int found = 0;
    for (u64 i = 0; i < size; i += step) {
        Descriptor *d = (Descriptor *)(map + i);
        u64 lo = d->phys;
        if (lo % PAGE || !d->pages || d->pages > (~0ULL - lo) / PAGE)
            return 0;
        u64 hi = lo + d->pages * PAGE;
        if (hi <= RAM || lo >= LIMIT) continue;
        if (lo < previous) return 0;
        previous = hi;
        if (lo == end && !(d->attrs >> 63) && (d->attrs & 8)) {
            if (lo == HANDOFF && d->type == LoaderData && hi >= reserved_end)
                end = reserved_end;
            else if (lo >= reserved_end &&
                     (d->type == Conventional || d->type == BootCode || d->type == BootData))
                end = hi < LIMIT ? hi : LIMIT;
        }
        if (d->type != Acpi && d->type != Nvs) continue;
        if (lo < reserved_end || hi > LIMIT || count >= (PAGE / 8 - 4) / 2) return 0;
        out[4 + count * 2] = lo;
        out[5 + count * 2] = hi;
        count++;
        if (lo <= root && root <= hi - 36) found = 1;
    }
    if (end < reserved_end || end < 0x44000000 || !found) return 0;
    out[0] = 0x41435049414e594fULL;
    out[1] = end;
    out[2] = root;
    out[3] = count;
    return end;
}

u64 efi_main(void *image, System *sys) {
    Services *bs = sys->boot;
    u64 root = acpi_root(sys);
    if (!root) return fail("missing ACPI");
    u64 start = HANDOFF;
    u64 pages = (KERNEL_END - HANDOFF + PAGE - 1) / PAGE;
    if (bs->allocate(AllocateAddress, LoaderData, pages, &start))
        return fail("allocation failed");

    // RAM below this page is reserved by the kernel's early allocator.
    for (u64 i = 0; i < PAGE / 8; i++) ((u64 *)HANDOFF)[i] = 0;
    u8 *kernel = (u8 *)KERNEL;
    u64 bytes = (u64)payload_end - (u64)payload;
    for (u64 i = 0; i < bytes; i++) kernel[i] = payload[i];
    for (u64 i = bytes; i < KERNEL_END - KERNEL; i++) kernel[i] = 0;
    for (int pass = 0; pass < 3; pass++) {
        u64 end = inspect(bs, start + pages * PAGE, root);
        if (!end) {
            if (!pass) {
                bs->release(start, pages);
                return fail("invalid final memory map");
            }
            break;
        }
        u64 status = bs->exit_boot_services(image, key);
        if (!status) {
            print("anyOS EFI: RSDP="); hex(root);
            print(" ram_end="); hex(end); print("\r\n");
            enter_kernel(HANDOFF, ENTRY, KERNEL_END);
        }
        if (status != EFI_ERROR(2)) break;
    }
    // A failed ExitBootServices may already have torn down some services.
    fail("ExitBootServices failed");
    for (;;) __asm__ volatile("wfe");
}
