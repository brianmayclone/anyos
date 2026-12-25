// Textures and samplers that a function picks out of an array while it runs.
#pragma once
namespace llvm { class Function; }
namespace msl {
/// Makes one call for each texture that can be meant, and a branch to the right one. True if something changed.
bool choose(llvm::Function &function);
}
