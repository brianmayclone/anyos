// Reads the declaration of an entry function: which of its values come from where.
#include "shell.h"
#include "llvm/ADT/StringExtras.h"
#include "clang/AST/ASTContext.h"
#include "clang/AST/Attr.h"
#include "clang/AST/DeclCXX.h"
#include "clang/AST/DeclTemplate.h"
#include "clang/AST/QualTypeNames.h"
#include "clang/AST/RecordLayout.h"
using namespace clang;
namespace msl {
namespace {
struct Note { std::string name; std::vector<std::string> words; };

std::vector<Note> notes(ASTContext &c, const Decl &d) {
  std::vector<Note> all;
  for (auto *a : d.specific_attrs<AnnotateAttr>()) {
    Note n{a->getAnnotation().str(), {}};
    for (const Expr *e : a->args()) {
      e = e->IgnoreParenImpCasts(); if (auto *k = dyn_cast<ConstantExpr>(e)) e = k->getSubExpr()->IgnoreParenImpCasts();
      if (auto *s = dyn_cast<StringLiteral>(e)) { n.words.push_back(s->getString().str()); continue; }
      Expr::EvalResult r; if (e->EvaluateAsInt(r, c)) n.words.push_back(llvm::toString(r.Val.getInt(), 10)); else n.words.push_back("?");
    }
    all.push_back(std::move(n));
  }
  return all;
}
bool extra(StringRef n) { return n == "flat" || n == "invariant" || n == "shared" || n == "threadgroup" || n.ends_with("_perspective") || n.ends_with("_no_perspective"); }

void label(ASTContext &c, const ValueDecl &d, Piece &p) {
  p.name = d.getNameAsString();
  for (Note &n : notes(c, d)) if (n.name == "function_constant") p.absent = !n.words.empty() && n.words[0] == "0"; else if (extra(n.name)) p.also.push_back(n.name); else if (n.name == "index") p.also.push_back("index" + (n.words.empty() ? "0" : n.words[0])); else { p.what = n.name; p.words = n.words; }
}
bool number(ASTContext &c, QualType t, Piece &p) {
  t = t.getCanonicalType().getUnqualifiedType(); QualType e = t; p.count = 1;
  if (auto *v = t->getAs<ExtVectorType>()) { p.count = v->getNumElements(); e = v->getElementType(); }
  auto *b = e->getAs<BuiltinType>(); if (!b) return false; p.bits = unsigned(c.getTypeSize(e)); p.element = b->isFloatingPoint() ? 'f' : b->getKind() == BuiltinType::Bool ? 'b' : b->isUnsignedInteger() ? 'u' : 'i';
  const char *base = p.element == 'f' ? p.bits == 16 ? "half" : "float" : p.element == 'b' ? "bool" : p.bits == 8 ? "char" : p.bits == 16 ? "short" : p.bits == 32 ? "int" : "long";
  p.type = (p.element == 'u' ? "u" : "") + std::string(base) + (p.count > 1 ? std::to_string(p.count) : ""); return true;
}
const CXXRecordDecl *metal(QualType t) {
  auto *r = t->getAsCXXRecordDecl(); if (!r) return nullptr; auto *n = dyn_cast<NamespaceDecl>(r->getDeclContext()); return n && n->getName() == "metal" ? r : nullptr;
}
bool pieces(ASTContext &c, QualType t, uint64_t base, std::vector<Piece> &out, std::string &error) {
  auto *r = t->getAsCXXRecordDecl(); if (!r) { error = "the type " + t.getAsString() + " cannot pass between functions"; return false; }
  const ASTRecordLayout &l = c.getASTRecordLayout(r);
  for (const CXXBaseSpecifier &b : r->bases()) if (!pieces(c, b.getType(), base + uint64_t(l.getBaseClassOffset(b.getType()->getAsCXXRecordDecl()).getQuantity()), out, error)) return false;
  for (const FieldDecl *f : r->fields()) {
    uint64_t at = base + l.getFieldOffset(f->getFieldIndex()) / 8; Piece p; label(c, *f, p); p.offset = at;
    if (auto *a = c.getAsConstantArrayType(f->getType())) {
      uint64_t step = uint64_t(c.getTypeSizeInChars(a->getElementType()).getQuantity()); if (!number(c, a->getElementType(), p)) { error = "the array " + p.name + " cannot pass between functions"; return false; } std::string word = p.words.empty() ? p.name : p.words[0];
      for (uint64_t i = 0; i < a->getZExtSize(); i++) { Piece q = p; q.offset = at + i * step; q.words = {word + "_" + std::to_string(i)}; if (q.what.empty()) q.what = "user"; out.push_back(q); } continue;
    }
    if (number(c, f->getType(), p)) { out.push_back(p); continue; }
    if (!pieces(c, f->getType(), at, out, error)) return false;
  }
  return true;
}
std::string text(ASTContext &c, QualType t) {
  PrintingPolicy p(c.getLangOpts()); p.SuppressTagKeyword = true; p.FullyQualifiedName = true; p.Bool = true; p.PrintCanonicalTypes = true; return TypeName::getFullyQualifiedName(t.getCanonicalType(), c, p, true);
}
}  // namespace

void spelled(ASTContext &c, const FunctionDecl &f, std::vector<std::string> &types, std::string &result) {
  // Pointers go through as they are, everything else by its address. These are the types behind
  // the pointers: "half __attribute__((ext_vector_type(4))) *" would be a vector of pointers.
  for (const ParmVarDecl *p : f.parameters()) { QualType t = p->getType(); types.push_back(text(c, t->isPointerType() ? t->getPointeeType() : t.getNonReferenceType())); }
  result = f.getReturnType()->isVoidType() ? "" : text(c, f.getReturnType().getUnqualifiedType());
}

bool describe(ASTContext &c, const FunctionDecl &f, Entry &e, std::string &error) {
  e.name = f.getNameAsString(); e.inner = "mxe_inner_" + e.name; e.call = "::" + f.getQualifiedNameAsString(); bool head = false;
  for (const Note &n : notes(c, f)) { if (n.name == "vertex" || n.name == "fragment" || n.name == "kernel") { e.stage = n.name; head = true; } if (n.name == "early_fragment_tests") e.early = true; if (n.name == "host_name" && !n.words.empty()) e.name = n.words[0]; }
  if (!head) return false;
  std::vector<bool> buffers(31), textures(128), samplers(16);
  for (const ParmVarDecl *p : f.parameters()) for (const Note &n : notes(c, *p)) { auto take = [&](std::vector<bool> &v) { unsigned i = 0; if (!n.words.empty() && !StringRef(n.words[0]).getAsInteger(10, i) && i < v.size()) v[i] = true; }; if (n.name == "buffer") take(buffers); else if (n.name == "texture") take(textures); else if (n.name == "sampler") take(samplers); }
  auto next = [](std::vector<bool> &v) { for (size_t i = 0; i < v.size(); i++) if (!v[i]) { v[i] = true; return int(i); } return -1; };
  for (const ParmVarDecl *p : f.parameters()) {
    Parameter a; Piece w; label(c, *p, w); QualType t = p->getType(), to = t->isPointerType() ? t->getPointeeType() : t.getNonReferenceType(); auto size = c.getTypeInfoInChars(to->isVoidType() ? c.CharTy : to); a.bytes = uint64_t(size.Width.getQuantity()); a.align = uint64_t(size.Align.getQuantity()); a.type = to.getUnqualifiedType().getAsString(); a.pointer = t->isPointerType();
    int given = -1; if (!w.words.empty()) StringRef(w.words[0]).getAsInteger(10, given); bool near = llvm::is_contained(w.also, "threadgroup"); const CXXRecordDecl *own = metal(to.getUnqualifiedType());
    if (w.what == "threadgroup" || near) { a.form = Form::Group; a.place = std::max(given, 0); if (w.what.empty()) for (const Note &n : notes(c, *p)) if (n.name == "threadgroup" && !n.words.empty()) StringRef(n.words[0]).getAsInteger(10, a.place); }
    else if (own && own->getName() == "sampler") { a.form = Form::Sampler; a.place = given >= 0 ? given : next(samplers); }
    else if (own && own->getName().starts_with("texture")) {
      a.form = Form::Texture; a.place = given >= 0 ? given : next(textures); auto *s = cast<ClassTemplateSpecializationDecl>(own); Piece k; number(c, s->getTemplateArgs()[0].getAsType(), k); int64_t way = s->getTemplateArgs()[1].getAsIntegral().getExtValue(); static const char *const ways[] = {"sample", "read", "write", "read_write"};
      a.type = own->getName().str() + "<" + k.type + ", " + ways[way & 3] + ">"; w.what = way == 2 ? "write" : way == 3 ? "read_write" : "sample"; w.words.clear();
    }
    else if (t->isPointerType() || t->isReferenceType()) { a.form = Form::Buffer; a.place = given >= 0 ? given : next(buffers); a.writes = !to.isConstQualified(); }
    else if (w.what == "stage_in") { a.form = Form::Pieces; if (!pieces(c, to, 0, a.pieces, error)) return false; }
    else if (number(c, t, w)) { if (w.what.empty()) { error = "nothing says where the argument " + w.name + " of " + e.name + " comes from"; return false; } a.form = Form::Value; }
    else { error = "the argument " + w.name + " of " + e.name + " has the type " + a.type + (w.what.empty() ? "" : " [[" + w.what + "]]") + " that MXE cannot provide yet"; return false; }
    if (a.form != Form::Pieces) a.pieces = {w}; if (a.place > 127) { error = "the argument " + w.name + " has a place that does not exist"; return false; }
    e.parameters.push_back(std::move(a));
  }
  QualType r = f.getReturnType(); e.returns = !r->isVoidType(); if (!e.returns) return true; e.result_bytes = uint64_t(c.getTypeSizeInChars(r).getQuantity()); Piece one;
  if (number(c, r, one)) { for (const Note &n : notes(c, f)) if (n.name == "color" || n.name == "position" || n.name == "depth") { one.what = n.name; one.words = n.words; } if (one.what.empty()) { one.what = e.stage == "vertex" ? "position" : "color"; if (e.stage != "vertex") one.words = {"0"}; } e.results = {one}; return true; }
  return pieces(c, r, 0, e.results, error);
}

bool constant(ASTContext &c, const VarDecl &v, Piece &p) {
  for (Note &n : notes(c, v)) if (n.name == "function_constant" && !n.words.empty()) { p.name = v.getNameAsString(); p.words = n.words; return number(c, v.getType(), p); }
  return false;
}

std::string inner(const Entry &e, const std::vector<std::string> &types, const std::string &result) {
  std::string s = "extern \"C\" __attribute__((used)) void " + e.inner + "(", call;
  for (size_t i = 0; i < types.size(); i++) { std::string n = "a" + std::to_string(i); s += (i ? ", " : "") + ("__typeof__(" + types[i] + ") *" + n); call += std::string(i ? ", " : "") + (e.parameters[i].pointer ? "" : "*") + n; }
  if (!result.empty()) s += (types.empty() ? "" : ", ") + ("__typeof__(" + result + ") *r");
  return s + ") { " + (result.empty() ? "" : "*r = ") + e.call + "(" + call + "); }\n";
}
}  // namespace msl
