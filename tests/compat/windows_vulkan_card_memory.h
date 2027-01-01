// SPDX-License-Identifier: MIT
// For windows_vulkan_as_card.c with -DCARD_MEMORY: what the Vulkan driver of a card does with
// memory that a program brings along (VK_EXT_external_memory_host). It becomes a resource of
// the card, and the card writes into it. The graphics service gives each memory that a
// program can see to its driver in this way. The commands are those of
// tests/drivers/nt/gpusim.c, so it needs that driver. 64 bits only, places as in d3dkmthk.h.
#include <stdint.h>
#include <stdio.h>

enum { PAGE = 4096, FILL = 5, CREATE_RESOURCE = 1, WRITE = 1, ZERO = 4 };
// To find out what takes memory for good: fewer pages, or no new memory after a return (-DFRESH=0)
#ifndef MOST_PAGES
#define MOST_PAGES 8
#endif
#ifndef FRESH
#define FRESH 1024
#endif
// With -DAS_RESOURCE=0 and -DEMPTY=ZERO only what kernels could do before #3105 needed more
#ifndef AS_RESOURCE
#define AS_RESOURCE CREATE_RESOURCE
#endif
#ifndef EMPTY
#define EMPTY (WRITE | ZERO)
#endif
#define CARD_CALLS(DO) DO(EnumAdapters2) DO(CreateDevice) DO(CreateContextVirtual) DO(CreatePagingQueue) \
    DO(CreateAllocation) DO(DestroyAllocation2) DO(MakeResident) DO(MapGpuVirtualAddress) \
    DO(CreateSynchronizationObject2) DO(SubmitCommand) DO(SignalSynchronizationObjectFromGpu) \
    DO(WaitForSynchronizationObjectFromCpu) DO(Lock2)
#define DECLARE(name) static LONG(WINAPI *name)(void *);
CARD_CALLS(DECLARE)

static struct { uint32_t device, context, queue, fence; uint64_t value; volatile uint64_t *paged, *seen; } card;
static struct { uint32_t handle; uint64_t at; volatile uint64_t *line; } commands;
static SRWLOCK card_lock = SRWLOCK_INIT;
#define AT(type, place) (*(type *)(d + (place)))
#define CALL(name) _Alignas(8) uint8_t d[512] = { 0 }; const char *const called = #name; LONG(WINAPI *const call)(void *) = name
#define DONE() done(called, call(d))

static bool done(const char *what, LONG status) {
    if (status) fprintf(stderr, "card memory: %s gives %#lx\n", what, (unsigned long)status);
    return !status;
}
// Memory of the program for `own`, or of the card. Returns its handle, and its resource for the former.
static uint32_t card_create(void *own, uint64_t pages, uint32_t *resource) {
    uint64_t private[2] = { pages * PAGE, own ? 2 : 1 };
    _Alignas(8) uint8_t info[40] = { 0 };
    *(void **)(info + 8) = own, *(void **)(info + 16) = private, *(uint32_t *)(info + 24) = sizeof private;
    CALL(CreateAllocation);
    AT(uint32_t, 0) = card.device, AT(uint32_t, 44) = 1, AT(void *, 48) = info;
    AT(uint32_t, 56) = own ? AS_RESOURCE : 0;
    if (!DONE()) return 0;
    *resource = AT(uint32_t, 4);
    return *(uint32_t *)info;
}
static uint64_t card_map(uint32_t handle, uint64_t pages, uint64_t protection) {
    CALL(MapGpuVirtualAddress);
    AT(uint32_t, 0) = card.queue, AT(uint32_t, 32) = handle, AT(uint64_t, 48) = pages, AT(uint64_t, 56) = protection;
    return DONE() && AT(uint64_t, 96) <= *card.paged ? AT(uint64_t, 88) : 0;
}
static uint64_t card_show(uint32_t handle, uint64_t pages) {
    CALL(MakeResident);
    AT(uint32_t, 0) = card.queue, AT(uint32_t, 4) = 1, AT(void *, 8) = &handle;
    return DONE() && AT(uint64_t, 32) <= *card.paged ? card_map(handle, pages, WRITE) : 0;
}
static bool card_fill(uint64_t to, uint64_t pages, uint64_t with) {
    commands.line[0] = pages << 32 | FILL, commands.line[1] = 0, commands.line[2] = to, commands.line[3] = with;
    {
        CALL(SubmitCommand);
        AT(uint64_t, 0) = commands.at, AT(uint32_t, 8) = 32, AT(uint32_t, 24) = 1, AT(uint32_t, 28) = card.context;
        if (!DONE()) return false;
    }
    card.value++;
    {
        CALL(SignalSynchronizationObjectFromGpu);
        AT(uint32_t, 0) = card.context, AT(uint32_t, 4) = 1, AT(void *, 8) = &card.fence, AT(void *, 16) = &card.value;
        if (!DONE()) return false;
    }
    CALL(WaitForSynchronizationObjectFromCpu);
    AT(uint32_t, 0) = card.device, AT(uint32_t, 4) = 1, AT(void *, 8) = &card.fence, AT(void *, 16) = &card.value;
    return DONE() && *card.seen == card.value;
}
static volatile uint64_t *card_look(uint32_t handle) {
    CALL(Lock2);
    AT(uint32_t, 0) = card.device, AT(uint32_t, 4) = handle;
    return DONE() ? AT(volatile uint64_t *, 16) : NULL;
}
static bool card_destroy(uint32_t handle, uint32_t resource) {
    CALL(DestroyAllocation2);
    AT(uint32_t, 0) = card.device, AT(uint32_t, 4) = resource;
    if (!resource) AT(void *, 8) = &handle, AT(uint32_t, 16) = 1;
    return DONE();
}
static bool all_are(volatile uint64_t *at, uint64_t pages, uint64_t with) {
    for (uint64_t i = 0; i < pages * PAGE / 8; i++) if (at[i] != with) return false;
    return true;
}
// Before the service takes its rights from the worker, as the drivers of cards do it.
static bool card_open(void) {
    HMODULE gdi = LoadLibraryA("gdi32.dll");
#define FIND(name) if (!(name = (LONG(WINAPI *)(void *))(void *)GetProcAddress(gdi, "D3DKMT" #name))) return false;
    CARD_CALLS(FIND)
    struct { uint32_t handle, luid[2], sources, precise; } list[16] = { 0 };
    {
        CALL(EnumAdapters2);
        AT(uint32_t, 0) = 16, AT(void *, 8) = list;
        if (!DONE() || !AT(uint32_t, 0)) return false;
    }
    {
        CALL(CreateDevice);
        AT(uint32_t, 0) = list[0].handle;
        if (!DONE()) return false;
        card.device = AT(uint32_t, 12);
    }
    {
        CALL(CreateContextVirtual);
        AT(uint32_t, 0) = card.device;
        if (!DONE()) return false;
        card.context = AT(uint32_t, 32);
    }
    {
        CALL(CreatePagingQueue);
        AT(uint32_t, 0) = card.device;
        if (!DONE()) return false;
        card.queue = AT(uint32_t, 8), card.paged = AT(volatile uint64_t *, 16);
    }
    {
        CALL(CreateSynchronizationObject2);
        AT(uint32_t, 0) = card.device, AT(uint32_t, 8) = 5;
        if (!DONE()) return false;
        card.fence = AT(uint32_t, 88), card.seen = AT(volatile uint64_t *, 24);
    }
    uint32_t none;
    commands.handle = card_create(NULL, 1, &none);
    if (!commands.handle || !(commands.at = card_show(commands.handle, 1))) return false;
    return (commands.line = card_look(commands.handle)) != NULL;
}
// The card keeps the last memory until the next one comes. The service may have given it back
// by then, but the pages stay those of the card.
static struct { volatile uint64_t *own, *seen; uint64_t at, pages; uint32_t handle, resource; } last;
static bool card_lets_go(volatile uint64_t *next) {
    if (!last.handle) return true;
    uint8_t byte;
    const bool gone = last.own == next || !ReadProcessMemory(GetCurrentProcess(), (void *)last.own, &byte, 1, NULL);
    // What the program still has is not for a test to write into.
    bool good = !gone || card_fill(last.at, last.pages, 77);
    uint64_t *fresh = NULL;
    if (gone && FRESH) {
        // If the pages were free, this would now get some of them, and both patterns could not stay.
        fresh = VirtualAlloc(NULL, FRESH * PAGE, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
        for (uint64_t i = 0; fresh && i < (uint64_t)FRESH * PAGE / 8; i++) fresh[i] = 99;
        good = good && fresh && all_are(last.seen, last.pages, 77) && card_fill(last.at, last.pages, 78)
            && all_are(last.seen, last.pages, 78) && all_are(fresh, FRESH, 99);
        if (fresh) VirtualFree(fresh, 0, MEM_RELEASE);
    }
#ifdef SHOW_PLACES
    fprintf(stderr, "card places: own %p seen %p fresh %p card %#llx%s\n", (void *)last.own, (void *)last.seen, (void *)fresh,
            (unsigned long long)last.at, gone ? " given back" : "");
#endif
    good = card_destroy(last.handle, last.resource) && good;
    last.handle = 0;
    if (gone) fprintf(stderr, "card memory: pages that the service gave back are %s\n", good ? "right" : "WRONG");
    return good;
}
static bool card_takes(volatile uint64_t *own, uint64_t bytes) {
    const uint64_t pages = bytes / PAGE < MOST_PAGES ? bytes / PAGE : MOST_PAGES, with = 0x1122334455667788ull;
    if (!pages) return true;
    AcquireSRWLockExclusive(&card_lock);
    bool good = card_lets_go(own);
    // Addresses without memory, where the card may still write. Drivers ask for both at once.
    static bool empty;
    if (!empty) empty = card_map(0, 16, EMPTY) != 0;
    good = good && empty;
    uint32_t resource = 0, handle = card_create((void *)own, pages, &resource);
    const uint64_t at = handle ? card_show(handle, pages) : 0;
    volatile uint64_t *seen = at ? card_look(handle) : NULL;
    good = good && seen && !resource == !AS_RESOURCE && card_fill(at, pages, with) && all_are(own, pages, with)
        && card_fill(at, pages, 0) && all_are(own, pages, 0);
    if (good)
        last.own = own, last.seen = seen, last.at = at, last.pages = pages, last.handle = handle, last.resource = resource;
    else if (handle)
        card_destroy(handle, resource);
    ReleaseSRWLockExclusive(&card_lock);
    fprintf(stderr, "card memory: %llu pages of a program are %s\n", (unsigned long long)pages, good ? "right" : "WRONG");
    return good;
}

static PFN_vkAllocateMemory allocate;
static VKAPI_ATTR VkResult VKAPI_CALL allocate_on_card(VkDevice device, const VkMemoryAllocateInfo *info,
                                                       const VkAllocationCallbacks *by, VkDeviceMemory *memory) {
    for (const VkBaseInStructure *s = info->pNext; s; s = s->pNext) {
        const VkImportMemoryHostPointerInfoEXT *host = (const void *)s;
        if (s->sType == VK_STRUCTURE_TYPE_IMPORT_MEMORY_HOST_POINTER_INFO_EXT
            && !card_takes(host->pHostPointer, info->allocationSize))
            return VK_ERROR_OUT_OF_DEVICE_MEMORY;
    }
    return allocate(device, info, by, memory);
}
