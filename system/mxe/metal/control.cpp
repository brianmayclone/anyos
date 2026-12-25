#include "control.h"
#include "llvm/Analysis/LoopInfo.h"
#include "llvm/Analysis/PostDominators.h"
#include "llvm/IR/Dominators.h"
#include "llvm/IR/Instructions.h"
#include "llvm/Transforms/Utils/BasicBlockUtils.h"
#include <vector>
using namespace llvm;

// The blocks between `from` and `meet` that lead to `meet` get a meeting point of their own.
static BasicBlock *own_meeting(BasicBlock *from, BasicBlock *meet, DominatorTree &tree) {
  SmallVector<BasicBlock *, 8> before;
  for (BasicBlock *p : predecessors(meet)) if (tree.dominates(from, p) && !is_contained(before, p)) before.push_back(p);
  return before.empty() ? nullptr : SplitBlockPredecessors(meet, before, ".meet");
}

bool nest(Function &f, Control &out, std::string &error) {
  {
    // The first and the last block of a loop do nothing else. A block that starts a loop and a choice would need both marks.
    DominatorTree tree(f); LoopInfo loops(tree);
    for (Loop *l : loops.getLoopsInPreorder()) {
      BasicBlock *head = l->getHeader(), *last = l->getLoopLatch(); if (!last || !l->getExitBlock()) { error = "a loop with several ends"; return false; }
      if (last->getTerminator()->getNumSuccessors() == 2 && !l->contains(last)) { error = "an unusual loop"; return false; }
      SplitBlock(last, last->getTerminator()->getIterator(), &tree, &loops);
      SplitBlock(head, head->getFirstNonPHIOrDbg()->getIterator(), &tree, &loops);
    }
  }
  // Inner choices first. Each meeting point may belong to one choice or loop only.
  for (int round = 0; round < 10000; round++) {
    DominatorTree tree(f); PostDominatorTree after(f); LoopInfo loops(tree); out.merge.clear(); out.next.clear();
    std::map<BasicBlock *, BasicBlock *> taken; bool again = false;
    std::vector<BasicBlock *> order; for (auto *n : post_order(tree.getRootNode())) order.push_back(n->getBlock());
    for (BasicBlock *b : order) {
      BasicBlock *meet = nullptr; Loop *l = loops.getLoopFor(b); bool head = l && l->getHeader() == b;
      if (head) { meet = l->getExitBlock(); if (!meet || !l->getLoopLatch()) { error = "a loop with several ends"; return false; } out.next[b] = l->getLoopLatch(); }
      else {
        auto *branch = dyn_cast<BranchInst>(b->getTerminator()); if (!branch || !branch->isConditional()) continue;
        if (l && l->getLoopLatch() == b) continue;  // the end of a loop
        auto *node = after.getNode(b); node = node ? node->getIDom() : nullptr; meet = node ? node->getBlock() : nullptr;
        if (!meet) { error = "a choice whose ways never meet"; return false; }
      }
      if (taken.count(meet) || (l && !head && l->getLoopLatch() == meet)) {
        // The one inside gets the new block.
        BasicBlock *inner = taken.count(meet) ? taken[meet] : b, *fresh = own_meeting(inner, meet, tree);
        if (!fresh) { error = "choices that cannot be nested"; return false; }
        again = true; break;
      }
      taken[meet] = b; out.merge[b] = meet;
    }
    if (!again) return true;
  }
  error = "too many nested choices"; return false;
}
