// Brings the branches of a function into the nested form that SPIR-V demands.
#pragma once
#include "llvm/IR/Function.h"
#include <map>
#include <string>

struct Control {
  /// Where the ways of a branch meet again, and for the first block of a loop its last block.
  std::map<const llvm::BasicBlock *, llvm::BasicBlock *> merge, next;
};
/// False if the function cannot be brought into that form.
bool nest(llvm::Function &f, Control &out, std::string &error);
