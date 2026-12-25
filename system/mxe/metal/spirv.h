// Writes SPIR-V, the shader code of Vulkan. Types and constants exist once.
#pragma once
#include <cstdint>
#include <map>
#include <string>
#include <string_view>
#include <vector>

namespace spirv {
using Id = uint32_t;
using Words = std::vector<uint32_t>;

enum Op : uint16_t {
  Extension = 10, ExtInstImport = 11, ExtInst = 12, MemoryModel = 14, EntryPoint = 15, ExecutionMode = 16, Capability = 17,
  TypeVoid = 19, TypeBool = 20, TypeInt = 21, TypeFloat = 22, TypeVector = 23, TypeImage = 25, TypeSampler = 26, TypeSampledImage = 27,
  TypeArray = 28, TypeStruct = 30, TypePointer = 32, TypeFunction = 33, ConstantTrue = 41, ConstantFalse = 42, Constant = 43,
  ConstantComposite = 44, ConstantNull = 46, SpecConstant = 50, SpecConstantComposite = 51, Function = 54, FunctionEnd = 56, FunctionCall = 57,
  Variable = 59, Load = 61, Store = 62, AccessChain = 65, Decorate = 71, MemberDecorate = 72, VectorExtractDynamic = 77,
  VectorInsertDynamic = 78, VectorShuffle = 79, CompositeConstruct = 80, CompositeExtract = 81, CompositeInsert = 82, SampledImage = 86,
  ImageSampleImplicitLod = 87, ImageSampleExplicitLod = 88, ImageSampleDrefImplicitLod = 89, ImageSampleDrefExplicitLod = 90,
  ImageFetch = 95, ImageGather = 96, ImageRead = 98, ImageWrite = 99, ImageQuerySizeLod = 103, ImageQuerySize = 104, ImageQueryLevels = 106,
  ImageQuerySamples = 107, ConvertFToU = 109, ConvertFToS = 110, ConvertSToF = 111, ConvertUToF = 112, UConvert = 113, SConvert = 114,
  FConvert = 115, ConvertPtrToU = 117, ConvertUToPtr = 120, Bitcast = 124, FNegate = 127, IAdd = 128, FAdd = 129, ISub = 130, FSub = 131,
  IMul = 132, FMul = 133, UDiv = 134, SDiv = 135, FDiv = 136, UMod = 137, SRem = 138, FRem = 140, Dot = 148, UMulExtended = 151,
  SMulExtended = 152, Any = 154, All = 155, IsNan = 156, IsInf = 157, LogicalEqual = 164, LogicalNotEqual = 165, LogicalOr = 166,
  LogicalAnd = 167, LogicalNot = 168, Select = 169, IEqual = 170, INotEqual = 171, UGreaterThan = 172, SGreaterThan = 173,
  UGreaterThanEqual = 174, SGreaterThanEqual = 175, ULessThan = 176, SLessThan = 177, ULessThanEqual = 178, SLessThanEqual = 179,
  FOrdEqual = 180, FUnordEqual = 181, FOrdNotEqual = 182, FUnordNotEqual = 183, FOrdLessThan = 184, FUnordLessThan = 185,
  FOrdGreaterThan = 186, FUnordGreaterThan = 187, FOrdLessThanEqual = 188, FUnordLessThanEqual = 189, FOrdGreaterThanEqual = 190,
  FUnordGreaterThanEqual = 191, ShiftRightLogical = 194, ShiftRightArithmetic = 195, ShiftLeftLogical = 196, BitwiseOr = 197,
  BitwiseXor = 198, BitwiseAnd = 199, Not = 200, BitFieldInsert = 201, BitFieldSExtract = 202, BitFieldUExtract = 203, BitReverse = 204,
  BitCount = 205, DPdx = 207, DPdy = 208, Fwidth = 209, ControlBarrier = 224, MemoryBarrier = 225, AtomicLoad = 227, AtomicStore = 228,
  AtomicExchange = 229, AtomicCompareExchange = 230, AtomicIAdd = 234, AtomicISub = 235, AtomicSMin = 236, AtomicUMin = 237,
  AtomicSMax = 238, AtomicUMax = 239, AtomicAnd = 240, AtomicOr = 241, AtomicXor = 242, Phi = 245, LoopMerge = 246, SelectionMerge = 247,
  Label = 248, Branch = 249, BranchConditional = 250, Return = 253, DemoteToHelperInvocation = 5380,
};
enum Storage { UniformConstant = 0, Input = 1, Output = 3, Workgroup = 4, Private = 6, InFunction = 7, PushConstant = 9, Address = 5349 };
enum Decoration {
  SpecId = 1, Block = 2, ArrayStride = 6, BuiltIn = 11, NoPerspective = 13, Flat = 14, Centroid = 16, Sample = 17, Location = 30, Index = 32,
  Binding = 33, DescriptorSet = 34, Offset = 35, InputAttachmentIndex = 43,
};

class Module {
public:
  std::vector<uint32_t> capabilities;
  Words names, modes, decorations, globals, code;

  Id fresh() { return next++; }
  static void put(Words &to, Op op, const Words &a) { to.push_back(uint32_t(a.size() + 1) << 16 | op); to.insert(to.end(), a.begin(), a.end()); }
  static Words text(std::string_view s) { Words w(s.size() / 4 + 1); for (size_t i = 0; i < s.size(); i++) w[i / 4] |= uint32_t(uint8_t(s[i])) << i % 4 * 8; return w; }

  /// Something without a value, or with one.
  void stmt(Op op, const Words &a) { put(code, op, a); }
  Id value(Op op, Id type, const Words &a) { Id id = fresh(); Words w{type, id}; w.insert(w.end(), a.begin(), a.end()); put(code, op, w); return id; }
  void decorate(Id id, Decoration d, const Words &a = {}) { Words w{id, d}; w.insert(w.end(), a.begin(), a.end()); put(decorations, Decorate, w); }
  void member(Id id, uint32_t n, Decoration d, const Words &a = {}) { Words w{id, n, d}; w.insert(w.end(), a.begin(), a.end()); put(decorations, MemberDecorate, w); }

  Id type(Op op, const Words &a = {}) {
    Words key{op}; key.insert(key.end(), a.begin(), a.end()); Id &id = known[key];
    if (!id) { id = fresh(); Words w{id}; w.insert(w.end(), a.begin(), a.end()); put(globals, op, w); }
    return id;
  }
  /// A type of its own, for those with decorations.
  Id own(Op op, const Words &a) { Id id = fresh(); Words w{id}; w.insert(w.end(), a.begin(), a.end()); put(globals, op, w); return id; }
  Id constant(Op op, Id of, const Words &a = {}) {
    Words key{op, of}; key.insert(key.end(), a.begin(), a.end()); Id &id = known[key];
    if (!id) { id = fresh(); Words w{of, id}; w.insert(w.end(), a.begin(), a.end()); put(globals, op, w); }
    return id;
  }
  Id variable(Id pointer, Storage s) { Id id = fresh(); put(globals, Variable, {pointer, id, uint32_t(s)}); return id; }
  void capability(uint32_t c) { for (uint32_t k : capabilities) if (k == c) return; capabilities.push_back(c); }

  Words finish(uint32_t stage, Id main, const std::vector<Id> &interface, Id glsl) const {
    Words w{0x07230203, 0x10600, 0, next, 0};
    for (uint32_t c : capabilities) put(w, Capability, {c});
    Words i{glsl}; for (uint32_t t : text("GLSL.std.450")) i.push_back(t); put(w, ExtInstImport, i);
    put(w, MemoryModel, {5348, 1});  // addresses of 64 bits, the rules of GLSL
    Words e{stage, main}; for (uint32_t t : text("main")) e.push_back(t); e.insert(e.end(), interface.begin(), interface.end()); put(w, EntryPoint, e);
    for (const Words *part : {&modes, &decorations, &globals, &code}) w.insert(w.end(), part->begin(), part->end());
    return w;
  }

private:
  Id next = 1;
  std::map<Words, Id> known;
};
}  // namespace spirv
