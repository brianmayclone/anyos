// Builds the shells around entry functions, and finds out where pointers lead.
#include "shell.h"
#include "choice.h"
#include "llvm/IR/IRBuilder.h"
#include "llvm/IR/IntrinsicInst.h"
#include "llvm/IR/Module.h"
#include "llvm/IR/InstIterator.h"
#include "llvm/IR/PassManager.h"
#include "llvm/Passes/PassBuilder.h"
#include "llvm/Transforms/IPO/AlwaysInliner.h"
#include "llvm/Transforms/IPO/GlobalDCE.h"
#include "llvm/Transforms/IPO/GlobalOpt.h"
#include "llvm/Transforms/Scalar/ADCE.h"
#include "llvm/Transforms/Scalar/EarlyCSE.h"
#include "llvm/Transforms/Scalar/IndVarSimplify.h"
#include "llvm/Transforms/Scalar/InferAddressSpaces.h"
#include "llvm/Transforms/Scalar/InstSimplifyPass.h"
#include "llvm/Transforms/Scalar/LoopPassManager.h"
#include "llvm/Transforms/Scalar/LoopRotation.h"
#include "llvm/Transforms/Scalar/LoopUnrollPass.h"
#include "llvm/Transforms/Scalar/SROA.h"
#include "llvm/Transforms/Scalar/SimplifyCFG.h"
using namespace llvm;
namespace msl {
namespace {
enum { Thread = 0, Device = 1, Constants = 2, Group = 3 };

Type *type(LLVMContext &c, const Piece &p) {
  Type *e = p.element == 'b' ? Type::getInt1Ty(c) : p.element != 'f' ? Type::getIntNTy(c, p.bits) : p.bits == 16 ? Type::getHalfTy(c) : Type::getFloatTy(c);
  return p.count > 1 ? FixedVectorType::get(e, p.count) : e;
}
void store(IRBuilder<> &b, Value *v, Value *at) { if (v->getType()->isIntegerTy(1)) v = b.CreateZExt(v, b.getInt8Ty()); b.CreateAlignedStore(v, at, Align(1)); }
Value *load(IRBuilder<> &b, const Piece &p, Value *at) { Type *t = type(b.getContext(), p); if (t->isIntegerTy(1)) return b.CreateTrunc(b.CreateAlignedLoad(b.getInt8Ty(), at, Align(1)), t); return b.CreateAlignedLoad(t, at, Align(1)); }

struct List {
  LLVMContext &c; SmallVector<Metadata *, 12> all;
  void word(StringRef s) { all.push_back(MDString::get(c, s)); }
  void number(uint32_t n) { all.push_back(ConstantAsMetadata::get(ConstantInt::get(Type::getInt32Ty(c), n))); }
  void type(StringRef t, StringRef name) { word("air.arg_type_name"); word(t); word("air.arg_name"); word(name); }
  MDNode *done() { return MDNode::get(c, all); }
};
/// The name by which a fragment function finds what a vertex function gave.
std::string link(const Piece &p) { return p.what == "user" && !p.words.empty() ? "user(" + p.words[0] + ")" : "generated(" + p.name + ")"; }

void ways(List &l, const Piece &p) {
  bool flat = false, none = false; StringRef where = "center";
  for (const std::string &a : p.also) { if (a == "flat") flat = true; StringRef s = a; if (s.ends_with("_no_perspective")) none = true; if (s.starts_with("centroid")) where = "centroid"; if (s.starts_with("sample")) where = "sample"; }
  if (flat) { l.word("air.flat"); return; } l.word(("air." + where).str()); l.word(none ? "air.no_perspective" : "air.perspective");
}
unsigned first(const Piece &p) { unsigned n = 0; if (!p.words.empty()) StringRef(p.words[0]).getAsInteger(10, n); return n; }
}  // namespace

bool wrap(Module &m, const Entry &e, std::string &error) {
  LLVMContext &c = m.getContext(); Function *in = m.getFunction(e.inner); if (!in) { error = "the function " + e.name + " got lost"; return false; }
  SmallVector<Type *, 16> takes; Type *near = PointerType::get(c, Device), *group = PointerType::get(c, Group), *fixed = PointerType::get(c, Constants);
  SmallVector<Metadata *, 16> inputs, outputs;
  auto declare = [&](const Parameter &p, uint64_t) { for (const Piece &x : p.pieces) {
    if (x.absent) continue;
    List l{c}; l.number(uint32_t(takes.size())); Type *t = type(c, x);
    switch (p.form) {
    case Form::Table:
    case Form::Buffer: t = near; l.word("air.buffer"); l.word("air.location_index"); l.number(uint32_t(p.place)); l.number(1); l.word(p.writes ? "air.read_write" : "air.read"); l.type(p.type, x.name); break;
    case Form::Group: t = group; l.word("air.buffer"); if (p.place == 31) { l.word("air.imageblock_bytes"); l.number(uint32_t(p.bytes)); } l.word("air.location_index"); l.number(uint32_t(p.place)); l.number(1); l.word("air.read_write"); l.type(p.type, x.name); break;
    case Form::Texture: t = near; l.word("air.texture"); l.word("air.location_index"); l.number(uint32_t(p.place)); l.number(1); l.word("air." + x.what); l.type(p.type, x.name); break;
    case Form::Sampler: t = fixed; l.word("air.sampler"); l.word("air.location_index"); l.number(uint32_t(p.place)); l.number(1); l.type("sampler", x.name); break;
    default:
      if (e.stage == "vertex" && x.what == "attribute") { l.word("air.vertex_input"); l.word("air.location_index"); l.number(first(x)); l.number(1); }
      else if (e.stage == "fragment" && (x.what.empty() || x.what == "user")) { l.word("air.fragment_input"); l.word(link(x)); ways(l, x); }
      else if (x.what.empty()) { error = "nothing says where " + x.name + " comes from"; return; }
      else if (e.stage == "fragment" && x.what == "color") { l.word("air.render_target"); l.number(first(x)); l.number(0); }
      else l.word("air." + x.what);
      l.type(x.type, x.name);
    }
    takes.push_back(t); inputs.push_back(l.done());
  } };
  for (const Parameter &p : e.parameters) p.leaves(declare); if (!error.empty()) return false;
  SmallVector<Type *, 8> gives;
  for (const Piece &x : e.results) {
    if (x.absent) continue;
    List l{c}; gives.push_back(type(c, x));
    if (x.what == "color") { l.word("air.render_target"); l.number(first(x)); unsigned second = 0; for (const std::string &a : x.also) if (StringRef(a).starts_with("index")) StringRef(a).substr(5).getAsInteger(10, second); l.number(second); }
    else if (x.what.empty() || x.what == "user") { l.word("air.vertex_output"); l.word(link(x)); }
    else l.word("air." + x.what);
    l.type(x.type, x.name); outputs.push_back(l.done());
  }
  Type *back = gives.empty() ? Type::getVoidTy(c) : (Type *)StructType::get(c, gives);
  if (Function *old = m.getFunction(e.name)) old->setName(e.name + ".cxx");
  Function *f = Function::Create(FunctionType::get(back, takes, false), GlobalValue::ExternalLinkage, e.name, m); IRBuilder<> b(BasicBlock::Create(c, "", f)); SmallVector<Value *, 16> hands; unsigned n = 0;
  auto room = [&](uint64_t bytes, uint64_t align) { auto *a = b.CreateAlloca(ArrayType::get(b.getInt8Ty(), std::max<uint64_t>(bytes, 1))); a->setAlignment(Align(std::max<uint64_t>(align, 1))); return a; };
  // Puts what one argument brings to its place in memory.
  auto fill = [&](const Parameter &p, Value *a) {
    if (p.form != Form::Pieces && p.pieces[0].absent) return;
    if (p.form == Form::Table) {
      b.CreateMemCpy(a, Align(1), f->getArg(n++), Align(1), p.bytes);
      return;
    }
    if (p.form == Form::Texture || p.form == Form::Buffer || p.form == Form::Group) { b.CreateStore(b.CreateAddrSpaceCast(f->getArg(n++), b.getPtrTy()), a); return; }
    if (p.form == Form::Sampler) { b.CreateStore(b.CreatePtrToInt(f->getArg(n++), b.getInt64Ty()), a); return; }
    for (const Piece &x : p.pieces) if (!x.absent) store(b, f->getArg(n++), b.CreateConstInBoundsGEP1_64(b.getInt8Ty(), a, x.offset));
  };
  for (const Parameter &p : e.parameters) {
    const bool absent = p.form != Form::Pieces && p.form != Form::Bundle && p.pieces[0].absent;
    if (absent && (p.form == Form::Buffer || p.form == Form::Group)) { hands.push_back(ConstantPointerNull::get(b.getPtrTy())); continue; }
    if (p.form == Form::Buffer || p.form == Form::Group) { hands.push_back(b.CreateAddrSpaceCast(f->getArg(n++), b.getPtrTy())); continue; }
    auto *a = room(p.bytes, p.align); hands.push_back(a);
    if (p.form == Form::Bundle && !p.arguments.empty())
      a->setMetadata("mxe.resource_table", MDNode::get(c, {}));
    if (p.form == Form::Bundle || any_of(p.pieces, [](const Piece &x) { return x.absent; })) b.CreateMemSet(a, b.getInt8(0), p.bytes, Align(1));
    // A resource-bearing child lives behind a GPU pointer. Preserve its
    // scalar data, overlay the declared image/sampler bindings and replace
    // only the private parent's pointer. The actual buffers stay immutable.
    auto populate = [&](auto &&self, const Parameter &table, Value *base) -> void {
      for (const auto &part : table.members) {
        auto *at = b.CreateConstInBoundsGEP1_64(b.getInt8Ty(), base, part.offset);
        if (part.form != Form::Bundle) { fill(part, at); continue; }
        auto *copy = room(part.bytes, part.align);
        copy->setMetadata("mxe.resource_table", MDNode::get(c, {}));
        auto *src = b.CreateAlignedLoad(b.getPtrTy(), at, Align(1));
        b.CreateMemCpy(copy, Align(1), src, Align(1), part.bytes);
        self(self, part, copy);
        b.CreateAlignedStore(copy, at, Align(1));
      }
    };
    if (p.form == Form::Bundle && !p.arguments.empty()) populate(populate, p, a);
    else p.leaves([&](const Parameter &x, uint64_t at) { fill(x, b.CreateConstInBoundsGEP1_64(b.getInt8Ty(), a, at)); });
  }
  Value *r = nullptr; if (e.returns) hands.push_back(r = room(e.result_bytes, 16));
  if (hands.size() != in->arg_size()) { error = "the function " + e.name + " has other arguments than expected"; return false; }
  b.CreateCall(in, hands); if (gives.empty()) b.CreateRetVoid(); else { Value *all = PoisonValue::get(back); unsigned i = 0; for (const Piece &x : e.results) if (!x.absent) all = b.CreateInsertValue(all, load(b, x, b.CreateConstInBoundsGEP1_64(b.getInt8Ty(), r, x.offset)), i++); b.CreateRet(all); }
  Metadata *whole[] = {ConstantAsMetadata::get(f), MDNode::get(c, outputs), MDNode::get(c, inputs)}; m.getOrInsertNamedMetadata("air." + e.stage)->addOperand(MDNode::get(c, whole)); return true;
}

static bool says(Value *v, StringRef what) { auto *g = dyn_cast<GlobalVariable>(v->stripPointerCasts()); auto *d = g && g->hasInitializer() ? dyn_cast<ConstantDataSequential>(g->getInitializer()) : nullptr; return d && d->isCString() && d->getAsCString() == what; }

/// Threadgroup variables get their own memory, other notes of the compiler go.
static void notes(Module &m) {
  SmallVector<IntrinsicInst *, 32> all; for (Function &f : m) for (BasicBlock &b : f) for (Instruction &i : b) if (auto *x = dyn_cast<IntrinsicInst>(&i)) if (x->getIntrinsicID() == Intrinsic::var_annotation || x->getIntrinsicID() == Intrinsic::ptr_annotation) all.push_back(x);
  for (IntrinsicInst *x : all) {
    auto *a = dyn_cast<AllocaInst>(x->getArgOperand(0)->stripPointerCasts());
    // The variable that holds a pointer given to the function stays where it is.
    bool given = a && any_of(a->users(), [](User *u) { auto *s = dyn_cast<StoreInst>(u); return s && isa<Argument>(s->getValueOperand()); });
    if (x->getIntrinsicID() == Intrinsic::var_annotation && a && !given && !a->getAllocatedType()->isPointerTy() && says(x->getArgOperand(1), "threadgroup")) {
      auto *g = new GlobalVariable(m, a->getAllocatedType(), false, GlobalValue::InternalLinkage, UndefValue::get(a->getAllocatedType()), "group", nullptr, GlobalValue::NotThreadLocal, Group); g->setAlignment(a->getAlign());
      a->replaceAllUsesWith(ConstantExpr::getAddrSpaceCast(g, a->getType())); a->eraseFromParent();
    }
    if (!x->use_empty()) x->replaceAllUsesWith(x->getArgOperand(0)); x->eraseFromParent();
  }
}
/// The passes that find the kind of memory leave volatile reads alone. Those of a constant are told here.
static void read_careful(Module &m, GlobalVariable *from, GlobalVariable *to) {
  const DataLayout &d = m.getDataLayout(); SmallVector<LoadInst *, 8> all;
  for (Function &f : m) for (Instruction &i : instructions(f)) if (auto *l = dyn_cast<LoadInst>(&i)) if (l->isVolatile() && l->getPointerAddressSpace() == Thread) all.push_back(l);
  for (LoadInst *l : all) {
    Value *p = l->getPointerOperand(); unsigned bits = d.getIndexTypeSizeInBits(p->getType()); APInt fixed(bits, 0); MapVector<Value *, APInt> moving; bool known = true;
    while (auto *g = dyn_cast<GEPOperator>(p)) { if (!(known = g->collectOffset(d, bits, moving, fixed))) break; p = g->getPointerOperand(); }
    if (!known || p != from) continue;
    IRBuilder<> b(l); Value *at = b.getInt64(fixed.getZExtValue()); for (auto &x : moving) at = b.CreateAdd(at, b.CreateMul(b.CreateSExtOrTrunc(x.first, b.getInt64Ty()), b.getInt64(x.second.getSExtValue())));
    l->setOperand(LoadInst::getPointerOperandIndex(), b.CreateGEP(b.getInt8Ty(), to, at));
  }
}
static void constants(Module &m) {
  SmallVector<GlobalVariable *, 16> all; for (GlobalVariable &g : m.globals()) if (g.getAddressSpace() == Thread && g.isConstant() && g.hasInitializer() && !g.use_empty() && g.getSection() != "llvm.metadata") all.push_back(&g);
  for (GlobalVariable *g : all) { auto *n = new GlobalVariable(m, g->getValueType(), true, GlobalValue::InternalLinkage, g->getInitializer(), "fixed", nullptr, GlobalValue::NotThreadLocal, Constants); n->setAlignment(g->getAlign()); read_careful(m, g, n); g->replaceAllUsesWith(ConstantExpr::getAddrSpaceCast(n, g->getType())); }
}
/// A pointer read from a buffer leads into a buffer.
static bool loaded(Function &f) {
  SmallVector<LoadInst *, 8> all; for (BasicBlock &b : f) for (Instruction &i : b) if (auto *l = dyn_cast<LoadInst>(&i)) if (l->getType()->isPointerTy() && l->getPointerAddressSpace() != Thread && l->getType()->getPointerAddressSpace() == Thread) all.push_back(l);
  for (LoadInst *l : all) { IRBuilder<> b(l); auto *n = b.CreateAlignedLoad(b.getPtrTy(Device), l->getPointerOperand(), l->getAlign()); l->replaceAllUsesWith(b.CreateAddrSpaceCast(n, l->getType())); l->eraseFromParent(); } return !all.empty();
}

// Vectors of truth values pass through wider ones that Vulkan does not know.
// A choice from a choice takes its elements from the first source.
struct DirectShuffles : PassInfoMixin<DirectShuffles> {
  PreservedAnalyses run(Function &f, FunctionAnalysisManager &) {
    bool changed = false;
    for (Instruction &i : make_early_inc_range(instructions(f))) {
      auto *outer = dyn_cast<ShuffleVectorInst>(&i);
      auto *inner = outer ? dyn_cast<ShuffleVectorInst>(outer->getOperand(0)) : nullptr;
      if (!inner || !isa<UndefValue>(outer->getOperand(1)))
        continue;
      SmallVector<int, 8> mask;
      for (int k : outer->getShuffleMask())
        mask.push_back(k >= 0 && k < int(inner->getShuffleMask().size()) ? inner->getMaskValue(k) : PoisonMaskElem);
      auto *direct = new ShuffleVectorInst(inner->getOperand(0), inner->getOperand(1), mask, "", outer->getIterator());
      outer->replaceAllUsesWith(direct); outer->eraseFromParent(); changed = true;
    }
    return changed ? PreservedAnalyses::none() : PreservedAnalyses::all();
  }
};

/// Constants outside of functions that the compiler would calculate at the start of a program get their value now.
static void calculate(Module &m) {
  if (!m.getNamedGlobal("llvm.global_ctors")) return;
  LoopAnalysisManager lam; FunctionAnalysisManager fam; CGSCCAnalysisManager cam; ModuleAnalysisManager mam; PassBuilder pb; pb.registerModuleAnalyses(mam); pb.registerCGSCCAnalyses(cam); pb.registerFunctionAnalyses(fam); pb.registerLoopAnalyses(lam); pb.crossRegisterProxies(lam, fam, cam, mam);
  ModulePassManager p; p.addPass(AlwaysInlinerPass(false)); p.addPass(createModuleToFunctionPassAdaptor(SROAPass(SROAOptions::ModifyCFG))); p.addPass(GlobalOptPass()); p.run(m, mam);
}

void place(Module &m) {
  calculate(m); notes(m); constants(m); SmallVector<Function *, 8> shells;
  for (StringRef stage : {"air.vertex", "air.fragment", "air.kernel"}) if (NamedMDNode *l = m.getNamedMetadata(stage)) for (MDNode *n : l->operands()) shells.push_back(mdconst::extract<Function>(n->getOperand(0)));
  if (auto *u = m.getNamedGlobal("llvm.used")) u->eraseFromParent(); if (auto *u = m.getNamedGlobal("llvm.compiler.used")) u->eraseFromParent(); if (auto *u = m.getNamedGlobal("llvm.global.annotations")) u->eraseFromParent();
  for (Function &f : m) if (!f.isDeclaration() && !is_contained(shells, &f)) { f.setLinkage(GlobalValue::InternalLinkage); f.setComdat(nullptr); f.removeFnAttr(Attribute::NoInline); f.removeFnAttr(Attribute::OptimizeNone); f.addFnAttr(Attribute::AlwaysInline); }
  LoopAnalysisManager lam; FunctionAnalysisManager fam; CGSCCAnalysisManager cam; ModuleAnalysisManager mam; PassBuilder pb; pb.registerModuleAnalyses(mam); pb.registerCGSCCAnalyses(cam); pb.registerFunctionAnalyses(fam); pb.registerLoopAnalyses(lam); pb.crossRegisterProxies(lam, fam, cam, mam);
  auto calm = [] { FunctionPassManager p; p.addPass(SROAPass(SROAOptions::ModifyCFG)); p.addPass(EarlyCSEPass(false)); p.addPass(DirectShuffles()); p.addPass(InstSimplifyPass()); p.addPass(SimplifyCFGPass()); p.addPass(ADCEPass()); return p; };
  ModulePassManager first; first.addPass(AlwaysInlinerPass(false)); first.addPass(GlobalDCEPass()); FunctionPassManager p = calm();
  p.addPass(createFunctionToLoopPassAdaptor(LoopRotatePass())); p.addPass(createFunctionToLoopPassAdaptor(IndVarSimplifyPass())); p.addPass(LoopUnrollPass(LoopUnrollOptions(2).setPartial(false).setRuntime(false).setPeeling(false))); p.addPass(calm()); p.addPass(InferAddressSpacesPass(Thread));
  first.addPass(createModuleToFunctionPassAdaptor(std::move(p))); first.run(m, mam);
  for (Function *f : shells) if (choose(*f)) { fam.invalidate(*f, PreservedAnalyses::none()); calm().run(*f, fam); }
  for (Function *f : shells) for (int i = 0; i < 4 && loaded(*f); i++) { fam.invalidate(*f, PreservedAnalyses::none()); FunctionPassManager again; again.addPass(InferAddressSpacesPass(Thread)); again.addPass(EarlyCSEPass(false)); again.run(*f, fam); }
  ModulePassManager last; last.addPass(GlobalDCEPass()); last.run(m, mam);
}
}  // namespace msl
