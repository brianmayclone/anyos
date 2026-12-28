// Reads the declaration of an entry function: which of its values come from where.
#include <algorithm>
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
bool extra(StringRef n) { return n == "flat" || n == "invariant" || n == "shared" || n == "threadgroup" || n == "raster_order_group" || n.ends_with("_perspective") || n.ends_with("_no_perspective"); }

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
// Keep the compiler's field offsets even when the Metal IDs are sparse or
// out of order. An unrecognised member makes the entire layout unavailable.
std::string argumentLayout(ASTContext &c, QualType type) {
  auto *r = type->getAsCXXRecordDecl();
  if (!r || !r->isCompleteDefinition() || r->isUnion() || !r->isStandardLayout() ||
      r->getNumBases() || r->field_empty()) return {};
  const auto &layout = c.getASTRecordLayout(r);
  std::string out = std::to_string(layout.getSize().getQuantity()) + "," +
                    std::to_string(layout.getAlignment().getQuantity());
  bool seen[256] = {};
  for (auto *f : r->fields()) {
    Piece field;
    label(c, *f, field);
    unsigned id;
    if (f->isBitField() || field.what != "id" || field.words.size() != 1 ||
        StringRef(field.words[0]).getAsInteger(10, id) || id >= 256 || seen[id]) return {};
    seen[id] = true;
    auto t = f->getType();
    bool pointer = t->isPointerType();
    if (pointer ? c.getTypeSize(t) != 64 : !number(c, t, field)) return {};
    out += "," + std::to_string(id) + "," + std::to_string(layout.getFieldOffset(f->getFieldIndex()) / 8) +
           "," + std::to_string(c.getTypeSize(t) / 8) + (pointer ? ",1" : ",0");
  }
  return out;
}
// Keep pointer traversal bounded even for cyclic types. Each metadata row
// names its parent by the full path of Metal IDs, so siblings may reuse IDs.
void children(ASTContext &c, const CXXRecordDecl *r, const std::string &parent,
              unsigned depth, std::vector<std::string> &rows) {
  for (auto *f : r->fields()) {
    // Limit expansion for wide, self-referential records. Leave capacity
    // for every one of the parent's own 256 possible field IDs.
    if (depth == 2 && rows.size() >= 768) return;
    if (!f->getType()->isPointerType()) continue;
    auto type = f->getType()->getPointeeType();
    auto child = argumentLayout(c, type);
    if (child.empty()) continue;
    Piece field;
    label(c, *f, field);
    const auto &slot = field.words.front(); // already checked by the parent layout
    rows.push_back((depth == 1 ? "child," : "nested,") + parent + "," + slot + "," + child);
    if (depth < 2) children(c, type->getAsCXXRecordDecl(), parent + "." + slot, depth + 1, rows);
  }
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
/// How many elements an array has, metal::array or that of C++. 0 for another type.
uint64_t several(ASTContext &c, QualType t, QualType &element) {
  if (auto *a = c.getAsConstantArrayType(t)) { element = a->getElementType(); return a->getZExtSize(); }
  auto *r = metal(t); if (!r || r->getName() != "array") return 0; auto *s = cast<ClassTemplateSpecializationDecl>(r); element = s->getTemplateArgs()[0].getAsType(); return s->getTemplateArgs()[1].getAsIntegral().getZExtValue();
}
bool resource(QualType t) { auto *r = metal(t); return r && (r->getName() == "sampler" || r->getName().starts_with("texture") || r->getName().starts_with("depth")); }

// A field can declare one resource or a fixed array at consecutive IDs.
// Each element still has its own physical binding.
uint64_t tableResources(ASTContext &c, QualType type, QualType &element) {
  if (resource(type)) { element = type; return 1; }
  uint64_t count = several(c, type, element);
  return count && resource(element) ? count : 0;
}

// A table carrying a pointer to a resource table needs a private wrapper
// too, even if it has no direct texture fields of its own.
bool needsBindings(ASTContext &c, QualType type, unsigned depth) {
  const auto *r = type->getAsCXXRecordDecl();
  if (!r || !r->isCompleteDefinition() || !r->isStandardLayout() || r->isUnion() ||
      r->getNumBases() || c.getTypeSize(type) > 4096 * 8) return false;
  for (auto *f : r->fields()) {
    QualType t = f->getType(), element;
    if (tableResources(c, t, element)) return true;
    if (depth < 2 && t->isPointerType() && t->getPointeeType().isConstQualified() &&
        t->getPointeeType()->isRecordType()) {
      Piece field;
      label(c, *f, field);
      if (field.what == "id" && needsBindings(c, t->getPointeeType(), depth + 1)) return true;
    }
  }
  return false;
}

/// Which places of buffers, textures and samplers are taken. What has no number gets the next free one.
struct Places {
  bool kernel = false;
  std::vector<bool> buffers = std::vector<bool>(31), textures = std::vector<bool>(128), samplers = std::vector<bool>(16);
  static int next(std::vector<bool> &v, uint64_t n) { for (size_t i = 0; i + n <= v.size(); i++) { bool free = true; for (size_t k = i; k < i + n; k++) free &= !v[k]; if (free) { for (size_t k = i; k < i + n; k++) v[k] = true; return int(i); } } return -1; }
  void known(ASTContext &c, const Decl &d, QualType t) {
    QualType in; uint64_t many = several(c, t, in); if (!many) many = 1;
    for (const Note &n : notes(c, d)) if (n.name == "buffer" || n.name == "texture" || n.name == "sampler") { std::vector<bool> &v = n.name == "buffer" ? buffers : n.name == "texture" ? textures : samplers; unsigned i = 0; if (!n.words.empty() && !StringRef(n.words[0]).getAsInteger(10, i)) for (uint64_t k = i; k < i + many && k < v.size(); k++) v[k] = true; }
    if (auto *r = t->getAsCXXRecordDecl(); r && !metal(t)) for (const FieldDecl *f : r->fields()) known(c, *f, f->getType());
  }
};

/// One argument of an entry function, or a member of a structure that brings several.
bool argument(ASTContext &c, const ValueDecl &d, QualType t, const std::string &where, Places &places, Parameter &a, std::string &error,
              unsigned depth = 0, std::string path = {}) {
  Piece w; label(c, d, w); QualType to = t->isPointerType() ? t->getPointeeType() : t.getNonReferenceType(); auto size = c.getTypeInfoInChars(to->isVoidType() ? c.CharTy : to); a.bytes = uint64_t(size.Width.getQuantity()); a.align = uint64_t(size.Align.getQuantity()); a.type = to.getUnqualifiedType().getAsString(); a.pointer = t->isPointerType();
  int given = -1; if (!w.words.empty()) StringRef(w.words[0]).getAsInteger(10, given); bool near = llvm::is_contained(w.also, "threadgroup"), direct = t->isPointerType() || t->isReferenceType(); const CXXRecordDecl *own = metal(to.getUnqualifiedType()); QualType in; uint64_t many = several(c, to, in);
  if (w.what == "id" && own) given = -1; // Field IDs do not specify physical bindings.
  if (w.what == "_tg_memory_" || near) { a.form = Form::Group; a.place = std::max(given, 0); if (w.what.empty()) for (const Note &n : notes(c, d)) if (n.name == "threadgroup" && !n.words.empty()) StringRef(n.words[0]).getAsInteger(10, a.place); }
  else if (own && own->getName() == "sampler") { a.form = Form::Sampler; a.place = given >= 0 ? given : places.next(places.samplers, 1); }
  else if (own && own->getName().starts_with("texture")) {
    a.form = Form::Texture; a.place = given >= 0 ? given : places.next(places.textures, 1); auto *s = cast<ClassTemplateSpecializationDecl>(own); Piece k; number(c, s->getTemplateArgs()[0].getAsType(), k); int64_t way = s->getTemplateArgs()[1].getAsIntegral().getExtValue(); static const char *const ways[] = {"sample", "read", "write", "read_write"};
    a.type = own->getName().str() + "<" + k.type + ", " + ways[way & 3] + ">"; w.what = way == 2 ? "write" : way == 3 ? "read_write" : "sample"; w.words.clear();
  }
  else if (many && resource(in)) {
    bool sampler = metal(in)->getName() == "sampler"; int first = given >= 0 ? given : places.next(sampler ? places.samplers : places.textures, many); if (first < 0) { error = "there is no place left for " + w.name + " of " + where; return false; } a.form = Form::Bundle; uint64_t step = uint64_t(c.getTypeSizeInChars(in).getQuantity());
    for (uint64_t i = 0; i < many; i++) { Parameter m; if (!argument(c, d, in, where, places, m, error)) return false; m.place = first + int(i); m.offset = i * step; m.pieces[0].name += "." + std::to_string(i); if (m.place > 127) { error = "the argument " + w.name + " has a place that does not exist"; return false; } a.members.push_back(std::move(m)); }
    return true;
  }
  else if (own && own->getName() == "imageblock" && places.kernel) {
    // The members in metal_stdlib.h: memory of the group, how it is divided, and in a pass the targets.
    auto *s = cast<ClassTemplateSpecializationDecl>(own); QualType pixel = s->getTemplateArgs()[0].getAsType(); const CXXRecordDecl *kind = metal(s->getTemplateArgs()[1].getAsType()); a.form = Form::Bundle;
    Parameter at; at.form = Form::Group; at.place = 31; at.type = pixel.getAsString(); at.bytes = uint64_t(c.getTypeSizeInChars(pixel).getQuantity()); at.pieces = {w}; at.pieces[0].words.clear(); a.members.push_back(at);
    auto value = [&](const char *what, const char *type, unsigned bits, unsigned count, uint64_t offset) { Parameter v; Piece p; p.what = what; p.name = w.name + "." + what; p.type = type; p.element = 'u'; p.bits = bits; p.count = count; v.pieces = {p}; v.offset = offset; a.members.push_back(v); };
    value("imageblock_size", "ushort2", 16, 2, 8); value("imageblock_targets", "uint", 32, 1, 12); value("thread_index_in_threadgroup", "uint", 32, 1, 16); value("threads_per_threadgroup", "ushort2", 16, 2, 20); value("threadgroup_position_in_grid", "ushort2", 16, 2, 24);
    if (auto *r = pixel->getAsCXXRecordDecl(); r && !(kind && kind->getName() == "imageblock_layout_explicit")) for (const FieldDecl *f : r->fields()) for (const Note &n : notes(c, *f)) {
      Piece p; unsigned to = 0; if (n.name != "color" || n.words.empty() || StringRef(n.words[0]).getAsInteger(10, to) || to > 7) continue; if (!number(c, f->getType(), p)) { error = "the member " + f->getNameAsString() + " of an imageblock has a type that MXE cannot provide yet"; return false; }
      p.name = f->getNameAsString(); p.words = n.words; a.pixel.push_back(p); static const char *const sorts[] = {"half", "float", "int", "uint", "short", "ushort"};
      Parameter t; t.form = Form::Texture; t.place = 128 + int(to); t.offset = 32 + 8 * to; t.type = std::string("texture2d<") + sorts[p.element == 'f' ? p.bits == 32 : (p.bits == 32 ? 2 : 4) + (p.element == 'u')] + ", read_write>"; Piece q; q.what = "read_write"; q.name = p.name; t.pieces = {q}; a.members.push_back(t);
    }
    return true;
  }
  else if (direct) {
    a.form = Form::Buffer;
    // Nested IDs are not physical buffer indices. Only the root consumes one.
    a.place = depth ? 0 : (given >= 0 ? given : places.next(places.buffers, 1));
    a.writes = !to.isConstQualified();
    a.arguments = argumentLayout(c, to);
    auto *r = to->getAsCXXRecordDecl();
    // Vulkan supplies textures and samplers separately. For a mixed table,
    // copy the ordinary fields from its buffer before inserting the resource
    // bindings into the shader's private aggregate. Keep the original table
    // immutable and limit the per-invocation temporary.
    if (!depth) path = std::to_string(a.place);
    if (t->isReferenceType() && to.isConstQualified() && needsBindings(c, to, depth)) {
      const auto &layout = c.getASTRecordLayout(r);
      std::string row = std::to_string(a.bytes) + "," + std::to_string(a.align);
      std::vector<Parameter> fields;
      Places reserved = places;
      bool seen[256] = {}, mixed = false;
      for (auto *f : r->fields()) {
        Piece field;
        label(c, *f, field);
        unsigned id;
        if (f->isBitField() || field.what != "id" || field.words.size() != 1 ||
            StringRef(field.words[0]).getAsInteger(10, id) || id >= 256 || seen[id]) {
          error = "invalid argument table field " + field.name;
          return false;
        }
        auto type = f->getType();
        auto offset = layout.getFieldOffset(f->getFieldIndex()) / 8;
        QualType element;
        if (uint64_t count = tableResources(c, type, element)) {
          auto step = c.getTypeSize(element) / 8;
          if (count > 256 - id || step != 8 || c.getTypeSize(type) / 8 != step * count) {
            error = "unsupported argument table array " + field.name;
            return false;
          }
          for (unsigned k = 0; k < count; k++) {
            if (seen[id + k]) { error = "overlapping argument IDs in " + field.name; return false; }
            seen[id + k] = true;
            Parameter part;
            if (!argument(c, *f, element, where, reserved, part, error)) return false;
            if (part.place < 0) { error = "no free resource binding for " + field.name; return false; }
            part.offset = offset + step * k;
            if (count > 1) part.pieces[0].name += "." + std::to_string(k);
            unsigned kind = 4 * part.place + (part.form == Form::Sampler ? 3 : 2);
            row += "," + std::to_string(id + k) + "," + std::to_string(part.offset) +
                   ",8," + std::to_string(kind);
            fields.push_back(std::move(part));
          }
        } else {
          seen[id] = true;
          if (!type->isPointerType() && !number(c, type, field)) {
            error = "unsupported argument table field " + field.name;
            return false;
          }
          mixed = true;
          if (depth < 2 && type->isPointerType() && type->getPointeeType().isConstQualified() &&
              needsBindings(c, type->getPointeeType(), depth + 1)) {
            Parameter child;
            auto ref = c.getLValueReferenceType(type->getPointeeType());
            auto slot = std::to_string(id);
            if (!argument(c, *f, ref, where, reserved, child, error, depth + 1, path + "." + slot)) return false;
            child.offset = offset;
            a.children.push_back((depth ? "nested," : "child,") + path + "," + slot + "," + child.arguments);
            a.children.insert(a.children.end(), child.children.begin(), child.children.end());
            fields.push_back(std::move(child));
          }
          row += "," + std::to_string(id) + "," + std::to_string(offset) +
                 "," + std::to_string(c.getTypeSize(type) / 8) + (type->isPointerType() ? ",1" : ",0");
        }
      }
      if (mixed && !depth) {
        Parameter table = a;
        table.form = Form::Table;
        table.pieces = {w};
        fields.insert(fields.begin(), std::move(table));
      }
      a.form = Form::Bundle;
      a.arguments = std::move(row);
      a.members = std::move(fields);
      places = std::move(reserved);
    }
    if (!a.arguments.empty() && depth < 2) children(c, r, path, depth + 1, a.children);
  }
  else if (w.what == "stage_in") { a.form = Form::Pieces; return pieces(c, to, 0, a.pieces, error); }
  else if (number(c, t, w)) { if (w.what.empty()) { error = "nothing says where the argument " + w.name + " of " + where + " comes from"; return false; } a.form = Form::Value; }
  else if (auto *r = to->getAsCXXRecordDecl(); r && !own && w.what.empty()) {
    a.form = Form::Bundle; const ASTRecordLayout &l = c.getASTRecordLayout(r); for (const CXXBaseSpecifier &b : r->bases()) if (!b.getType()->getAsCXXRecordDecl()->isEmpty()) { error = "the argument " + w.name + " of " + where + " has a type that is derived from another"; return false; }
    for (const FieldDecl *f : r->fields()) { Parameter m; if (!argument(c, *f, f->getType(), where, places, m, error)) return false; m.offset = l.getFieldOffset(f->getFieldIndex()) / 8; a.members.push_back(std::move(m)); } return true;
  }
  else { error = "the argument " + w.name + " of " + where + " has the type " + a.type + (w.what.empty() ? "" : " [[" + w.what + "]]") + " that MXE cannot provide yet"; return false; }
  a.pieces = {w}; if (a.place > 127) { error = "the argument " + w.name + " has a place that does not exist"; return false; } return true;
}
}  // namespace

void spelled(ASTContext &c, const FunctionDecl &f, std::vector<std::string> &types, std::string &result) {
  // Pointers go through as they are, everything else by its address. These are the types behind
  // the pointers: "half __attribute__((ext_vector_type(4))) *" would be a vector of pointers.
  for (const ParmVarDecl *p : f.parameters()) { QualType t = p->getType(); types.push_back(text(c, t->isPointerType() ? t->getPointeeType() : t.getNonReferenceType())); }
  result = f.getReturnType()->isVoidType() ? "" : text(c, f.getReturnType().getUnqualifiedType());
}

bool describe(ASTContext &c, const FunctionDecl &f, Entry &e, std::string &error) {
  e.name = f.getQualifiedNameAsString(); e.inner = "mxe_inner_" + e.name; std::replace(e.inner.begin(), e.inner.end(), ':', '_'); e.call = "::" + e.name; bool head = false;
  for (const Note &n : notes(c, f)) { if (n.name == "vertex" || n.name == "fragment" || n.name == "kernel") { e.stage = n.name; head = true; } if (n.name == "early_fragment_tests") e.early = true; if (n.name == "host_name" && !n.words.empty()) e.name = n.words[0]; }
  if (!head) return false;
  Places places; places.kernel = e.stage == "kernel"; for (const ParmVarDecl *p : f.parameters()) places.known(c, *p, p->getType());
  for (const ParmVarDecl *p : f.parameters()) { Parameter a; if (!argument(c, *p, p->getType(), e.name, places, a, error)) return false; e.parameters.push_back(std::move(a)); }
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
  std::string before, after; for (size_t i = 0; i < e.parameters.size(); i++) if (!e.parameters[i].pixel.empty()) {
    // The threads share the work of getting the pixels of a tile and of bringing them back.
    const std::string b = "a" + std::to_string(i) + "->", each = "if (" + b + "_targets) for (unsigned n = unsigned(" + b + "_size.x) * " + b + "_size.y, step = unsigned(" + b + "_threads.x) * " + b + "_threads.y, i = " + b + "_own; i < n; i += step) { const uint2 at = uint2(" + b + "_group) * uint2(" + b + "_size) + uint2(i % " + b + "_size.x, i / " + b + "_size.x); "; before += each; after += each;
    for (const Piece &p : e.parameters[i].pixel) {
      std::string sort = p.element == 'f' ? p.bits == 16 ? "half" : "float" : std::string(p.element == 'u' ? "unsigned " : "") + (p.bits == 16 ? "short" : "int"), it = b + "_at[i]." + p.name, image = "metal::texture2d<" + sort + ", metal::access::read_write>{" + b + "_target[" + p.words[0] + "]}";
      static const char *const parts[] = {"x", "xy", "xyz", "xyzw"}, *const rest[] = {", 0, 0, 1", ", 0, 1", ", 1", ""}; before += it + " = " + image + ".read(at)." + parts[p.count - 1] + "; "; after += image + ".write(metal::vec<" + sort + ", 4>(" + it + rest[p.count - 1] + "), at); ";
    }
    before += "} "; after += "} ";
  }
  const std::string wait = "metal::threadgroup_barrier(metal::mem_flags::mem_threadgroup); "; if (!before.empty()) { before += wait; after = wait + after; }
  return s + ") { " + before + (result.empty() ? "" : "*r = ") + e.call + "(" + call + "); " + after + "}\n";
}
}  // namespace msl
