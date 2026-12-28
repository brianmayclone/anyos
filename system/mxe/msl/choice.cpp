#include "choice.h"
#include "llvm/ADT/MapVector.h"
#include "llvm/IR/IRBuilder.h"
#include "llvm/IR/InstIterator.h"
#include "llvm/IR/Instructions.h"
#include "llvm/IR/IntrinsicInst.h"
#include "llvm/IR/Module.h"
#include "llvm/IR/Operator.h"
#include "llvm/Transforms/Utils/BasicBlockUtils.h"
#include <map>
#include <numeric>
using namespace llvm;
namespace {
struct Place { AllocaInst *in = nullptr; MapVector<Value *, APInt> moving; APInt fixed; };

/// Where a pointer leads inside of a variable, as a number plus values times numbers.
bool follow(const DataLayout &l, Value *p, Place &out) {
  unsigned bits = l.getIndexTypeSizeInBits(p->getType()); out.fixed = APInt(bits, 0);
  while (auto *g = dyn_cast<GEPOperator>(p)) { if (!g->collectOffset(l, bits, out.moving, out.fixed)) return false; p = g->getPointerOperand(); }
  out.in = dyn_cast<AllocaInst>(p); return out.in != nullptr;
}
/// What the start of the function puts into the variable, by offset. Empty if it is used in another way.
std::map<int64_t, Value *> contents(const DataLayout &l, AllocaInst *a) {
  std::map<int64_t, Value *> all; SmallVector<Value *, 8> todo{a};
  while (!todo.empty()) for (User *u : todo.pop_back_val()->users()) {
    if (isa<GEPOperator>(u)) { todo.push_back(u); continue; } if (isa<LoadInst>(u)) continue;
    // MXE's wrapper first zeroes or copies the argument table and then
    // writes every resource slot explicitly. Ignore only that initialisation,
    // never a later overwrite or an ordinary program's memory transfer.
    if (auto *init = dyn_cast<MemIntrinsic>(u); init && a->getMetadata("mxe.resource_table") &&
        init->getRawDest() == a && !init->isVolatile() &&
        init->getParent() == &a->getFunction()->getEntryBlock()) {
      for (Instruction &i : *init->getParent()) {
        if (&i == init) break;
        if (auto *s = dyn_cast<StoreInst>(&i); s && s->getPointerOperand()->stripInBoundsOffsets() == a) return {};
      }
      continue;
    }
    auto *s = dyn_cast<StoreInst>(u); Place p; if (!s || s->getValueOperand() == a || s->getParent() != &a->getFunction()->getEntryBlock() || !follow(l, s->getPointerOperand(), p) || !p.moving.empty()) return {};
    if (!all.emplace(p.fixed.getSExtValue(), s->getValueOperand()).second) return {};
  }
  return all;
}
}  // namespace

bool msl::choose(Function &f) {
  const DataLayout &l = f.getParent()->getDataLayout(); SmallVector<LoadInst *, 16> loads; bool changed = false;
  for (Instruction &i : instructions(f)) if (auto *x = dyn_cast<LoadInst>(&i)) { Place p; if ((x->getType()->isPointerTy() || x->getType()->isIntegerTy(64)) && follow(l, x->getPointerOperand(), p) && !p.moving.empty()) loads.push_back(x); }
  for (LoadInst *x : loads) {
    SmallVector<CallInst *, 4> calls; bool only = true; for (User *u : x->users()) { auto *c = dyn_cast<CallInst>(u); if (c && c->getCalledFunction() && c->getCalledFunction()->getName().starts_with("air.")) { if (!is_contained(calls, c)) calls.push_back(c); } else only = false; } if (!only || calls.empty()) continue;
    Place p; follow(l, x->getPointerOperand(), p); uint64_t step = 0; for (auto &m : p.moving) step = std::gcd(step, uint64_t(std::abs(m.second.getSExtValue()))); if (!step) continue;
    SmallVector<std::pair<int64_t, Value *>, 16> can; for (auto &[at, v] : contents(l, p.in)) if (v->getType() == x->getType() && (at - p.fixed.getSExtValue()) % int64_t(step) == 0) can.push_back({at, v}); if (can.empty()) continue;
    IRBuilder<> b(x); Value *at = b.getInt64(p.fixed.getSExtValue()); for (auto &m : p.moving) at = b.CreateAdd(at, b.CreateMul(b.CreateSExtOrTrunc(m.first, b.getInt64Ty()), b.getInt64(m.second.getSExtValue())));
    for (CallInst *c : calls) {
      BasicBlock *from = c->getParent(), *rest = SplitBlock(from, c); from->getTerminator()->eraseFromParent(); IRBuilder<> k(from); PHINode *all = nullptr; if (!c->getType()->isVoidTy()) { IRBuilder<> r(&rest->front()); all = r.CreatePHI(c->getType(), unsigned(can.size())); } SwitchInst *s = nullptr;
      for (auto &[place, v] : can) { BasicBlock *n = BasicBlock::Create(f.getContext(), "", &f, rest); if (!s) s = k.CreateSwitch(at, n, unsigned(can.size())); else s->addCase(k.getInt64(uint64_t(place)), n); Instruction *own = c->clone(); own->insertInto(n, n->end()); own->replaceUsesOfWith(x, v); BranchInst::Create(rest, n); if (all) all->addIncoming(own, n); }
      if (all) c->replaceAllUsesWith(all); c->eraseFromParent();
    }
    x->eraseFromParent(); changed = true;
  }
  return changed;
}
