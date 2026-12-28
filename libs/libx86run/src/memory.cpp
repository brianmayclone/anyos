// Memory for translated code. One mapping can be executed, the other one
// with the same content can be written, and none can do both.
#include <FEXCore/Utils/AllocatorHooks.h>
#include <sys/mman.h>
#include <unistd.h>

using FEXCore::Allocator::CODE_WRITE_DISTANCE;

void *FEXCore::Allocator::AllocateCode(size_t size) {
    if (size > size_t(CODE_WRITE_DISTANCE)) return nullptr;
    const int memory = memfd_create("x86 code", MFD_CLOEXEC);
    if (memory < 0) return nullptr;
    const size_t all = CODE_WRITE_DISTANCE + size;
    void *place = mmap(nullptr, all, PROT_NONE, MAP_PRIVATE | MAP_ANONYMOUS | MAP_NORESERVE, -1, 0);
    char *run = static_cast<char *>(place), *write = run + CODE_WRITE_DISTANCE;
    const bool good = place != MAP_FAILED && !ftruncate(memory, size) &&
                      mmap(run, size, PROT_READ | PROT_EXEC, MAP_SHARED | MAP_FIXED, memory, 0) != MAP_FAILED &&
                      mmap(write, size, PROT_READ | PROT_WRITE, MAP_SHARED | MAP_FIXED, memory, 0) != MAP_FAILED;
    close(memory);
    if (!good && place != MAP_FAILED) munmap(place, all);
    if (!good) return nullptr;
    if (size < size_t(CODE_WRITE_DISTANCE)) munmap(run + size, CODE_WRITE_DISTANCE - size);
    return run;
}

void FEXCore::Allocator::FreeCode(void *code, size_t size) {
    munmap(code, size);
    munmap(Writable(code), size);
}
