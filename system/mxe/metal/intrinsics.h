// The compiler shortens code with functions of its own, `llvm.copysign` for example, that SPIR-V has no word for.
#pragma once
#include "llvm/IR/Function.h"

/// Writes them out as plain arithmetic. What SPIR-V knows, and what cannot be written this way, stays.
void write_out(llvm::Function &f);
