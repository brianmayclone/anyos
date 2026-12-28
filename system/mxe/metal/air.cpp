#include "air.h"
#include "control.h"
#include "intrinsics.h"
#include "spirv.h"
#include "llvm/ADT/PostOrderIterator.h"
#include "llvm/Bitcode/BitcodeReader.h"
#include "llvm/IR/Constants.h"
#include "llvm/IR/GetElementPtrTypeIterator.h"
#include "llvm/IR/InstIterator.h"
#include "llvm/IR/Instructions.h"
#include "llvm/IR/IntrinsicInst.h"
#include "llvm/IR/LLVMContext.h"
#include "llvm/IR/LegacyPassManager.h"
#include "llvm/IR/Module.h"
#include "llvm/IR/PassManager.h"
#include "llvm/InitializePasses.h"
#include "llvm/Pass.h"
#include "llvm/PassRegistry.h"
#include "llvm/Passes/PassBuilder.h"
#include "llvm/Support/MemoryBuffer.h"
#include "llvm/Transforms/IPO.h"
#include "llvm/Transforms/IPO/AlwaysInliner.h"
#include "llvm/Transforms/Scalar.h"
#include "llvm/Transforms/Scalar/DCE.h"
#include "llvm/Transforms/Scalar/InstSimplifyPass.h"
#include "llvm/Transforms/Scalar/Scalarizer.h"
#include "llvm/Transforms/Utils.h"
#include "llvm/Transforms/Utils/UnifyFunctionExitNodes.h"
#include <map>
#include <optional>
#include <set>
using namespace llvm;
namespace sv = spirv;
using sv::Id;
using sv::Words;

namespace {
enum Stage { Vertex = 0, Fragment = 4, Kernel = 5 };
enum Space { Private = 0, Device = 1, Constants = 2, Group = 3 };
enum Capabilities { InputAttachment = 40, Shader = 1, Float16 = 9, Float64 = 10, Int64 = 11, Int16 = 22, Int8 = 39, ImageQuery = 50, ReadAny = 55, WriteAny = 56, Demote = 5379, Addresses = 5347, Sampled1D = 43, Image1D = 44, SampledBuffer = 46, DrawParameters = 4427, MultiViewport = 57, LayerIndex = 69, ViewportIndex = 70, Geometry = 2, SampleRate = 35, ClipDistance = 32 };

/// The parts of a description in the metadata: a list of names, each perhaps with values.
struct Note {
  const MDNode *node = nullptr;
  int find(StringRef name) const {
    for (unsigned i = 0; node && i < node->getNumOperands(); i++) if (auto *s = dyn_cast_or_null<MDString>(node->getOperand(i)); s && s->getString() == name) return int(i);
    return -1;
  }
  bool has(StringRef name) const { return find(name) >= 0; }
  std::optional<uint64_t> number(unsigned i) const {
    if (!node || i >= node->getNumOperands()) return {}; auto *c = mdconst::dyn_extract_or_null<ConstantInt>(node->getOperand(i)); if (!c) return {}; return c->getZExtValue();
  }
  uint64_t after(StringRef name, unsigned skip = 1, uint64_t otherwise = 0) const { int i = find(name); return i < 0 ? otherwise : number(unsigned(i) + skip).value_or(otherwise); }
  StringRef text(StringRef name) const { int i = find(name); if (i < 0 || unsigned(i) + 1 >= node->getNumOperands()) return {}; auto *s = dyn_cast_or_null<MDString>(node->getOperand(unsigned(i) + 1)); return s ? s->getString() : StringRef(); }
};

struct Picture { unsigned index; StringRef shape; char kind; bool storage, array, depth, many; unsigned dimensions; Id variable, type; };

class Translator {
public:
  Translator(llvm::Module &m, Stage stage, const char *varyings) : m(m), data(m.getDataLayout()), stage(stage), varyings(varyings ? varyings : "") {}
  std::string error, layout;
  std::vector<uint8_t> constants;
  uint32_t group_bytes = 0;

  Words run(llvm::Function &f, const MDNode *description) {
    void_ = s.type(sv::TypeVoid); bool_ = s.type(sv::TypeBool); u32 = integer(32); u64 = integer(64); glsl = s.fresh();
    for (uint32_t c : {Shader, Addresses, Int64, Float16, Int16, Int8}) s.capability(c);
    s.capability(4448); s.capability(4433);  // 8 and 16 bits in memory
    globals_();
    table = push();
    Id main = s.fresh(), procedure = s.type(sv::TypeFunction, {void_});
    s.stmt(sv::Function, {void_, main, 0, procedure}); Id first = s.fresh(); s.stmt(sv::Label, {first});
    // Variables stand at the start of a function, so what follows is written apart.
    Words before; before.swap(s.code);
    Control control; if (!nest(f, control, error)) return {};
    arguments(f, Note{cast<MDNode>(description->getOperand(2))}.node); results = cast<MDNode>(description->getOperand(1));
    if (stage == Kernel) outside();
    body(f, control);
    if (!error.empty()) return {};
    if (scratch) {
      Id words = s.type(sv::TypeArray, {u32, number(std::max(1u, (scratch_bytes + 3) / 4))}); (void)words;
      sv::Module::put(before, sv::Variable, {s.type(sv::TypePointer, {sv::InFunction, words}), scratch, sv::InFunction});
    }
    before.insert(before.end(), s.code.begin(), s.code.end()); s.code.swap(before); s.stmt(sv::FunctionEnd, {});
    if (stage == Kernel) {
      // The size of a group is chosen by the program, by specialization constants 0 to 2.
      sv::Module::put(s.modes, sv::ExecutionMode, {main, 17, 1, 1, 1});
    }
    if (stage == Fragment) { sv::Module::put(s.modes, sv::ExecutionMode, {main, 7}); if (depth) sv::Module::put(s.modes, sv::ExecutionMode, {main, 12}); }
    return s.finish(stage, main, interface, glsl);
  }

private:
  llvm::Module &m;
  const DataLayout &data;
  Stage stage;
  std::string varyings;
  sv::Module s;
  Id void_, bool_, u32, u64, glsl, table, scratch = 0, group = 0, group_size = 0;
  bool depth = false;
  uint32_t scratch_bytes = 0;
  std::vector<Id> interface;
  std::map<const Value *, Id> ids;
  std::map<const Value *, Picture> pictures;
  std::map<const Value *, Id> samplers;
  std::map<const Value *, uint64_t> placed;  // constants and memory of the group
  std::map<const BasicBlock *, Id> labels;
  std::map<unsigned, Id> inputs;
  const MDNode *results = nullptr;

  /// Who takes a value, for messages.
  static std::string users(const Value &v) {
    std::set<std::string> all; for (const User *u : v.users()) { auto *c = dyn_cast<CallInst>(u); auto *f = c ? c->getCalledFunction() : nullptr; auto *o = dyn_cast<Instruction>(u); all.insert(f ? f->getName().str() : o ? o->getOpcodeName() : "a constant"); }
    std::string text; for (auto &x : all) text += (text.empty() ? " " : ", ") + x; return text;
  }
  Id fail(const Twine &what) { if (error.empty()) error = what.str(); return 1; }
  static std::string shown(const Value &v) { std::string t; raw_string_ostream o(t); v.print(o); return t.substr(0, 200); }

  // ---- types
  Id integer(unsigned bits) { return s.type(sv::TypeInt, {bits, 0}); }
  Id real(unsigned bits) { if (bits == 64) s.capability(Float64); return s.type(sv::TypeFloat, {bits}); }
  Id vector(Id of, unsigned n) { return n == 1 ? of : s.type(sv::TypeVector, {of, n}); }
  Id pointer(sv::Storage where, Id to) { return s.type(sv::TypePointer, {uint32_t(where), to}); }
  Id number(uint32_t v) { return s.constant(sv::Constant, u32, {v}); }
  Id wide(uint64_t v) { return s.constant(sv::Constant, u64, {uint32_t(v), uint32_t(v >> 32)}); }
  Id decimal(float v, Id type) {
    if (type == real(16)) return s.constant(sv::Constant, type, {uint32_t(half(v))});
    uint32_t w; memcpy(&w, &v, 4); return s.constant(sv::Constant, type, {w});
  }
  static uint16_t half(float v) { APFloat a(v); bool lost; a.convert(APFloat::IEEEhalf(), APFloat::rmNearestTiesToEven, &lost); return uint16_t(a.bitcastToAPInt().getZExtValue()); }
  /// The same number in every part of a value of type `t`.
  Id every(float v, Type *t) { Id one = decimal(v, type(t->getScalarType())); auto *x = dyn_cast<FixedVectorType>(t); return x ? s.constant(sv::ConstantComposite, type(t), Words(x->getNumElements(), one)) : one; }
  bool offsets(Type *t) const { auto *p = dyn_cast<PointerType>(t->getScalarType()); return p && (p->getAddressSpace() == Private || p->getAddressSpace() == Group); }
  Id type(Type *t) {
    if (t->isVoidTy()) return void_;
    if (t->isHalfTy()) return real(16); if (t->isFloatTy()) return real(32); if (t->isDoubleTy()) return real(64);
    if (t->isPointerTy()) return offsets(t) ? u32 : u64;
    if (t->isIntegerTy()) { unsigned n = t->getIntegerBitWidth(); if (n == 1) return bool_; if (n == 8 || n == 16 || n == 32 || n == 64) return integer(n); }
    if (auto *v = dyn_cast<FixedVectorType>(t); v && v->getNumElements() <= 4) return vector(type(v->getElementType()), v->getNumElements());
    if (auto *x = dyn_cast<StructType>(t)) { Words w; for (Type *e : x->elements()) w.push_back(type(e)); return s.type(sv::TypeStruct, w); }
    if (auto *a = dyn_cast<ArrayType>(t); a && a->getNumElements()) return s.type(sv::TypeArray, {type(a->getElementType()), number(uint32_t(a->getNumElements()))});
    std::string n; raw_string_ostream o(n); t->print(o); return fail("the type " + n);
  }

  // ---- constants
  Id constant(const Constant *c) {
    Type *t = c->getType();
    if (auto *i = dyn_cast<ConstantInt>(c)) {
      unsigned n = t->getIntegerBitWidth(); if (n == 1) return s.constant(i->isZero() ? sv::ConstantFalse : sv::ConstantTrue, bool_);
      return n == 64 ? wide(i->getZExtValue()) : s.constant(sv::Constant, type(t), {uint32_t(i->getZExtValue())});
    }
    if (auto *f = dyn_cast<ConstantFP>(c)) { uint64_t v = f->getValueAPF().bitcastToAPInt().getZExtValue(); return t->isDoubleTy() ? s.constant(sv::Constant, type(t), {uint32_t(v), uint32_t(v >> 32)}) : s.constant(sv::Constant, type(t), {uint32_t(v)}); }
    if (isa<UndefValue>(c) || isa<ConstantAggregateZero>(c) || isa<ConstantPointerNull>(c)) return s.constant(sv::ConstantNull, type(t));
    if (isa<ConstantDataSequential>(c) || isa<ConstantAggregate>(c)) {
      unsigned n = isa<ConstantAggregate>(c) ? c->getNumOperands() : cast<ConstantDataSequential>(c)->getNumElements();
      Words w; for (unsigned i = 0; i < n; i++) w.push_back(constant(c->getAggregateElement(i))); return s.constant(sv::ConstantComposite, type(t), w);
    }
    if (auto *g = dyn_cast<GlobalVariable>(c)) {
      auto at = placed.find(g); if (at == placed.end()) return fail("the variable " + g->getName());
      if (g->getAddressSpace() == Group) return number(uint32_t(at->second));
      return s.value(sv::IAdd, u64, {slot(31), wide(at->second)});
    }
    if (auto *e = dyn_cast<ConstantExpr>(c)) {
      if (e->getOpcode() == Instruction::GetElementPtr) {
        APInt by(data.getIndexTypeSizeInBits(t), 0); if (!cast<GEPOperator>(e)->accumulateConstantOffset(data, by)) return fail("a computed address");
        Id base = constant(cast<Constant>(e->getOperand(0))); return offsets(t) ? s.value(sv::IAdd, u32, {base, number(uint32_t(by.getZExtValue()))}) : s.value(sv::IAdd, u64, {base, wide(by.getZExtValue())});
      }
      if (e->isCast() && type(t) == type(e->getOperand(0)->getType())) return constant(cast<Constant>(e->getOperand(0)));
    }
    return fail("the constant " + shown(*c));
  }
  void bytes(const Constant *c, size_t at) {
    Type *t = c->getType(); if (isa<UndefValue>(c) || c->isNullValue()) return;
    if (auto *i = dyn_cast<ConstantInt>(c)) { uint64_t v = i->getZExtValue(); for (size_t k = 0; k < data.getTypeStoreSize(t); k++) constants[at + k] = uint8_t(v >> 8 * k); return; }
    if (auto *f = dyn_cast<ConstantFP>(c)) { uint64_t v = f->getValueAPF().bitcastToAPInt().getZExtValue(); for (size_t k = 0; k < data.getTypeStoreSize(t); k++) constants[at + k] = uint8_t(v >> 8 * k); return; }
    unsigned n = 0; if (auto *x = dyn_cast<StructType>(t)) n = x->getNumElements(); else if (auto *a = dyn_cast<ArrayType>(t)) n = unsigned(a->getNumElements()); else if (auto *v = dyn_cast<FixedVectorType>(t)) n = v->getNumElements(); else { fail("the data " + shown(*c)); return; }
    for (unsigned i = 0; i < n; i++) if (const Constant *e = c->getAggregateElement(i)) bytes(e, at + part(t, i));
  }
  uint64_t part(Type *t, unsigned i) const {
    if (auto *x = dyn_cast<StructType>(t)) return data.getStructLayout(x)->getElementOffset(i);
    return i * uint64_t(data.getTypeAllocSize(t->isArrayTy() ? t->getArrayElementType() : cast<FixedVectorType>(t)->getElementType()));
  }
  void globals_() {
    for (GlobalVariable &g : m.globals()) {
      Type *t = g.getValueType(); if (g.use_empty() || g.getName().starts_with("llvm.")) continue;
      if (g.getAddressSpace() == Group) { group_bytes = uint32_t(alignTo(group_bytes, std::max<uint64_t>(4, g.getAlign().valueOrOne().value()))); placed[&g] = group_bytes; group_bytes += uint32_t(data.getTypeAllocSize(t)); }
      else if (g.getAddressSpace() == Constants && g.hasInitializer()) { size_t at = alignTo(constants.size(), 16); constants.resize(at + data.getTypeAllocSize(t)); placed[&g] = at; bytes(g.getInitializer(), at); }
    }
    group_bytes = uint32_t(alignTo(group_bytes, 16));
  }

  // ---- memory
  Id push() {
    Id block = s.own(sv::TypeStruct, {u64}); s.decorate(block, sv::Block); s.member(block, 0, sv::Offset, {stage == Fragment ? 8u : 0u});
    Id v = s.variable(pointer(sv::PushConstant, block), sv::PushConstant); interface.push_back(v); return v;
  }
  Id slot(unsigned i) {
    Id at = s.value(sv::AccessChain, pointer(sv::PushConstant, u64), {table, number(0)}), start = s.value(sv::Load, u64, {at});
    return far(u64, s.value(sv::IAdd, u64, {start, wide(i * 8)}), 8);
  }
  Id far(Id t, Id address, uint32_t align) { return s.value(sv::Load, t, {s.value(sv::ConvertUToPtr, pointer(sv::Address, t), {address}), 2, align}); }
  Id word(unsigned space, Id at) {
    if (space == Private && !scratch) scratch = s.fresh();
    if (space == Group && !group) {
      group_size = s.fresh(); sv::Module::put(s.globals, sv::SpecConstant, {u32, group_size, 1}); s.decorate(group_size, sv::SpecId, {3});
      group = s.variable(pointer(sv::Workgroup, s.type(sv::TypeArray, {u32, group_size})), sv::Workgroup); interface.push_back(group);
    }
    return s.value(sv::AccessChain, pointer(space == Group ? sv::Workgroup : sv::InFunction, u32), {space == Group ? group : scratch, s.value(sv::ShiftRightLogical, u32, {at, number(2)})});
  }
  Id move(Id at, uint64_t by, bool near) { return !by ? at : near ? s.value(sv::IAdd, u32, {at, number(uint32_t(by))}) : s.value(sv::IAdd, u64, {at, wide(by)}); }
  Id bits(Id at) { return s.value(sv::ShiftLeftLogical, u32, {s.value(sv::BitwiseAnd, u32, {at, number(3)}), number(3)}); }

  Id load(Type *t, Id at, unsigned space, uint64_t align) {
    bool near = space == Private || space == Group;
    if (t->isStructTy() || t->isArrayTy()) {
      unsigned n = t->isStructTy() ? t->getStructNumElements() : unsigned(t->getArrayNumElements()); Words w;
      for (unsigned i = 0; i < n; i++) { uint64_t p = part(t, i); w.push_back(load(t->isStructTy() ? t->getStructElementType(i) : t->getArrayElementType(), move(at, p, near), space, MinAlign(align, p))); }
      return s.value(sv::CompositeConstruct, type(t), w);
    }
    if (t->isIntegerTy(1)) return s.value(sv::INotEqual, bool_, {load(Type::getInt8Ty(t->getContext()), at, space, 1), s.constant(sv::Constant, integer(8), {0})});
    unsigned one = unsigned(data.getTypeStoreSize(t->getScalarType()));
    if (!near && align >= one) return far(type(t), at, uint32_t(std::min<uint64_t>(align, 16)));
    if (auto *v = dyn_cast<FixedVectorType>(t)) { Words w; for (unsigned i = 0; i < v->getNumElements(); i++) w.push_back(load(v->getElementType(), move(at, i * one, near), space, MinAlign(align, i * one))); return s.value(sv::CompositeConstruct, type(t), w); }
    if (!near) {  // not aligned: byte by byte
      Id whole = integer(one * 8), sum = 0;
      for (unsigned i = 0; i < one; i++) { Id b = s.value(sv::UConvert, whole, {far(integer(8), move(at, i, false), 1)}); if (i) b = s.value(sv::ShiftLeftLogical, whole, {b, number(i * 8)}); sum = i ? s.value(sv::BitwiseOr, whole, {sum, b}) : b; }
      return whole == type(t) ? sum : s.value(sv::Bitcast, type(t), {sum});
    }
    if (one == 8) return s.value(sv::Bitcast, type(t), {s.value(sv::CompositeConstruct, vector(u32, 2), {s.value(sv::Load, u32, {word(space, at)}), s.value(sv::Load, u32, {word(space, move(at, 4, true))})})});
    Id w = s.value(sv::Load, u32, {word(space, at)}); if (one == 4) return type(t) == u32 ? w : s.value(sv::Bitcast, type(t), {w});
    Id small = s.value(sv::UConvert, integer(one * 8), {s.value(sv::ShiftRightLogical, u32, {w, bits(at)})}); return type(t) == integer(one * 8) ? small : s.value(sv::Bitcast, type(t), {small});
  }
  void store(Type *t, Id v, Id at, unsigned space, uint64_t align) {
    bool near = space == Private || space == Group;
    if (t->isStructTy() || t->isArrayTy()) {
      unsigned n = t->isStructTy() ? t->getStructNumElements() : unsigned(t->getArrayNumElements());
      for (unsigned i = 0; i < n; i++) { uint64_t p = part(t, i); Type *e = t->isStructTy() ? t->getStructElementType(i) : t->getArrayElementType(); store(e, s.value(sv::CompositeExtract, type(e), {v, i}), move(at, p, near), space, MinAlign(align, p)); }
      return;
    }
    if (t->isIntegerTy(1)) { Id b = integer(8); store(Type::getInt8Ty(t->getContext()), s.value(sv::Select, b, {v, s.constant(sv::Constant, b, {1}), s.constant(sv::Constant, b, {0})}), at, space, 1); return; }
    unsigned one = unsigned(data.getTypeStoreSize(t->getScalarType()));
    if (!near && align >= one) { s.stmt(sv::Store, {s.value(sv::ConvertUToPtr, pointer(sv::Address, type(t)), {at}), v, 2, uint32_t(std::min<uint64_t>(align, 16))}); return; }
    if (auto *x = dyn_cast<FixedVectorType>(t)) { for (unsigned i = 0; i < x->getNumElements(); i++) store(x->getElementType(), s.value(sv::CompositeExtract, type(x->getElementType()), {v, i}), move(at, i * one, near), space, MinAlign(align, i * one)); return; }
    if (!near) {
      Id whole = integer(one * 8); if (whole != type(t)) v = s.value(sv::Bitcast, whole, {v});
      for (unsigned i = 0; i < one; i++) { Id b = i ? s.value(sv::ShiftRightLogical, whole, {v, number(i * 8)}) : v; s.stmt(sv::Store, {s.value(sv::ConvertUToPtr, pointer(sv::Address, integer(8)), {move(at, i, false)}), s.value(sv::UConvert, integer(8), {b}), 2, 1}); }
      return;
    }
    if (one == 8) { Id both = s.value(sv::Bitcast, vector(u32, 2), {v}); for (unsigned i = 0; i < 2; i++) s.stmt(sv::Store, {word(space, move(at, i * 4, true)), s.value(sv::CompositeExtract, u32, {both, i})}); return; }
    if (one == 4) { s.stmt(sv::Store, {word(space, at), type(t) == u32 ? v : s.value(sv::Bitcast, u32, {v})}); return; }
    Id small = integer(one * 8), w = word(space, at), by = bits(at); if (small != type(t)) v = s.value(sv::Bitcast, small, {v});
    Id rest = s.value(sv::Not, u32, {s.value(sv::ShiftLeftLogical, u32, {number(one == 1 ? 255 : 65535), by})}), own = s.value(sv::ShiftLeftLogical, u32, {s.value(sv::UConvert, u32, {v}), by});
    // Other threads write the bytes beside it at the same time, so only these bits may change. What was there before is
    // not read, as nobody may have written it yet, and such memory has no defined value.
    if (space == Group) { s.value(sv::AtomicAnd, u32, {w, number(2), number(0), rest}); s.value(sv::AtomicOr, u32, {w, number(2), number(0), own}); return; }
    s.stmt(sv::Store, {w, s.value(sv::BitwiseOr, u32, {s.value(sv::BitwiseAnd, u32, {s.value(sv::Load, u32, {w}), rest}), own})});
  }

  // ---- what a function receives
  Id input(unsigned builtin, Id t) {
    Id &v = inputs[builtin]; if (!v) { v = s.variable(pointer(sv::Input, t), sv::Input); s.decorate(v, sv::BuiltIn, {builtin}); if (stage == Fragment && t != bool_ && t != vector(real(32), 4) && t != vector(real(32), 2)) s.decorate(v, sv::Flat); interface.push_back(v); }
    return s.value(sv::Load, t, {v});
  }
  /// Whole numbers without a sign as the type the function expects, perhaps fewer or smaller ones.
  Id fit(Id v, unsigned have, Type *t) {
    auto *x = dyn_cast<FixedVectorType>(t); unsigned n = x ? x->getNumElements() : 1; Id part = vector(u32, n);
    if (n > have) return fail("a position with too many parts");
    if (n == 1 && have > 1) v = s.value(sv::CompositeExtract, u32, {v, 0}); else if (n < have) { Words w{v, v}; for (unsigned i = 0; i < n; i++) w.push_back(i); v = s.value(sv::VectorShuffle, part, w); }
    return type(t) == part ? v : s.value(sv::UConvert, type(t), {v});
  }
  /// Reads or writes a value through a variable that knows only 32 bits.
  Type *plain(Type *t) { Type *e = t->getScalarType(), *w = e->isHalfTy() ? Type::getFloatTy(t->getContext()) : e->isIntegerTy() && !e->isIntegerTy(32) ? Type::getInt32Ty(t->getContext()) : e; auto *x = dyn_cast<FixedVectorType>(t); return x ? FixedVectorType::get(w, x->getNumElements()) : w; }
  Id shrink(Id v, Type *t) { return plain(t) == t ? v : s.value(t->getScalarType()->isHalfTy() ? sv::FConvert : sv::UConvert, type(t), {v}); }
  Id grow(Id v, Type *t, bool sign) { return plain(t) == t ? v : s.value(t->getScalarType()->isHalfTy() ? sv::FConvert : sign ? sv::SConvert : sv::UConvert, type(plain(t)), {v}); }

  static char kind(StringRef name) { return name.starts_with("float") || name.starts_with("half") ? 'f' : name.starts_with("u") ? 'u' : 'i'; }
  unsigned varying(StringRef name) {
    std::string line = " " + name.str() + "\n"; size_t at = varyings.find(line); size_t start = at == std::string::npos ? at : varyings.rfind('\n', at); start = start == std::string::npos ? 0 : start + 1;
    if (at == std::string::npos) return unsigned(fail("the vertex function does not provide " + name)); unsigned n = 0; StringRef(varyings).substr(start + 8, at - start - 8).getAsInteger(10, n); return n;
  }

  void picture(const Argument &a, Note n) {
    StringRef name = n.text("air.arg_type_name"); Picture p{}; p.index = unsigned(n.after("air.location_index")); p.shape = name.take_until([](char c) { return c == '<'; });
    StringRef inner = name.drop_front(std::min(name.size(), p.shape.size() + 1)).take_until([](char c) { return c == ',' || c == '>'; }); p.kind = kind(inner);
    p.depth = p.shape.starts_with("depth"); p.array = p.shape.contains("_array"); p.many = p.shape.contains("_ms"); p.storage = n.has("air.write") || n.has("air.read_write");
    unsigned dim; if (p.shape.contains("1d")) { dim = 0; p.dimensions = 1; } else if (p.shape.contains("2d")) { dim = 1; p.dimensions = 2; } else if (p.shape.contains("3d")) { dim = 2; p.dimensions = 3; } else if (p.shape.contains("cube")) { dim = 3; p.dimensions = 3; } else { fail("a texture of the kind " + name); return; }
    if (dim == 0) s.capability(p.storage ? Image1D : Sampled1D);
    Id part = p.kind == 'f' ? real(32) : s.type(sv::TypeInt, {32, 0});
    p.type = s.type(sv::TypeImage, {part, dim, uint32_t(p.depth), uint32_t(p.array), uint32_t(p.many), p.storage ? 2u : 1u, 0});
    if (p.storage) { s.capability(ReadAny); s.capability(WriteAny); }
    p.variable = s.variable(pointer(sv::UniformConstant, p.type), sv::UniformConstant); s.decorate(p.variable, sv::DescriptorSet, {stage == Fragment}); s.decorate(p.variable, sv::Binding, {p.index > 127 ? p.index - 128 + MXE_TILES : p.index + (p.storage ? MXE_IMAGES : MXE_TEXTURES)}); interface.push_back(p.variable);
    pictures[&a] = p; layout += ((p.index > 127 ? "tile " : "texture ") + Twine(p.index & 127) + " " + p.shape + " " + Twine(p.kind) + (p.storage ? n.has("air.read_write") ? " read_write" : " write" : " sample") + "\n").str();
  }
  Id sampler(uint32_t binding) { Id v = s.variable(pointer(sv::UniformConstant, s.type(sv::TypeSampler)), sv::UniformConstant); s.decorate(v, sv::DescriptorSet, {stage == Fragment}); s.decorate(v, sv::Binding, {binding}); interface.push_back(v); return v; }

  void arguments(llvm::Function &f, const MDNode *list) {
    for (const MDOperand &o : list->operands()) {
      Note n{cast<MDNode>(o)}; auto index = n.number(0); if (!index || *index >= f.arg_size()) { fail("an unknown argument"); return; }
      Argument &a = *f.getArg(unsigned(*index)); Type *t = a.getType(); unsigned place = unsigned(n.after("air.location_index")); auto is = [&](StringRef x) { return n.has(x); }; Id v = 0, u3 = vector(u32, 3);
      if (is("air.texture")) { picture(a, n); continue; }
      if (is("air.sampler")) { samplers[&a] = sampler(place + MXE_SAMPLERS); layout += ("sampler " + Twine(place) + "\n").str(); continue; }
      if (is("air.buffer") || is("air.indirect_buffer")) {
        bool block = n.has("air.imageblock_bytes"); if (place > 30 && !block) { fail("a buffer with the number " + Twine(place)); return; }
        bool near = offsets(t); v = slot(near ? 36 + place : place); if (near) v = s.value(sv::IAdd, u32, {s.value(sv::UConvert, u32, {v}), number(group_bytes)}); layout += ((block ? "block " : near ? "group " : "buffer ") + Twine(block ? unsigned(n.after("air.imageblock_bytes")) : place) + "\n").str();
      } else if (is("air.vertex_input") || is("air.fragment_input")) {
        bool vertex = is("air.vertex_input"); Type *p = plain(t); Id x = s.variable(pointer(sv::Input, type(p)), sv::Input); interface.push_back(x);
        StringRef name; if (!vertex) name = n.text("air.fragment_input"); unsigned at = vertex ? place : varying(name); s.decorate(x, sv::Location, {at});
        if (!vertex) { if (is("air.flat") || !p->getScalarType()->isFloatingPointTy()) s.decorate(x, sv::Flat); else if (is("air.no_perspective")) s.decorate(x, sv::NoPerspective); if (is("air.centroid")) s.decorate(x, sv::Centroid); if (is("air.sample")) { s.capability(SampleRate); s.decorate(x, sv::Sample); } }
        else { auto *w = dyn_cast<FixedVectorType>(t); layout += ("attribute " + Twine(at) + " " + Twine(kind(n.text("air.arg_type_name"))) + " " + Twine(w ? w->getNumElements() : 1) + "\n").str(); }
        v = shrink(s.value(sv::Load, type(p), {x}), t);
      }
      else if (is("air.render_target")) {
        // The colour that the picture has at this place so far.
        unsigned at = unsigned(n.after("air.render_target")); char k = kind(n.text("air.arg_type_name")); Type *p = plain(t); auto *w = dyn_cast<FixedVectorType>(p); Id part = type(p->getScalarType()); if (at > 7) { fail("a target with the number " + Twine(at)); return; }
        s.capability(InputAttachment); Id image = s.type(sv::TypeImage, {part, 6, 0, 0, 0, 2, 0}), x = s.variable(pointer(sv::UniformConstant, image), sv::UniformConstant); s.decorate(x, sv::DescriptorSet, {1}); s.decorate(x, sv::Binding, {at + MXE_TARGETS}); s.decorate(x, sv::InputAttachmentIndex, {at}); interface.push_back(x);
        Id all = s.value(sv::ImageRead, vector(part, 4), {s.value(sv::Load, image, {x}), s.constant(sv::ConstantNull, vector(u32, 2))}); if (!w) all = s.value(sv::CompositeExtract, part, {all, 0}); else if (w->getNumElements() < 4) { Words pick{all, all}; for (unsigned i = 0; i < w->getNumElements(); i++) pick.push_back(i); all = s.value(sv::VectorShuffle, type(p), pick); }
        v = shrink(all, t); layout += ("fetch " + Twine(at) + " " + Twine(k) + "\n").str();
      }
      else if (is("air.position")) v = input(15, vector(real(32), 4));
      else if (is("air.point_coord")) v = input(16, vector(real(32), 2));
      else if (is("air.front_facing")) v = input(17, bool_);
      else if (is("air.sample_id")) { s.capability(SampleRate); v = fit(input(18, u32), 1, t); }
      else if (is("air.primitive_id")) { s.capability(Geometry); v = fit(input(7, u32), 1, t); }
      else if (is("air.vertex_id")) v = fit(input(42, u32), 1, t);
      else if (is("air.instance_id")) v = fit(input(43, u32), 1, t);
      else if (is("air.base_vertex")) { s.capability(DrawParameters); v = fit(input(4424, u32), 1, t); }
      else if (is("air.base_instance")) { s.capability(DrawParameters); v = fit(input(4425, u32), 1, t); }
      else if (is("air.thread_position_in_grid")) v = fit(input(28, u3), 3, t);
      else if (is("air.thread_position_in_threadgroup") || is("air.pixel_position_in_tile")) v = fit(input(27, u3), 3, t);
      else if (is("air.threadgroup_position_in_grid")) v = fit(input(26, u3), 3, t);
      else if (is("air.thread_index_in_threadgroup")) v = fit(input(29, u32), 1, t);
      else if (is("air.imageblock_size") || is("air.pixels_per_tile")) { Id both = s.value(sv::CompositeExtract, u32, {s.value(sv::Bitcast, vector(u32, 2), {slot(35)}), 1}); v = fit(s.value(sv::CompositeConstruct, vector(u32, 2), {s.value(sv::BitwiseAnd, u32, {both, number(65535)}), s.value(sv::BitwiseAnd, u32, {s.value(sv::ShiftRightLogical, u32, {both, number(16)}), number(32767)})}), 2, t); }
      else if (is("air.imageblock_targets")) v = fit(s.value(sv::ShiftRightLogical, u32, {s.value(sv::CompositeExtract, u32, {s.value(sv::Bitcast, vector(u32, 2), {slot(35)}), 1}), number(31)}), 1, t);
      else if (is("air.threads_per_threadgroup") || is("air.dispatch_threads_per_threadgroup")) v = fit(threads(), 3, t);
      else if (is("air.threads_per_grid")) {
        // Indirect dispatches leave grid[] at UINT32_MAX. Their argument
        // buffer may be written by a preceding kernel, so derive the size
        // from the actual Vulkan dispatch. Keep partial direct grids exact.
        Id requested = grid();
        Id indirect = s.value(sv::IEqual, bool_, {s.value(sv::CompositeExtract, u32, {requested, 0}), number(UINT32_MAX)});
        Id launched = s.value(sv::IMul, u3, {input(24, u3), threads()});
        v = fit(s.value(sv::Select, u3, {indirect, launched, requested}), 3, t);
      }
      else if (is("air.threadgroups_per_grid")) v = fit(input(24, u3), 3, t);
      else { auto *what = dyn_cast_or_null<MDString>(n.node->getOperand(1)); fail("the argument " + (what ? what->getString() : "?")); return; }
      ids[&a] = v;
    }
  }
  Id size_ = 0;
  Id threads() {
    if (!size_) {
      Words w; for (uint32_t i = 0; i < 3; i++) { Id c = s.fresh(); sv::Module::put(s.globals, sv::SpecConstant, {u32, c, 1}); s.decorate(c, sv::SpecId, {i}); w.push_back(c); }
      size_ = s.fresh(); Words all{vector(u32, 3), size_}; all.insert(all.end(), w.begin(), w.end()); sv::Module::put(s.globals, sv::SpecConstantComposite, all); s.decorate(size_, sv::BuiltIn, {25});
    }
    return size_;
  }
  Id grid() { Words w; for (unsigned i = 0; i < 2; i++) { Id p = s.value(sv::Bitcast, vector(u32, 2), {slot(34 + i)}); w.push_back(s.value(sv::CompositeExtract, u32, {p, 0})); if (!i) w.push_back(s.value(sv::CompositeExtract, u32, {p, 1})); } return s.value(sv::CompositeConstruct, vector(u32, 3), w); }
  Id end = 0;
  /// Vulkan starts whole groups only. Threads beyond the grid of the program do nothing.
  void outside() {
    threads(); Id b3 = vector(bool_, 3), in = s.value(sv::All, bool_, {s.value(sv::ULessThan, b3, {input(28, vector(u32, 3)), grid()})}), go = s.fresh(); end = s.fresh();
    s.stmt(sv::SelectionMerge, {end, 0}); s.stmt(sv::BranchConditional, {in, go, end}); s.stmt(sv::Label, {go});
  }

  // ---- what it returns
  void results_(Value *v) {
    if (!v || !results->getNumOperands()) return; Type *t = v->getType(); auto *many = dyn_cast<StructType>(t); Id whole = id(v); unsigned next = 0;
    for (unsigned i = 0; i < results->getNumOperands(); i++) {
      Note n{cast<MDNode>(results->getOperand(i))}; Type *e = many ? many->getElementType(i) : t; Id x = many ? s.value(sv::CompositeExtract, type(e), {whole, i}) : whole; Type *p = plain(e); Id builtin = 0; bool sign = kind(n.text("air.arg_type_name")) == 'i';
      if (n.has("air.position")) builtin = 1; else if (n.has("air.point_size")) builtin = 2; else if (n.has("air.depth")) { builtin = 23; depth = true; }
      else if (n.has("air.render_target_array_index")) { s.capability(LayerIndex); builtin = 10; } else if (n.has("air.viewport_array_index")) { s.capability(ViewportIndex); builtin = 11; }
      x = grow(x, e, sign); Id o;
      if (builtin) { o = s.variable(pointer(sv::Output, type(p)), sv::Output); s.decorate(o, sv::BuiltIn, {builtin == 23 ? 22u : builtin == 1 ? 0u : builtin == 2 ? 1u : builtin == 10 ? 9u : 10u}); }
      else if (n.has("air.vertex_output")) { o = s.variable(pointer(sv::Output, type(p)), sv::Output); s.decorate(o, sv::Location, {next}); layout += ("varying " + Twine(next++) + " " + n.text("air.vertex_output") + "\n").str(); }
      else if (n.has("air.render_target")) { o = s.variable(pointer(sv::Output, type(p)), sv::Output); unsigned at = unsigned(n.after("air.render_target")), dual = unsigned(n.after("air.render_target", 2)); s.decorate(o, sv::Location, {at}); if (dual) s.decorate(o, sv::Index, {dual}); layout += ("target " + Twine(at) + " " + Twine(kind(n.text("air.arg_type_name"))) + (dual ? " second" : "") + "\n").str(); }
      else { auto *what = dyn_cast_or_null<MDString>(n.node->getOperand(0)); fail("the result " + (what ? what->getString() : "?")); return; }
      interface.push_back(o); s.stmt(sv::Store, {o, x});
    }
  }

  // ---- the code
  Id id(const Value *v) {
    if (auto *c = dyn_cast<Constant>(v)) return constant(c); auto at = ids.find(v); if (at != ids.end()) return at->second;
    if (isa<Instruction>(v)) return ids[v] = s.fresh();  // from a block that comes later
    return fail("the value " + shown(*v));
  }
  Id label(const BasicBlock *b) { Id &l = labels[b]; if (!l) l = s.fresh(); return l; }
  /// Gives an instruction its number, which others may have used already.
  void set(const Instruction &i, sv::Op op, const Words &a) { Id v = id(&i); Words w{type(i.getType()), v}; w.insert(w.end(), a.begin(), a.end()); s.stmt(op, w); }
  void same(const Instruction &i, Id v) { auto at = ids.find(&i); if (at == ids.end()) ids[&i] = v; else s.stmt(op_copy, {type(i.getType()), at->second, v}); }
  static constexpr sv::Op op_copy = sv::Op(83);

  void body(llvm::Function &f, const Control &control) {
    ReversePostOrderTraversal<llvm::Function *> order(&f); bool first = true;
    for (BasicBlock *b : order) {
      if (first) s.stmt(sv::Branch, {label(b)}); first = false;
      s.stmt(sv::Label, {label(b)});
      for (Instruction &i : *b) { if (i.isTerminator()) break; one(i); if (!error.empty()) return; }
      Instruction *t = b->getTerminator(); auto meet = control.merge.find(b);
      if (auto *r = dyn_cast<ReturnInst>(t)) { results_(r->getReturnValue()); if (end) { s.stmt(sv::Branch, {end}); s.stmt(sv::Label, {end}); } s.stmt(sv::Return, {}); continue; }
      auto *br = dyn_cast<BranchInst>(t); if (!br) { fail("the instruction " + shown(*t)); return; }
      Id decide = br->isConditional() ? id(br->getCondition()) : 0;
      if (auto n = control.next.find(b); n != control.next.end()) s.stmt(sv::LoopMerge, {label(meet->second), label(n->second), 0}); else if (meet != control.merge.end()) s.stmt(sv::SelectionMerge, {label(meet->second), 0});
      if (decide) s.stmt(sv::BranchConditional, {decide, label(br->getSuccessor(0)), label(br->getSuccessor(1))}); else s.stmt(sv::Branch, {label(br->getSuccessor(0))});
    }
  }

  Id step(User &g, Id at, bool near) {
    // A constant part is added once at the end.
    uint64_t fixed = 0; Id whole = near ? u32 : u64;
    for (gep_type_iterator p = gep_type_begin(g), e = gep_type_end(g); p != e; ++p) {
      Value *v = p.getOperand(); if (StructType *x = p.getStructTypeOrNull()) { fixed += data.getStructLayout(x)->getElementOffset(unsigned(cast<ConstantInt>(v)->getZExtValue())); continue; }
      uint64_t size = p.getSequentialElementStride(data); if (auto *c = dyn_cast<ConstantInt>(v)) { fixed += uint64_t(c->getSExtValue()) * size; continue; }
      Id n = id(v); if (type(v->getType()) != whole) n = s.value(sv::SConvert, whole, {n}); if (size != 1) n = s.value(sv::IMul, whole, {n, near ? number(uint32_t(size)) : wide(size)}); at = s.value(sv::IAdd, whole, {at, n});
    }
    return move(at, fixed, near);
  }

  void one(Instruction &i) {
    auto a = [&](unsigned n) { return id(i.getOperand(n)); }; Type *t = i.getType(), *from = i.getNumOperands() ? i.getOperand(0)->getType() : nullptr; bool logic = t->isIntOrIntVectorTy(1);
    switch (i.getOpcode()) {
    case Instruction::Add: return set(i, sv::IAdd, {a(0), a(1)}); case Instruction::Sub: return set(i, sv::ISub, {a(0), a(1)}); case Instruction::Mul: return set(i, sv::IMul, {a(0), a(1)});
    case Instruction::FAdd: return set(i, sv::FAdd, {a(0), a(1)}); case Instruction::FSub: return set(i, sv::FSub, {a(0), a(1)}); case Instruction::FMul: return set(i, sv::FMul, {a(0), a(1)});
    case Instruction::FDiv: return set(i, sv::FDiv, {a(0), a(1)}); case Instruction::FRem: return set(i, sv::FRem, {a(0), a(1)}); case Instruction::FNeg: return set(i, sv::FNegate, {a(0)});
    case Instruction::UDiv: return set(i, sv::UDiv, {a(0), a(1)}); case Instruction::SDiv: return set(i, sv::SDiv, {a(0), a(1)}); case Instruction::URem: return set(i, sv::UMod, {a(0), a(1)}); case Instruction::SRem: return set(i, sv::SRem, {a(0), a(1)});
    case Instruction::Shl: return set(i, sv::ShiftLeftLogical, {a(0), a(1)}); case Instruction::LShr: return set(i, sv::ShiftRightLogical, {a(0), a(1)}); case Instruction::AShr: return set(i, sv::ShiftRightArithmetic, {a(0), a(1)});
    case Instruction::And: return set(i, logic ? sv::LogicalAnd : sv::BitwiseAnd, {a(0), a(1)}); case Instruction::Or: return set(i, logic ? sv::LogicalOr : sv::BitwiseOr, {a(0), a(1)}); case Instruction::Xor: return set(i, logic ? sv::LogicalNotEqual : sv::BitwiseXor, {a(0), a(1)});
    case Instruction::ICmp: return compare(cast<ICmpInst>(i)); case Instruction::FCmp: return compare(cast<FCmpInst>(i));
    case Instruction::Select: if (t->isPointerTy() && !ids.count(i.getOperand(1)) && !isa<Constant>(i.getOperand(1))) { fail("a texture that is chosen while the function runs"); return; } return set(i, sv::Select, {a(0), a(1), a(2)});
    case Instruction::PHI: { Words w; auto &p = cast<PHINode>(i); for (unsigned k = 0; k < p.getNumIncomingValues(); k++) { Value *v = p.getIncomingValue(k); if (isa<GlobalValue>(v) || isa<ConstantExpr>(v)) { fail("an address that depends on the way"); return; } w.push_back(id(v)); w.push_back(label(p.getIncomingBlock(k))); } return set(i, sv::Phi, w); }
    case Instruction::ZExt: case Instruction::UIToFP: case Instruction::SExt: case Instruction::SIToFP: {
      bool sign = i.getOpcode() == Instruction::SExt || i.getOpcode() == Instruction::SIToFP, whole = i.getOpcode() == Instruction::ZExt || i.getOpcode() == Instruction::SExt;
      if (from->isIntOrIntVectorTy(1)) { Constant *yes = whole ? sign ? Constant::getAllOnesValue(t) : ConstantInt::get(t, 1) : ConstantFP::get(t, sign ? -1 : 1); return set(i, sv::Select, {a(0), constant(yes), constant(Constant::getNullValue(t))}); }
      return set(i, whole ? sign ? sv::SConvert : sv::UConvert : sign ? sv::ConvertSToF : sv::ConvertUToF, {a(0)});
    }
    case Instruction::Trunc: if (logic) { Constant *n = ConstantInt::get(from, 1); return set(i, sv::INotEqual, {s.value(sv::BitwiseAnd, type(from), {a(0), constant(n)}), constant(Constant::getNullValue(from))}); } return set(i, sv::UConvert, {a(0)});
    case Instruction::FPTrunc: case Instruction::FPExt: return set(i, sv::FConvert, {a(0)});
    case Instruction::FPToUI: case Instruction::FPToSI:
      if (logic) return set(i, sv::FUnordNotEqual, {a(0), constant(Constant::getNullValue(from))});  // No conversion goes to a truth value.
      return same(i, whole(t, from, i.getOpcode() == Instruction::FPToSI, a(0)));
    case Instruction::AddrSpaceCast: if (pictures.count(i.getOperand(0)->stripPointerCasts())) return;
      // Atomic functions look for the address before the cast.
      if (all_of(i.users(), [](const User *u) { auto *c = dyn_cast<CallInst>(u); return c && c->getCalledFunction() && c->getCalledFunction()->getName().starts_with("air.atomic."); })) return;
      if (type(t) != type(from)) { fail("a pointer to memory " + Twine(from->getPointerAddressSpace()) + " as one to memory " + Twine(t->getPointerAddressSpace()) + " for" + users(i)); return; } return same(i, a(0));
    case Instruction::PtrToInt: if (samplers.count(i.getOperand(0)->stripPointerCasts())) return; [[fallthrough]];
    case Instruction::IntToPtr: if (type(t) == type(from)) return same(i, a(0)); return set(i, sv::UConvert, {a(0)});
    case Instruction::BitCast: if (type(t) == type(from)) return same(i, a(0)); if (from->isIntOrIntVectorTy(1) || logic) { fail("bits of truth values"); return; } return set(i, sv::Bitcast, {a(0)});
    case Instruction::Freeze: return same(i, a(0));
    case Instruction::ExtractElement: if (auto *c = dyn_cast<ConstantInt>(i.getOperand(1))) return set(i, sv::CompositeExtract, {a(0), uint32_t(c->getZExtValue())}); return set(i, sv::VectorExtractDynamic, {a(0), a(1)});
    case Instruction::InsertElement: if (auto *c = dyn_cast<ConstantInt>(i.getOperand(2))) return set(i, sv::CompositeInsert, {a(1), a(0), uint32_t(c->getZExtValue())}); return set(i, sv::VectorInsertDynamic, {a(0), a(1), a(2)});
    case Instruction::ShuffleVector: { Words w{a(0), a(1)}; for (int k : cast<ShuffleVectorInst>(i).getShuffleMask()) w.push_back(uint32_t(std::max(k, 0))); return set(i, sv::VectorShuffle, w); }
    case Instruction::ExtractValue: { Words w{a(0)}; for (unsigned k : cast<ExtractValueInst>(i).indices()) w.push_back(k); return set(i, sv::CompositeExtract, w); }
    case Instruction::InsertValue: { Words w{a(1), a(0)}; for (unsigned k : cast<InsertValueInst>(i).indices()) w.push_back(k); return set(i, sv::CompositeInsert, w); }
    case Instruction::Alloca: { auto &x = cast<AllocaInst>(i); if (!x.isStaticAlloca()) { fail("memory of changing size"); return; } scratch_bytes = uint32_t(alignTo(scratch_bytes, std::max<uint64_t>(4, x.getAlign().value()))); same(i, number(scratch_bytes)); scratch_bytes += uint32_t(x.getAllocationSize(data)->getFixedValue()); return; }
    case Instruction::GetElementPtr: return same(i, step(i, a(0), offsets(t)));
    case Instruction::Load: { auto &l = cast<LoadInst>(i); return same(i, load(t, id(l.getPointerOperand()), l.getPointerAddressSpace(), l.getAlign().value())); }
    case Instruction::Store: { auto &x = cast<StoreInst>(i); return store(x.getValueOperand()->getType(), id(x.getValueOperand()), id(x.getPointerOperand()), x.getPointerAddressSpace(), x.getAlign().value()); }
    case Instruction::Call: return call(cast<CallInst>(i));
    default: fail("the instruction " + shown(i));
    }
  }
  void compare(CmpInst &i) {
    Words w{id(i.getOperand(0)), id(i.getOperand(1))}; bool truth = i.getOperand(0)->getType()->isIntOrIntVectorTy(1); Type *f = i.getOperand(0)->getType();
    switch (i.getPredicate()) {
    case CmpInst::ICMP_EQ: return set(i, truth ? sv::LogicalEqual : sv::IEqual, w); case CmpInst::ICMP_NE: return set(i, truth ? sv::LogicalNotEqual : sv::INotEqual, w);
    case CmpInst::ICMP_UGT: return set(i, sv::UGreaterThan, w); case CmpInst::ICMP_UGE: return set(i, sv::UGreaterThanEqual, w); case CmpInst::ICMP_ULT: return set(i, sv::ULessThan, w); case CmpInst::ICMP_ULE: return set(i, sv::ULessThanEqual, w);
    case CmpInst::ICMP_SGT: return set(i, sv::SGreaterThan, w); case CmpInst::ICMP_SGE: return set(i, sv::SGreaterThanEqual, w); case CmpInst::ICMP_SLT: return set(i, sv::SLessThan, w); case CmpInst::ICMP_SLE: return set(i, sv::SLessThanEqual, w);
    case CmpInst::FCMP_OEQ: return set(i, sv::FOrdEqual, w); case CmpInst::FCMP_UEQ: return set(i, sv::FUnordEqual, w); case CmpInst::FCMP_ONE: return set(i, sv::FOrdNotEqual, w); case CmpInst::FCMP_UNE: return set(i, sv::FUnordNotEqual, w);
    case CmpInst::FCMP_OLT: return set(i, sv::FOrdLessThan, w); case CmpInst::FCMP_ULT: return set(i, sv::FUnordLessThan, w); case CmpInst::FCMP_OGT: return set(i, sv::FOrdGreaterThan, w); case CmpInst::FCMP_UGT: return set(i, sv::FUnordGreaterThan, w);
    case CmpInst::FCMP_OLE: return set(i, sv::FOrdLessThanEqual, w); case CmpInst::FCMP_ULE: return set(i, sv::FUnordLessThanEqual, w); case CmpInst::FCMP_OGE: return set(i, sv::FOrdGreaterThanEqual, w); case CmpInst::FCMP_UGE: return set(i, sv::FUnordGreaterThanEqual, w);
    case CmpInst::FCMP_ORD: case CmpInst::FCMP_UNO: { Id b = type(i.getType()), n = s.value(sv::LogicalOr, b, {s.value(sv::IsNan, b, {w[0]}), s.value(sv::IsNan, b, {w[1]})}); (void)f; return i.getPredicate() == CmpInst::FCMP_UNO ? same(i, n) : set(i, sv::LogicalNot, {n}); }
    default: fail("the comparison " + shown(i));
    }
  }

  // ---- functions of Metal
  // A number beyond the range of the integer becomes the nearest one, as on Apple's processors, and NaN becomes 0.
  // Vulkan leaves both open, and small integers would keep the lower bits only: 256 would be 0.
  Id whole(Type *t, Type *from, bool sign, Id v) {
    const unsigned bits = t->getScalarSizeInBits(); if (bits < 64) {
      const APInt least = sign ? APInt::getSignedMinValue(bits) : APInt::getZero(bits), most = sign ? APInt::getSignedMaxValue(bits) : APInt::getMaxValue(bits);
      auto real = [&](const APInt &n) { APFloat x(from->getScalarType()->getFltSemantics()); x.convertFromAPInt(n, sign, APFloat::rmTowardZero); return constant(ConstantFP::get(from, x)); };
      if (sign) v = s.value(sv::Select, type(from), {s.value(sv::IsNan, type(from->getWithNewType(Type::getInt1Ty(from->getContext()))), {v}), constant(Constant::getNullValue(from)), v});
      v = math(81, type(from), {v, real(least), real(most)});
    }
    return s.value(sign ? sv::ConvertFToS : sv::ConvertFToU, type(t), {v});
  }
  Id math(uint32_t which, Id t, const Words &a) { Words w{glsl, which}; w.insert(w.end(), a.begin(), a.end()); return s.value(sv::ExtInst, t, w); }

  void call(CallInst &i) {
    llvm::Function *f = i.getCalledFunction(); if (!f) { fail("a call through a pointer"); return; } StringRef name = f->getName(); Type *t = i.getType();
    auto a = [&](unsigned n) { return id(i.getArgOperand(n)); };
    if (auto *x = dyn_cast<IntrinsicInst>(&i)) {
      switch (x->getIntrinsicID()) {
      case Intrinsic::lifetime_start: case Intrinsic::lifetime_end: case Intrinsic::assume: case Intrinsic::experimental_noalias_scope_decl: case Intrinsic::dbg_declare: case Intrinsic::dbg_value: return;
      case Intrinsic::memcpy: case Intrinsic::memmove: {
        auto &c = cast<MemTransferInst>(i); auto *n = dyn_cast<ConstantInt>(c.getLength()); if (!n) { fail("a copy of changing size"); return; }
        LLVMContext &x = i.getContext(); uint64_t size = n->getZExtValue(), at = 0; unsigned to = c.getDestAddressSpace(), from = c.getSourceAddressSpace(); uint64_t al = std::min(c.getDestAlign().valueOrOne().value(), c.getSourceAlign().valueOrOne().value()); Id d = a(0), v = a(1); std::vector<std::tuple<Type *, uint64_t, Id>> all;
        while (at < size) { uint64_t left = size - at; Type *w = al >= 4 && left >= 4 ? Type::getInt32Ty(x) : Type::getInt8Ty(x); all.push_back({w, at, load(w, move(v, at, offsets(c.getRawSource()->getType())), from, al)}); at += data.getTypeStoreSize(w); }
        for (auto &[w, p, value] : all) store(w, value, move(d, p, offsets(c.getRawDest()->getType())), to, al); return;
      }
      case Intrinsic::memset: {
        auto &c = cast<MemSetInst>(i); auto *n = dyn_cast<ConstantInt>(c.getLength()), *v = dyn_cast<ConstantInt>(c.getValue()); if (!n || !v) { fail("filling with a changing size"); return; } uint64_t al = c.getDestAlign().valueOrOne().value(); Id d = a(0); uint32_t one = uint32_t(v->getZExtValue());
        for (uint64_t at = 0; at < n->getZExtValue();) { bool four = al >= 4 && n->getZExtValue() - at >= 4; Type *w = four ? Type::getInt32Ty(i.getContext()) : Type::getInt8Ty(i.getContext()); store(w, constant(ConstantInt::get(w, four ? one * 0x01010101u : one)), move(d, at, offsets(c.getRawDest()->getType())), c.getDestAddressSpace(), al); at += four ? 4 : 1; } return;
      }
      case Intrinsic::umin: return same(i, math(38, type(t), {a(0), a(1)})); case Intrinsic::smin: return same(i, math(39, type(t), {a(0), a(1)})); case Intrinsic::umax: return same(i, math(41, type(t), {a(0), a(1)})); case Intrinsic::smax: return same(i, math(42, type(t), {a(0), a(1)}));
      case Intrinsic::abs: return same(i, math(5, type(t), {a(0)})); case Intrinsic::ctpop: return set(i, sv::BitCount, {a(0)}); case Intrinsic::bitreverse: return set(i, sv::BitReverse, {a(0)});
      case Intrinsic::fabs: return same(i, math(4, type(t), {a(0)})); case Intrinsic::minnum: return same(i, math(79, type(t), {a(0), a(1)})); case Intrinsic::maxnum: return same(i, math(80, type(t), {a(0), a(1)}));
      default: break;
      }
      switch (x->getIntrinsicID()) {
#define GLSL(name, n) case Intrinsic::name: { Words w; for (Value *v : i.args()) w.push_back(id(v)); return same(i, math(n, type(t), w)); }
      GLSL(minimum, 79) GLSL(maximum, 80) GLSL(floor, 8) GLSL(ceil, 9) GLSL(trunc, 3) GLSL(rint, 2) GLSL(nearbyint, 2) GLSL(roundeven, 2) GLSL(round, 1) GLSL(sqrt, 31) GLSL(sin, 13) GLSL(cos, 14) GLSL(pow, 26) GLSL(exp, 27) GLSL(log, 28) GLSL(exp2, 29) GLSL(log2, 30) GLSL(fma, 50) GLSL(fmuladd, 50)
#undef GLSL
      default: fail("the function " + name); return;
      }
    }
    SmallVector<StringRef, 12> parts; name.split(parts, '.'); if (parts.size() < 2 || parts[0] != "air") { fail("the function " + name); return; }
    StringRef what = parts[1]; if (!what.consume_front("fast_")) what.consume_front("precise_"); bool sign = parts.size() > 2 && parts[2] == "s"; Id y = t->isVoidTy() ? void_ : type(t);
    static const std::map<StringRef, uint32_t> same_name = {{"floor", 8}, {"ceil", 9}, {"trunc", 3}, {"rint", 2}, {"round", 1}, {"fabs", 4}, {"fract", 10}, {"sign", 6}, {"sin", 13}, {"cos", 14}, {"tan", 15}, {"asin", 16}, {"acos", 17}, {"atan", 18}, {"sinh", 19}, {"cosh", 20}, {"tanh", 21}, {"asinh", 22}, {"acosh", 23}, {"atanh", 24}, {"atan2", 25}, {"pow", 26}, {"powr", 26}, {"exp", 27}, {"log", 28}, {"exp2", 29}, {"log2", 30}, {"sqrt", 31}, {"rsqrt", 32}, {"fmin", 79}, {"fmax", 80}, {"clamp", 81}, {"mix", 46}, {"step", 48}, {"smoothstep", 49}, {"fma", 50}, {"length", 66}, {"distance", 67}, {"cross", 68}, {"normalize", 69}, {"reflect", 71}, {"refract", 72}, {"faceforward", 70}};
    bool number_ = parts.size() > 2 && (parts[2] == "s" || parts[2] == "u"); auto g = same_name.find(what);
    if (g != same_name.end() && !number_) { Words w; for (Value *v : i.args()) w.push_back(id(v)); return same(i, math(g->second, y, w)); }
    if (what == "saturate") return same(i, math(81, y, {a(0), every(0, t), every(1, t)}));
    if (what == "dot") return i.getArgOperand(0)->getType()->isVectorTy() ? set(i, sv::Dot, {a(0), a(1)}) : set(i, sv::FMul, {a(0), a(1)});
    if (what == "exp10") return same(i, math(29, y, {s.value(sv::FMul, y, {a(0), every(3.321928095f, t)})})); if (what == "log10") return set(i, sv::FMul, {math(30, y, {a(0)}), every(0.301029996f, t)});
    if (what == "sinpi" || what == "cospi" || what == "tanpi") return same(i, math(what == "sinpi" ? 13 : what == "cospi" ? 14 : 15, y, {s.value(sv::FMul, y, {a(0), every(3.14159265f, t)})}));
    if (what == "fmod") return set(i, sv::FRem, {a(0), a(1)});
    if (what == "length_squared") { Id v = a(0); return set(i, sv::Dot, {v, v}); }
    if (what == "isnan") return set(i, sv::IsNan, {a(0)}); if (what == "isinf") return set(i, sv::IsInf, {a(0)}); if (what == "any") return set(i, sv::Any, {a(0)}); if (what == "all") return set(i, sv::All, {a(0)});
    if (number_) {
      if (what == "min") return same(i, math(sign ? 39 : 38, y, {a(0), a(1)})); if (what == "max") return same(i, math(sign ? 42 : 41, y, {a(0), a(1)})); if (what == "clamp") return same(i, math(sign ? 45 : 44, y, {a(0), a(1), a(2)})); if (what == "abs") return same(i, math(5, y, {a(0)}));
      if (what == "extract_bits") return set(i, sign ? sv::BitFieldSExtract : sv::BitFieldUExtract, {a(0), a(1), a(2)});
      if (what == "mul_hi") { Id pair = s.type(sv::TypeStruct, {y, y}); return set(i, sv::CompositeExtract, {s.value(sign ? sv::SMulExtended : sv::UMulExtended, pair, {a(0), a(1)}), 1}); }
    }
    if (what == "popcount") return set(i, sv::BitCount, {a(0)}); if (what == "reverse_bits") return set(i, sv::BitReverse, {a(0)}); if (what == "insert_bits") return set(i, sv::BitFieldInsert, {a(0), a(1), a(2), a(3)});
    if (what == "convert" && parts.size() >= 6) {
      Type *o = i.getArgOperand(0)->getType(); bool to_real = parts[2] == "f", of_real = parts[4] == "f", minus = parts[4] == "s"; if (type(o) == y) return same(i, a(0));
      if (o->isIntOrIntVectorTy(1)) { Constant *yes = to_real ? ConstantFP::get(t, 1) : ConstantInt::get(t, 1); return set(i, sv::Select, {a(0), constant(yes), constant(Constant::getNullValue(t))}); }
      if (t->isIntOrIntVectorTy(1)) return set(i, of_real ? sv::FUnordNotEqual : sv::INotEqual, {a(0), constant(Constant::getNullValue(o))});
      if (!to_real && of_real) return same(i, whole(t, o, parts[2] == "s", a(0)));
      return set(i, to_real ? of_real ? sv::FConvert : minus ? sv::ConvertSToF : sv::ConvertUToF : minus ? sv::SConvert : sv::UConvert, {a(0)});
    }
    if (what == "dfdx" || what == "dfdy" || what == "fwidth") {
      // Vulkan has these for 32 bits only.
      Type *p = plain(t); Id v = grow(a(0), t, false), r = s.value(what == "dfdx" ? sv::DPdx : what == "dfdy" ? sv::DPdy : sv::Fwidth, type(p), {v}); return same(i, shrink(r, t));
    }
    if (what == "discard_fragment") { s.capability(Demote); return s.stmt(sv::DemoteToHelperInvocation, {}); }
    if (what == "wg" && parts.size() > 2 && parts[2] == "barrier") { s.stmt(sv::ControlBarrier, {number(2), number(2), number(0x8 | 0x40 | 0x100 | 0x800)}); return; }
    if (what == "atomic") return atomic(i, parts);
    if (what.starts_with("is_null_texture")) { const Picture *p = find(i.getArgOperand(0)); if (!p) return; return set(i, sv::IEqual, {s.value(sv::BitwiseAnd, u64, {slot(32 + p->index / 64), wide(1ull << p->index % 64)}), wide(0)}); }
    if (what.contains("_texture_") || what.contains("_depth_")) return texture(i, what);
    fail("the function " + name);
  }

  void atomic(CallInst &i, ArrayRef<StringRef> parts) {
    // air.atomic.global.add.u.i32(address, value, order, scope, volatile)
    if (parts.size() < 5) { fail("an atomic function"); return; } StringRef what = parts[3]; bool sign = parts[4] == "s"; Value *p = i.getArgOperand(0)->stripPointerCasts(); unsigned space = p->getType()->getPointerAddressSpace(); auto a = [&](unsigned n) { return id(i.getArgOperand(n)); };
    Type *t = what == "store" ? i.getArgOperand(1)->getType() : i.getType(); if (!t->isIntegerTy(32) && what != "load" && what != "store" && what != "xchg" && what != "cmpxchg") { fail("the function " + i.getCalledFunction()->getName()); return; }
    Id at = space == Group ? word(Group, id(p)) : s.value(sv::ConvertUToPtr, pointer(sv::Address, u32), {id(p)}), scope = number(space == Group ? 2 : 1), order = number(0);
    auto raw = [&](Id v) { return type(t) == u32 ? v : s.value(sv::Bitcast, u32, {v}); }; auto back = [&](Id v) { return type(t) == u32 ? v : s.value(sv::Bitcast, type(t), {v}); };
    if (what == "load") return same(i, back(s.value(sv::AtomicLoad, u32, {at, scope, order}))); if (what == "store") { s.stmt(sv::AtomicStore, {at, scope, order, raw(a(1))}); return; }
    if (what == "xchg") return same(i, back(s.value(sv::AtomicExchange, u32, {at, scope, order, raw(a(1))})));
    if (what == "cmpxchg") { if (i.getArgOperand(1)->getType()->isPointerTy()) { fail("the function " + i.getCalledFunction()->getName()); return; } return same(i, back(s.value(sv::AtomicCompareExchange, u32, {at, scope, order, order, raw(a(2)), raw(a(1))}))); }
    sv::Op op = what == "add" ? sv::AtomicIAdd : what == "sub" ? sv::AtomicISub : what == "min" ? sign ? sv::AtomicSMin : sv::AtomicUMin : what == "max" ? sign ? sv::AtomicSMax : sv::AtomicUMax : what == "and" ? sv::AtomicAnd : what == "or" ? sv::AtomicOr : what == "xor" ? sv::AtomicXor : sv::Op(0);
    if (!op) { fail("the function " + i.getCalledFunction()->getName()); return; } return same(i, s.value(op, u32, {at, scope, order, a(1)}));
  }

  const Picture *find(Value *v) { v = v->stripPointerCasts(); auto p = pictures.find(v); if (p == pictures.end()) { fail("a texture that is not an argument"); return nullptr; } return &p->second; }
  /// A constant sampler is a number, in a variable or as it is.
  static const ConstantInt *fixed(const Value *v) { auto *g = dyn_cast<GlobalVariable>(v); return dyn_cast_or_null<ConstantInt>(g && g->hasInitializer() ? g->getInitializer() : v); }
  Id sampler(Value *v) {
    if (auto *n = dyn_cast<PtrToIntOperator>(v)) v = n->getOperand(0); v = v->stripPointerCasts(); auto p = samplers.find(v); if (p != samplers.end()) return p->second; auto *c = fixed(v);
    if (!c) return fail("a sampler that is not an argument"); unsigned n = 0; for (auto &x : samplers) n += fixed(x.first) != nullptr; layout += ("fixed " + Twine(n) + " " + Twine(c->getZExtValue()) + "\n").str(); return samplers[v] = sampler(n + MXE_FIXED_SAMPLERS);
  }
  Id real_vector(Id v, Type *t) { return grow(v, t, false); }

  void texture(CallInst &i, StringRef what) {
    // air.sample_texture_2d(texture, sampler, position, [layer], has offset, offset, explicit level, bias or level, least level, access)
    // air.read_texture_2d(texture, position, [layer], level, access), the same with _ms and a sample in place of the level, air.write_texture_2d(texture, position, [layer], color, level, access)
    const Picture *p = find(i.getArgOperand(0)); if (!p) return; Type *t = i.getType(); auto a = [&](unsigned n) { return id(i.getArgOperand(n)); }; Id f32 = real(32), part = p->kind == 'f' ? f32 : u32, four = vector(part, 4);
    bool cube = p->shape.contains("cube");
    bool cubeSample = what == "sample_texture_cube" && !p->array && !p->storage && p->kind == 'f' && i.arg_size() == 7;
    if (p->depth || (cube && !cubeSample) || (p->many && !what.starts_with("read_texture") && !what.starts_with("get_"))) { fail("the function " + i.getCalledFunction()->getName()); return; }
    unsigned d = p->dimensions; Id image = s.value(sv::Load, p->type, {p->variable});
    auto result = [&](Id color) {
      auto *x = dyn_cast<StructType>(t); Type *v = x ? x->getElementType(0) : t; Type *e = v->getScalarType(); Id c = color;
      if (type(v) != four) c = s.value(e->isFloatingPointTy() ? sv::FConvert : sv::UConvert, type(v), {c}); if (!x) return same(i, c);
      Words w{c}; for (unsigned k = 1; k < x->getNumElements(); k++) w.push_back(constant(Constant::getNullValue(x->getElementType(k)))); same(i, s.value(sv::CompositeConstruct, type(t), w));
    };
    auto whole = [&](unsigned at) { Value *v = i.getArgOperand(at); Id c = id(v), w = vector(u32, d); if (type(v->getType()) != w) c = s.value(sv::UConvert, w, {c}); if (!p->array) return c; Id l = id(i.getArgOperand(at + 1)); if (type(i.getArgOperand(at + 1)->getType()) != u32) l = s.value(sv::UConvert, u32, {l}); return s.value(sv::CompositeConstruct, vector(u32, d + 1), {c, l}); };
    if (what.starts_with("sample_texture")) {
      Id c = real_vector(a(2), i.getArgOperand(2)->getType()); unsigned n = 3; if (p->array) { Id l = s.value(sv::ConvertUToF, f32, {a(n++)}); c = s.value(sv::CompositeConstruct, vector(f32, d + 1), {c, l}); }
      // A cube direction has no texel offset arguments. Its explicit LOD flag follows float3.
      unsigned flag = cube ? n : n + 2;
      if (i.arg_size() < flag + 4) { fail("the function " + i.getCalledFunction()->getName()); return; }
      auto *shift = cube ? nullptr : dyn_cast<Constant>(i.getArgOperand(n + 1));
      auto *level = dyn_cast<ConstantInt>(i.getArgOperand(flag));
      if ((!cube && !shift) || !level) { fail("an offset or level flag that is not constant"); return; }
      Id both = s.value(sv::SampledImage, s.type(sv::TypeSampledImage, {p->type}), {image, s.value(sv::Load, s.type(sv::TypeSampler), {sampler(i.getArgOperand(1))})});
      bool given = !level->isNullValue(), moved = shift && !shift->isNullValue();
      Value *by = i.getArgOperand(flag + 1); uint32_t mask = moved ? 8 : 0; Words more;
      if (given || stage != Fragment) { mask |= 2; more.push_back(given ? id(by) : decimal(0, f32)); } else if (auto *b = dyn_cast<Constant>(by); !b || !b->isNullValue()) { mask |= 1; more.push_back(id(by)); }
      if (moved) more.push_back(constant(shift)); Words w{both, c}; if (mask) { w.push_back(mask); w.insert(w.end(), more.begin(), more.end()); }
      return result(s.value(mask & 2 ? sv::ImageSampleExplicitLod : sv::ImageSampleImplicitLod, four, w));
    }
    // A compatible storage view can have reversed red and blue channels.
    // Sampled views and raw transfers always use the requested pixel order.
    auto storageColor = [&](Id color) {
      if (p->kind != 'f' || p->index >= 128) return color;
      Id mask = slot(offsetof(MXEArguments, reverseStorage) / 8 + p->index / 64);
      Id bit = s.value(sv::BitwiseAnd, u64, {mask, wide(1ull << (p->index % 64))});
      Id reverse = s.value(sv::INotEqual, bool_, {bit, wide(0)});
      Id swapped = s.value(sv::VectorShuffle, four, {color, color, 2, 1, 0, 3});
      return s.value(sv::Select, four, {reverse, swapped, color});
    };
    if (what.starts_with("read_texture")) { Id c = whole(1); if (p->storage) return result(storageColor(s.value(sv::ImageRead, four, {image, c}))); Value *l = i.getArgOperand(p->array ? 3 : 2); Id level = id(l); if (type(l->getType()) != u32) level = s.value(sv::UConvert, u32, {level}); return result(s.value(sv::ImageFetch, four, {image, c, p->many ? 64u : 2u, level})); }
    if (what.starts_with("write_texture")) { Id c = whole(1); Value *v = i.getArgOperand(p->array ? 3 : 2); Id color = id(v); if (type(v->getType()) != four) color = s.value(p->kind == 'f' ? sv::FConvert : p->kind == 'i' ? sv::SConvert : sv::UConvert, four, {color}); s.stmt(sv::ImageWrite, {image, c, storageColor(color)}); return; }
    int side = what.starts_with("get_width") ? 0 : what.starts_with("get_height") ? 1 : what.starts_with("get_depth") ? 2 : what.starts_with("get_array_size") ? int(d) : -1;
    if (side >= 0) { s.capability(ImageQuery); Id v = vector(u32, d + p->array), sizes = p->storage || p->many ? s.value(sv::ImageQuerySize, v, {image}) : s.value(sv::ImageQuerySizeLod, v, {image, i.arg_size() > 1 ? a(1) : number(0)}); return d + p->array == 1 ? same(i, sizes) : set(i, sv::CompositeExtract, {sizes, uint32_t(side)}); }
    if (what.starts_with("get_num_samples")) { s.capability(ImageQuery); return set(i, sv::ImageQuerySamples, {image}); }
    if (what.starts_with("get_num_mip")) { s.capability(ImageQuery); return set(i, sv::ImageQueryLevels, {image}); }
    fail("the function " + i.getCalledFunction()->getName());
  }
};

char *copy(const std::string &t) { return strdup(t.c_str()); }
}  // namespace

/// Vulkan has vectors of up to four parts. Longer ones come from values that are read in smaller pieces.
static void split_long_vectors(llvm::Function &f) {
  auto wide = [](const Type *t) { auto *v = dyn_cast<FixedVectorType>(t); return v && v->getNumElements() > 4; };
  bool any = false; for (Instruction &i : instructions(f)) any |= wide(i.getType()) || any_of(i.operands(), [&](const Use &u) { return wide(u->getType()); });
  if (!any) return;
  FunctionAnalysisManager fam; PassBuilder().registerFunctionAnalyses(fam);
  ScalarizerPassOptions o; o.ScalarizeVariableInsertExtract = true; o.ScalarizeLoadStore = true;
  FunctionPassManager p; p.addPass(ScalarizerPass(o)); p.addPass(InstSimplifyPass()); p.addPass(DCEPass()); p.run(f, fam);
}

/// With MXE_DEBUG: where the addresses come from that a function reads and writes, if some of them lead nowhere.
static void addresses(llvm::Function &f) {
  std::map<std::string, unsigned> all; bool wrong = false;
  for (Instruction &i : instructions(f)) {
    Value *p = getLoadStorePointerOperand(&i); if (!p) continue; std::string what = isa<LoadInst>(i) ? "read from" : "write to"; SmallPtrSet<Value *, 16> seen; SmallVector<Value *, 8> open{p}; std::set<std::string> roots;
    while (!open.empty()) {
      Value *v = open.pop_back_val(); if (!seen.insert(v).second) continue;
      if (auto *g = dyn_cast<GEPOperator>(v)) open.push_back(g->getPointerOperand()); else if (auto *n = dyn_cast<PHINode>(v)) append_range(open, n->incoming_values()); else if (auto *s = dyn_cast<SelectInst>(v)) { open.push_back(s->getTrueValue()); open.push_back(s->getFalseValue()); }
      else if (auto *o = dyn_cast<Operator>(v); o && (o->getOpcode() == Instruction::AddrSpaceCast || o->getOpcode() == Instruction::BitCast)) open.push_back(o->getOperand(0));
      else if (auto *a = dyn_cast<Argument>(v)) roots.insert("argument " + std::to_string(a->getArgNo())); else if (isa<ConstantPointerNull>(v)) roots.insert("null"), wrong = true; else if (isa<UndefValue>(v)) roots.insert("undefined"), wrong = true;
      else if (auto *l = dyn_cast<LoadInst>(v)) roots.insert("an address in memory " + std::to_string(l->getPointerAddressSpace())), wrong = true; else if (isa<GlobalValue>(v)) roots.insert("a constant"); else if (isa<AllocaInst>(v)) roots.insert("a variable"); else if (auto *x = dyn_cast<Instruction>(v)) roots.insert(x->getOpcodeName()), wrong = true;
    }
    for (const std::string &r : roots) what += " " + r + ","; all[what]++;
  }
  if (!wrong) return; fprintf(stderr, "MXE: addresses in the Metal function %s:", f.getName().str().c_str()); for (auto &x : all) fprintf(stderr, " %u x %s", x.second, x.first.c_str()); fprintf(stderr, "\n");
}

/// Pointers to any kind of memory. After inlining, most of them turn out to lead to one kind.
static void name_memory(llvm::Module &m, llvm::Function &f) {
  std::set<unsigned> open;
  for (Instruction &i : instructions(f)) if (auto *c = dyn_cast<AddrSpaceCastInst>(&i)) if (c->getDestAddressSpace() > Group || c->getDestAddressSpace() == Private) open.insert(c->getDestAddressSpace());
  for (unsigned space : open) { legacy::PassManager passes; passes.add(createInferAddressSpacesPass(space)); passes.add(createDeadCodeEliminationPass()); passes.run(m); }
  // That pass leaves out addresses which only go to a function. There the step goes first, then the change of the kind.
  SmallVector<AddrSpaceCastInst *, 8> casts; for (Instruction &i : instructions(f)) if (auto *c = dyn_cast<AddrSpaceCastInst>(&i)) casts.push_back(c);
  while (!casts.empty()) {
    AddrSpaceCastInst *c = casts.pop_back_val();
    for (User *u : make_early_inc_range(c->users())) if (auto *g = dyn_cast<GetElementPtrInst>(u); g && g->getPointerOperand() == c && !g->getType()->isVectorTy() && !c->getType()->isVectorTy()) {
      SmallVector<Value *, 4> steps(g->indices()); auto *n = GetElementPtrInst::Create(g->getSourceElementType(), c->getOperand(0), steps, "", g->getIterator()); n->setIsInBounds(g->isInBounds());
      auto *after = new AddrSpaceCastInst(n, g->getType(), "", g->getIterator()); g->replaceAllUsesWith(after); g->eraseFromParent(); casts.push_back(after);
    }
    if (c->use_empty()) c->eraseFromParent();
  }
}

extern "C" void mxe_air_translate(const void *bitcode, size_t bytes, const char *function, const char *varyings, MXEShader *out) {
  memset(out, 0, sizeof *out); LLVMContext context; context.setDiagnosticHandlerCallBack([](const DiagnosticInfo *, void *) {});
  auto read = parseBitcodeFile(MemoryBufferRef(StringRef(static_cast<const char *>(bitcode), bytes), "function"), context);
  if (!read) { out->error = copy("the code cannot be read: " + toString(read.takeError())); return; }
  llvm::Module &m = **read; llvm::Function *f = nullptr; const MDNode *description = nullptr; Stage stage = Kernel;
  for (auto [name, s] : {std::pair{"air.vertex", Vertex}, {"air.fragment", Fragment}, {"air.kernel", Kernel}}) if (NamedMDNode *list = m.getNamedMetadata(name)) for (MDNode *n : list->operands()) {
    auto *g = n->getNumOperands() >= 3 ? mdconst::dyn_extract_or_null<llvm::Function>(n->getOperand(0)) : nullptr; if (g && !g->isDeclaration() && (!*function || g->getName() == function)) { f = g; description = n; stage = s; }
  }
  if (!f) { out->error = copy(std::string("there is no function ") + function); return; }
  for (llvm::Function &g : m) if (&g != f && !g.isDeclaration()) { g.setLinkage(GlobalValue::InternalLinkage); g.removeFnAttr(Attribute::NoInline); g.removeFnAttr(Attribute::OptimizeNone); g.addFnAttr(Attribute::AlwaysInline); }
  f->removeFnAttr(Attribute::OptimizeNone);
  static bool ready = [] { PassRegistry &r = *PassRegistry::getPassRegistry(); initializeCore(r); initializeAnalysis(r); initializeTransformUtils(r); initializeScalarOpts(r); return true; }(); (void)ready;
  {
    legacy::PassManager passes; passes.add(createAlwaysInlinerLegacyPass()); passes.add(createSROAPass()); passes.add(createEarlyCSEPass()); passes.add(createDeadCodeEliminationPass()); passes.add(createLowerSwitchPass()); passes.run(m);
    name_memory(m, *f); write_out(*f); split_long_vectors(*f);
  }
  // One place to return from. What can never be reached returns as well.
  SmallVector<UnreachableInst *, 4> nowhere; for (BasicBlock &b : *f) if (auto *u = dyn_cast<UnreachableInst>(b.getTerminator())) nowhere.push_back(u);
  for (UnreachableInst *u : nowhere) { Type *r = f->getReturnType(); ReturnInst::Create(context, r->isVoidTy() ? nullptr : Constant::getNullValue(r), u->getIterator()); u->eraseFromParent(); }
  FunctionAnalysisManager none; UnifyFunctionExitNodesPass().run(*f, none);
  {
    legacy::PassManager passes; passes.add(createFixIrreduciblePass()); passes.add(createLoopSimplifyPass()); passes.add(createUnifyLoopExitsPass()); passes.add(createStructurizeCFGPass()); passes.add(createDeadCodeEliminationPass()); passes.run(m);
  }
  if (getenv("MXE_DEBUG")) addresses(*f);
  Translator t(m, stage, varyings); Words w = t.run(*f, description);
  if (!t.error.empty()) { out->error = copy(t.error); return; }
  out->words = static_cast<uint32_t *>(malloc(w.size() * 4)); memcpy(out->words, w.data(), w.size() * 4); out->count = w.size(); out->constant_bytes = t.constants.size(); out->constants = static_cast<uint8_t *>(malloc(t.constants.size() + 1)); if (!t.constants.empty()) memcpy(out->constants, t.constants.data(), t.constants.size()); out->group_memory = t.group_bytes; out->layout = copy(t.layout);
}
extern "C" void mxe_air_free(MXEShader *s) { free(s->words); free(s->constants); free(s->layout); free(s->error); memset(s, 0, sizeof *s); }
