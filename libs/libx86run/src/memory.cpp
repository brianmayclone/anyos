// Memory for translated code. The host maps the same pages twice, to execute
// and to write them.
#include "../runtime/runtime.h"
#include <FEXCore/Utils/AllocatorHooks.h>

static_assert(FEXCore::Allocator::CODE_WRITE_DISTANCE == X86_CODE_DISTANCE);

void *FEXCore::Allocator::AllocateCode(size_t size) {
    void *code = size <= X86_CODE_DISTANCE ? host->map_code(size) : nullptr;
    if (!code) give_up("no memory for code");
    return code;
}

void FEXCore::Allocator::FreeCode(void *code, size_t size) {
    host->unmap_code(code, size);
}
