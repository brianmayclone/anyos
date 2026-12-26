#include "intrinsics.h"
#include "llvm/IR/IRBuilder.h"
#include "llvm/IR/InstIterator.h"
#include "llvm/IR/IntrinsicInst.h"
#include "llvm/IR/Module.h"
using namespace llvm;

namespace {
struct Writer {
  IRBuilder<> b;
  explicit Writer(Instruction *at) : b(at) {}

  Value *number(Type *t, uint64_t n) { return ConstantInt::get(t, n); }
  Value *lowest(Type *t) { return ConstantInt::get(t, APInt::getSignedMinValue(t->getScalarSizeInBits())); }
  Value *highest(Type *t) { return ConstantInt::get(t, APInt::getSignedMaxValue(t->getScalarSizeInBits())); }
  /// The same number of parts with another width.
  Type *wide(Type *t, unsigned bits) { return t->getWithNewBitWidth(bits); }

  /// Vulkan counts and turns bits in words of 32 only.
  Value *ones(Value *v) {
    Type *t = v->getType(), *w = wide(t, 32); unsigned bits = t->getScalarSizeInBits();
    if (bits <= 32) return b.CreateZExtOrTrunc(b.CreateUnaryIntrinsic(Intrinsic::ctpop, b.CreateZExt(v, w)), t);
    Value *low = b.CreateUnaryIntrinsic(Intrinsic::ctpop, b.CreateTrunc(v, w)), *high = b.CreateUnaryIntrinsic(Intrinsic::ctpop, b.CreateTrunc(b.CreateLShr(v, number(t, 32)), w)); return b.CreateZExt(b.CreateAdd(low, high), t);
  }
  Value *turned(Value *v) {
    Type *t = v->getType(), *w = wide(t, 32); unsigned bits = t->getScalarSizeInBits();
    if (bits <= 32) { Value *r = b.CreateUnaryIntrinsic(Intrinsic::bitreverse, b.CreateZExt(v, w)); return b.CreateTrunc(bits < 32 ? b.CreateLShr(r, number(w, 32 - bits)) : r, t); }
    Value *low = b.CreateUnaryIntrinsic(Intrinsic::bitreverse, b.CreateTrunc(v, w)), *high = b.CreateUnaryIntrinsic(Intrinsic::bitreverse, b.CreateTrunc(b.CreateLShr(v, number(t, 32)), w)); return b.CreateOr(b.CreateShl(b.CreateZExt(low, t), number(t, 32)), b.CreateZExt(high, t));
  }
  Value *leading(Value *v) { Type *t = v->getType(); unsigned bits = t->getScalarSizeInBits(); for (unsigned n = 1; n < bits; n *= 2) v = b.CreateOr(v, b.CreateLShr(v, number(t, n))); return b.CreateSub(number(t, bits), ones(v)); }
  Value *trailing(Value *v) { Type *t = v->getType(); return ones(b.CreateAnd(b.CreateNot(v), b.CreateSub(v, number(t, 1)))); }
  Value *bytes(Value *v) { Type *t = v->getType(), *w = t; unsigned bits = t->getScalarSizeInBits(); Value *r = Constant::getNullValue(w); for (unsigned n = 0; n < bits; n += 8) r = b.CreateOr(r, b.CreateShl(b.CreateAnd(b.CreateLShr(v, number(t, n)), number(t, 255)), number(t, bits - 8 - n))); return r; }

  /// Two numbers in a row, moved to the left or to the right. A shift by the whole width has no meaning, so it is done in two steps.
  Value *funnel(Value *high, Value *low, Value *by, bool left) {
    Type *t = high->getType(); unsigned bits = t->getScalarSizeInBits(); Value *n = b.CreateAnd(by, number(t, bits - 1)), *rest = b.CreateXor(n, number(t, bits - 1)), *one = number(t, 1);
    return left ? b.CreateOr(b.CreateShl(high, n), b.CreateLShr(b.CreateLShr(low, one), rest)) : b.CreateOr(b.CreateLShr(low, n), b.CreateShl(b.CreateShl(high, one), rest));
  }

  /// Whether a sum, difference or product does not fit.
  Value *widened(bool sign, Value *v) { Type *w = wide(v->getType(), 32); return sign ? b.CreateSExt(v, w) : b.CreateZExt(v, w); }
  /// What a product of up to 32 bits has beyond its type. All other ways to ask for that, such as "x * y / x != y" and a
  /// product of 64 bits, crash the compiler in the driver of NVIDIA (595.112).
  Value *upper(bool sign, Value *x, Value *y) {
    Type *t = x->getType(), *w = wide(t, 32); auto *v = dyn_cast<FixedVectorType>(t); std::string name = std::string("air.mul_hi.") + (sign ? "s." : "u.") + (v ? "v" + std::to_string(v->getNumElements()) : "") + "i32";
    return b.CreateCall(b.GetInsertBlock()->getModule()->getOrInsertFunction(name, FunctionType::get(w, {w, w}, false)), {b.CreateShl(widened(sign, x), 32 - t->getScalarSizeInBits()), widened(sign, y)});
  }
  Value *over(Instruction::BinaryOps what, bool sign, Value *x, Value *y, Value *r) {
    Type *t = x->getType(); Value *zero = Constant::getNullValue(t);
    if (what == Instruction::Add) return sign ? b.CreateICmpSLT(b.CreateAnd(b.CreateXor(x, r), b.CreateXor(y, r)), zero) : b.CreateICmpULT(r, x);
    if (what == Instruction::Sub) return sign ? b.CreateICmpSLT(b.CreateAnd(b.CreateXor(x, y), b.CreateXor(x, r)), zero) : b.CreateICmpULT(x, y);
    unsigned bits = t->getScalarSizeInBits(); if (bits > 32) return nullptr; Value *h = upper(sign, x, y);
    return b.CreateICmpNE(h, sign ? b.CreateAShr(widened(true, r), 31) : Constant::getNullValue(h->getType()));
  }
  Value *limited(Instruction::BinaryOps what, bool sign, Value *x, Value *y) {
    Type *t = x->getType(); Value *r = b.CreateBinOp(what, x, y), *o = over(what, sign, x, y, r);
    Value *limit = sign ? b.CreateSelect(b.CreateICmpSLT(x, Constant::getNullValue(t)), lowest(t), highest(t)) : what == Instruction::Add ? Constant::getAllOnesValue(t) : Constant::getNullValue(t); return b.CreateSelect(o, limit, r);
  }
  Value *whole(Value *v, Type *t, bool sign) {
    Type *f = v->getType(); unsigned bits = t->getScalarSizeInBits(); APInt least = sign ? APInt::getSignedMinValue(bits) : APInt::getZero(bits), most = sign ? APInt::getSignedMaxValue(bits) : APInt::getMaxValue(bits);
    auto real = [&](const APInt &n) { APFloat x(f->getScalarType()->getFltSemantics()); x.convertFromAPInt(n, sign, APFloat::rmTowardZero); return ConstantFP::get(f, x); };
    Value *r = sign ? b.CreateFPToSI(v, t) : b.CreateFPToUI(v, t); r = b.CreateSelect(b.CreateFCmpOLT(v, real(least)), ConstantInt::get(t, least), r); r = b.CreateSelect(b.CreateFCmpOGT(v, real(most)), ConstantInt::get(t, most), r);
    return b.CreateSelect(b.CreateFCmpUNO(v, v), Constant::getNullValue(t), r);
  }
  Value *kind(Value *v, unsigned mask) {
    Type *f = v->getType(), *t = wide(f->getWithNewType(b.getInt32Ty()), f->getScalarSizeInBits()); const fltSemantics &s = f->getScalarType()->getFltSemantics(); Value *all = b.CreateBitCast(v, t), *size = b.CreateAnd(all, highest(t)), *minus = b.CreateICmpSLT(all, Constant::getNullValue(t));
    Value *endless = ConstantInt::get(t, APFloat::getInf(s).bitcastToAPInt()), *least = ConstantInt::get(t, APFloat::getSmallestNormalized(s).bitcastToAPInt()), *quiet = ConstantInt::get(t, APFloat::getQNaN(s).bitcastToAPInt()), *zero = Constant::getNullValue(t), *r = Constant::getNullValue(minus->getType());
    auto add = [&](unsigned bit, Value *is) { if (mask & bit) r = b.CreateOr(r, is); };
    add(fcQNan, b.CreateICmpUGE(size, quiet)); add(fcSNan, b.CreateAnd(b.CreateICmpUGT(size, endless), b.CreateICmpULT(size, quiet)));
    for (bool below : {false, true}) {
      auto side = [&](Value *is) { return b.CreateAnd(is, below ? minus : b.CreateNot(minus)); };
      add(below ? fcNegInf : fcPosInf, side(b.CreateICmpEQ(size, endless))); add(below ? fcNegZero : fcPosZero, side(b.CreateICmpEQ(size, zero)));
      add(below ? fcNegSubnormal : fcPosSubnormal, side(b.CreateAnd(b.CreateICmpNE(size, zero), b.CreateICmpULT(size, least)))); add(below ? fcNegNormal : fcPosNormal, side(b.CreateAnd(b.CreateICmpUGE(size, least), b.CreateICmpULT(size, endless))));
    }
    return r;
  }
  template <class Join> Value *reduce(Value *v, Value *r, Join join) { for (unsigned n = 0; n < cast<FixedVectorType>(v->getType())->getNumElements(); n++) { Value *x = b.CreateExtractElement(v, n); r = r ? join(r, x) : x; } return r; }

  Value *written(IntrinsicInst &i) {
    Type *t = i.getType(); auto a = [&](unsigned n) { return i.getArgOperand(n); }; Value *r;
    auto pair = [&](Instruction::BinaryOps what, bool sign) -> Value * { Value *v = b.CreateBinOp(what, a(0), a(1)), *o = over(what, sign, a(0), a(1), v); return o ? b.CreateInsertValue(b.CreateInsertValue(PoisonValue::get(t), v, 0), o, 1) : nullptr; };
    auto whole_ones = [&](Instruction::BinaryOps what) { return reduce(a(0), nullptr, [&](Value *x, Value *y) { return b.CreateBinOp(what, x, y); }); };
    auto chosen = [&](Intrinsic::ID what) { return reduce(a(0), nullptr, [&](Value *x, Value *y) { return b.CreateBinaryIntrinsic(what, x, y); }); };
    switch (i.getIntrinsicID()) {
    case Intrinsic::copysign: { Type *n = t->getWithNewType(b.getIntNTy(t->getScalarSizeInBits())); return b.CreateBitCast(b.CreateOr(b.CreateAnd(b.CreateBitCast(a(0), n), highest(n)), b.CreateAnd(b.CreateBitCast(a(1), n), lowest(n))), t); }
    case Intrinsic::ctlz: return leading(a(0)); case Intrinsic::cttz: return trailing(a(0)); case Intrinsic::bswap: return bytes(a(0));
    case Intrinsic::ctpop: return t->getScalarSizeInBits() == 32 ? nullptr : ones(a(0)); case Intrinsic::bitreverse: return t->getScalarSizeInBits() == 32 ? nullptr : turned(a(0));
    case Intrinsic::fshl: return funnel(a(0), a(1), a(2), true); case Intrinsic::fshr: return funnel(a(0), a(1), a(2), false);
    case Intrinsic::uadd_sat: return limited(Instruction::Add, false, a(0), a(1)); case Intrinsic::sadd_sat: return limited(Instruction::Add, true, a(0), a(1));
    case Intrinsic::usub_sat: return limited(Instruction::Sub, false, a(0), a(1)); case Intrinsic::ssub_sat: return limited(Instruction::Sub, true, a(0), a(1));
    case Intrinsic::uadd_with_overflow: return pair(Instruction::Add, false); case Intrinsic::sadd_with_overflow: return pair(Instruction::Add, true); case Intrinsic::usub_with_overflow: return pair(Instruction::Sub, false);
    case Intrinsic::ssub_with_overflow: return pair(Instruction::Sub, true); case Intrinsic::umul_with_overflow: return pair(Instruction::Mul, false); case Intrinsic::smul_with_overflow: return pair(Instruction::Mul, true);
    case Intrinsic::ucmp: case Intrinsic::scmp: { bool sign = i.getIntrinsicID() == Intrinsic::scmp; Value *less = sign ? b.CreateICmpSLT(a(0), a(1)) : b.CreateICmpULT(a(0), a(1)), *more = sign ? b.CreateICmpSGT(a(0), a(1)) : b.CreateICmpUGT(a(0), a(1)); return b.CreateSub(b.CreateZExt(more, t), b.CreateZExt(less, t)); }
    case Intrinsic::fptosi_sat: return whole(a(0), t, true); case Intrinsic::fptoui_sat: return whole(a(0), t, false);
    case Intrinsic::is_fpclass: return kind(a(0), unsigned(cast<ConstantInt>(a(1))->getZExtValue()));
    case Intrinsic::canonicalize: case Intrinsic::expect: case Intrinsic::ssa_copy: return a(0);
    case Intrinsic::vector_reduce_add: return whole_ones(Instruction::Add); case Intrinsic::vector_reduce_mul: return whole_ones(Instruction::Mul); case Intrinsic::vector_reduce_and: return whole_ones(Instruction::And);
    case Intrinsic::vector_reduce_or: return whole_ones(Instruction::Or); case Intrinsic::vector_reduce_xor: return whole_ones(Instruction::Xor);
    case Intrinsic::vector_reduce_umin: return chosen(Intrinsic::umin); case Intrinsic::vector_reduce_umax: return chosen(Intrinsic::umax); case Intrinsic::vector_reduce_smin: return chosen(Intrinsic::smin); case Intrinsic::vector_reduce_smax: return chosen(Intrinsic::smax);
    case Intrinsic::vector_reduce_fmin: return chosen(Intrinsic::minnum); case Intrinsic::vector_reduce_fmax: return chosen(Intrinsic::maxnum);
    case Intrinsic::vector_reduce_fadd: r = a(0); return reduce(a(1), r, [&](Value *x, Value *y) { return b.CreateFAdd(x, y); }); case Intrinsic::vector_reduce_fmul: r = a(0); return reduce(a(1), r, [&](Value *x, Value *y) { return b.CreateFMul(x, y); });
    default: return nullptr;
    }
  }
};
}  // namespace

/// "x * y / x != y" asks whether the product is too long for its type, see `upper`.
static void find_overflows(Function &f) {
  SmallVector<ICmpInst *, 4> all; for (Instruction &i : instructions(f)) if (auto *c = dyn_cast<ICmpInst>(&i); c && c->isEquality() && c->getOperand(0)->getType()->isIntegerTy() && c->getOperand(0)->getType()->getIntegerBitWidth() <= 32) all.push_back(c);
  for (ICmpInst *c : all) for (int side = 0; side < 2; side++) {
    auto *q = dyn_cast<BinaryOperator>(c->getOperand(side)); if (!q || q->getOpcode() != Instruction::UDiv) continue;
    auto *p = dyn_cast<BinaryOperator>(q->getOperand(0)); Value *x = q->getOperand(1), *y = c->getOperand(1 - side);
    if (!p || p->getOpcode() != Instruction::Mul || !((p->getOperand(0) == x && p->getOperand(1) == y) || (p->getOperand(0) == y && p->getOperand(1) == x))) continue;
    Writer w(c); Value *high = w.upper(false, x, y);
    c->replaceAllUsesWith(w.b.CreateICmp(c->getPredicate(), high, w.number(high->getType(), 0))); c->eraseFromParent(); if (q->use_empty()) q->eraseFromParent(); break;
  }
}

void write_out(Function &f) {
  find_overflows(f);
  SmallVector<IntrinsicInst *, 16> all; for (Instruction &i : instructions(f)) if (auto *x = dyn_cast<IntrinsicInst>(&i)) all.push_back(x);
  // The same two of Metal count and turn bits of any width.
  SmallVector<CallInst *, 8> counts; for (Instruction &i : instructions(f)) if (auto *c = dyn_cast<CallInst>(&i); c && c->getCalledFunction() && c->getType()->isIntOrIntVectorTy() && c->getType()->getScalarSizeInBits() != 32 && (c->getCalledFunction()->getName().starts_with("air.popcount.") || c->getCalledFunction()->getName().starts_with("air.reverse_bits."))) counts.push_back(c);
  for (CallInst *c : counts) { Writer w(c); Value *v = c->getArgOperand(0); c->replaceAllUsesWith(c->getCalledFunction()->getName().contains("popcount") ? w.ones(v) : w.turned(v)); c->eraseFromParent(); }
  for (IntrinsicInst *i : all) if (Value *v = Writer(i).written(*i)) { i->replaceAllUsesWith(v); i->eraseFromParent(); }
}
