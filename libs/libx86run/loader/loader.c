// Puts the block into memory, for every kind of host, and passes calls on.
// The block is an ELF file that this library carries. It needs no other one.
#include "block.h"

typedef struct {
    uint8_t ident[16];
    uint16_t type, machine;
    uint32_t version;
    uint64_t entry, segments, sections;
    uint32_t flags;
    uint16_t size, segment_size, segment_count;
} File;
typedef struct {
    uint32_t type, flags;
    uint64_t offset, address, physical, stored, size, align;
} Segment;
typedef struct {
    uint64_t tag, value;
} Dynamic;
typedef struct {
    uint64_t place, kind;
    int64_t addend;
} Relocation;
enum { LOAD = 1, DYNAMIC = 2, MAY_EXECUTE = 1, MAY_WRITE = 2 };
enum { RELA = 7, RELA_SIZE = 8, RELATIVE = 1027, PAGE = 4096 };

extern const uint8_t x86_block_file[]; // block.S
static const Block *block;

static void copy(uint8_t *to, const uint8_t *from, size_t size) {
    while (size--) *to++ = *from++;
}

// Constant data stays writable, since hosts need no protection without it.
static BlockStart *place(const x86_system *system) {
    const File *file = (const File *)x86_block_file;
    const Segment *segments = (const Segment *)(x86_block_file + file->segments);
    uint64_t end = 0, table = 0, size = 0;
    for (int i = 0; i < file->segment_count; i++)
        if (segments[i].type == LOAD && segments[i].address + segments[i].size > end) end = segments[i].address + segments[i].size;
    size_t all = (end + PAGE - 1) & -(uint64_t)PAGE;
    uint8_t *base = system->map(all);
    if (!base) return 0;
    for (int i = 0; i < file->segment_count; i++)
        if (segments[i].type == LOAD) copy(base + segments[i].address, x86_block_file + segments[i].offset, segments[i].stored);
    for (int i = 0; i < file->segment_count; i++) {
        if (segments[i].type != DYNAMIC) continue;
        for (const Dynamic *d = (const Dynamic *)(base + segments[i].address); d->tag; d++) {
            if (d->tag == RELA) table = d->value;
            if (d->tag == RELA_SIZE) size = d->value;
        }
    }
    int good = 1;
    const Relocation *r = (const Relocation *)(base + table);
    for (size_t i = 0; i < size / sizeof *r; i++) {
        good &= r[i].kind == RELATIVE;
        *(uint64_t *)(base + r[i].place) = (uint64_t)base + r[i].addend;
    }
    for (int i = 0; good && i < file->segment_count; i++) {
        const Segment *s = &segments[i];
        if (s->type != LOAD || !(s->flags & MAY_EXECUTE)) continue;
        uint64_t from = s->address & -(uint64_t)PAGE, to = (s->address + s->size + PAGE - 1) & -(uint64_t)PAGE;
        good = !(s->flags & MAY_WRITE) && !system->protect(base + from, to - from, X86_EXECUTE);
        // Every line of the caches, in the smallest size that exists.
        for (uint64_t a = from; a < to; a += 16) __asm__ volatile("dc cvau, %0" : : "r"(base + a));
        __asm__ volatile("dsb ish");
        for (uint64_t a = from; a < to; a += 16) __asm__ volatile("ic ivau, %0" : : "r"(base + a));
        __asm__ volatile("dsb ish\n isb");
    }
    if (good) return (BlockStart *)(base + file->entry);
    system->unmap(base, all);
    return 0;
}

int x86_load(const x86_system *system) {
    if (block) return -1;
    BlockStart *start = place(system);
    if (start) block = start(system);
    return block ? 0 : -1;
}

x86_process *x86_process_create(const x86_config *config) {
    return block->process_create(config);
}
void x86_process_destroy(x86_process *process) {
    block->process_destroy(process);
}
x86_thread *x86_thread_create(x86_process *process, const x86_state *state, void *user) {
    return block->thread_create(process, state, user);
}
void x86_thread_destroy(x86_thread *thread) {
    block->thread_destroy(thread);
}
void *x86_thread_user(x86_thread *thread) {
    return block->thread_user(thread);
}
void x86_get_state(x86_thread *thread, x86_state *state) {
    block->get_state(thread, state);
}
void x86_set_state(x86_thread *thread, const x86_state *state) {
    block->set_state(thread, state);
}
void x86_run(x86_thread *thread, x86_event *event) {
    block->run(thread, event);
}
void x86_stop(x86_thread *thread) {
    block->stop(thread);
}
enum x86_fault_result x86_fault(x86_thread *thread, x86_host *host, enum x86_fault_kind kind, uint64_t address, uint32_t error) {
    return block->fault(thread, host, kind, address, error);
}
uint64_t x86_translator(uint64_t *size) {
    return block->translator(size);
}
void x86_invalidate(x86_process *process, uint64_t start, uint64_t size) {
    block->invalidate(process, start, size);
}
