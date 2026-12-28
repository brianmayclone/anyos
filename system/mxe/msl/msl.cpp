// Runs the compiler over a Metal program, twice: once to see its functions, once
// with a C function added for each that can be called without knowing its types.
#include "msl.h"
#include "shell.h"
#include "clang/AST/ASTConsumer.h"
#include "clang/AST/ASTContext.h"
#include "clang/AST/DeclGroup.h"
#include "clang/Basic/DiagnosticOptions.h"
#include "clang/CodeGen/CodeGenAction.h"
#include "clang/Frontend/CompilerInstance.h"
#include "clang/Frontend/FrontendAction.h"
#include "clang/Frontend/TextDiagnosticPrinter.h"
#include "clang/Lex/PreprocessorOptions.h"
#include "llvm/Bitcode/BitcodeWriter.h"
#include "llvm/IR/LLVMContext.h"
#include "llvm/IR/Module.h"
#include "llvm/Support/VirtualFileSystem.h"
using namespace clang;

static const char stdlib[] = {
#include "metal_stdlib.inc"
    0};

namespace {
struct Seen { msl::Entry entry; std::string text; };
struct Program { std::vector<Seen> functions; std::string constants; };
struct Reader : ASTConsumer {
  Program &out; std::string &error; Reader(Program &o, std::string &e) : out(o), error(e) {}
  void walk(ASTContext &c, const DeclContext *in) {
    for (const Decl *d : in->decls()) {
      if (auto *n = dyn_cast<NamespaceDecl>(d)) { if (n->getName() != "metal") walk(c, n); continue; } if (auto *l = dyn_cast<LinkageSpecDecl>(d)) { walk(c, l); continue; }
      if (auto *v = dyn_cast<VarDecl>(d)) { msl::Piece p; if (msl::constant(c, *v, p)) out.constants += "constant " + p.words[0] + " " + p.type + " " + p.name + "\n"; continue; }
      auto *f = dyn_cast<FunctionDecl>(d); if (!f || !f->isThisDeclarationADefinition()) continue; Seen s; std::string why;
      if (!msl::describe(c, *f, s.entry, why)) { if (!why.empty()) error += "warning: left out: " + why + "\n"; continue; }
      std::vector<std::string> types; std::string result; msl::spelled(c, *f, types, result); s.text = msl::inner(s.entry, types, result); out.functions.push_back(std::move(s));
    }
  }
  void HandleTranslationUnit(ASTContext &c) override { if (!c.getDiagnostics().hasErrorOccurred()) walk(c, c.getTranslationUnitDecl()); }
};
struct Look : ASTFrontendAction {
  Program &out; std::string &error; Look(Program &o, std::string &e) : out(o), error(e) {}
  std::unique_ptr<ASTConsumer> CreateASTConsumer(CompilerInstance &, StringRef) override { return std::make_unique<Reader>(out, error); }
};

// Function constants have no value in the text. Each gets one here, zero if the program gave none:
// "constant bool x [[function_constant(0)]];" becomes "constant bool x [[...]] = VALUE; constant bool mxe_given_x = ...;".
std::string named(const MXESource &s, const std::string &name) { for (const char *const *v = s.values; v && v[0] && v[1]; v += 2) if (name == v[0]) return v[1]; return ""; }
std::string valued(const std::string &text, const MXESource &s) {
  static const std::string mark = "function_constant"; std::string out; size_t done = 0; auto word = [](char c) { return isalnum((unsigned char)c) || c == '_'; };
  for (size_t at = 0; (at = text.find(mark, at)) != text.npos; at += mark.size()) {
    if (at && word(text[at - 1])) continue; size_t open = text.find_first_not_of(" \t", at + mark.size()); if (open == text.npos || text[open] != '(') continue;
    size_t close = open; int deep = 0; for (; close < text.size(); close++) { if (text[close] == '(') deep++; if (text[close] == ')' && !--deep) break; }
    size_t end = text.find("]]", close); if (end == text.npos) break; size_t semi = text.find_first_not_of(" \t\r\n", end + 2); size_t from = text.find_last_of(";{}", at); from = from == text.npos ? 0 : from + 1; size_t start = text.rfind("[[", at);
    if (semi == text.npos || text[semi] != ';' || start == text.npos || start < from || text.find('(', from) < start) continue; // a parameter or a member
    size_t last = start; while (last > from && !word(text[last - 1])) last--; size_t begin = last; while (begin > from && word(text[begin - 1])) begin--;
    std::string name = text.substr(begin, last - begin), index = text.substr(open + 1, close - open - 1), own = named(s, name); if (name.empty()) continue;
    size_t space = text.rfind("constant", begin); if (space == text.npos || space < from || space + 8 >= begin || word(text[space + 8]) || (space && word(text[space - 1]))) continue; // a member
    out += text.substr(done, semi - done) + " = " + (own.empty() ? "mxe_value<(" + index + ")>()" : own) + "; constant bool mxe_given_" + name + " = " + (own.empty() ? "mxe_given<(" + index + ")>::known" : "true"); done = semi;
  }
  return out + text.substr(done);
}
/// The word before an argument is a macro, so its number [[threadgroup(0)]] gets another name. Both are equally long, for the places in messages.
std::string numbers_of_group_memory(std::string t) {
  auto blank = [&](size_t i) { while (i < t.size() && isspace(static_cast<unsigned char>(t[i]))) i++; return i; };
  for (size_t at = 0; (at = t.find("[[", at)) != std::string::npos;) { at = blank(at + 2); if (!t.compare(at, 11, "threadgroup") && t[blank(at + 11)] == '(') t.replace(at, 11, "_tg_memory_"); }
  return t;
}
std::string values(const MXESource &s) {
  std::string t; for (const char *const *v = s.values; v && v[0] && v[1]; v += 2) if (v[0][0] == '#') t += "template <> struct mxe_given<" + std::string(v[0] + 1) + "> { static constexpr bool known = true; static constexpr auto value() { return " + v[1] + "; } };\n"; return t;
}

bool run(FrontendAction &action, const std::string &text, const MXESource &s, std::string &messages) {
  auto files = llvm::makeIntrusiveRefCnt<llvm::vfs::InMemoryFileSystem>(); auto add = [&](StringRef name, StringRef t) { files->addFile(name, 0, llvm::MemoryBuffer::getMemBufferCopy(t, name)); };
  files->setCurrentWorkingDirectory("/"); add("/program_source", numbers_of_group_memory(text)); add("/mxe/metal_stdlib", StringRef(stdlib)); add("/mxe/mxe_values", values(s));
  for (const char *n : {"metal_atomic", "metal_common", "metal_compute", "metal_computational", "metal_config", "metal_extended_vector", "metal_geometric", "metal_graphics", "metal_integer", "metal_math", "metal_matrix", "metal_pack", "metal_packed_vector", "metal_relational", "metal_simdgroup", "metal_texture", "metal_types", "metal_type_traits", "metal_limits", "metal_array", "simd/simd.h"}) add(std::string("/mxe/") + n, "#include <metal_stdlib>\n");
  llvm::raw_string_ostream out(messages); auto options = llvm::makeIntrusiveRefCnt<DiagnosticOptions>(); options->ShowCarets = true;
  DiagnosticsEngine tell(new DiagnosticIDs, options, new TextDiagnosticPrinter(out, options.get())); auto call = std::make_shared<CompilerInvocation>();
  std::vector<const char *> words = {"-triple", "spir64-unknown-unknown", "-x", "c++", "-std=c++17", "-O1", "-funroll-loops", "-disable-llvm-passes", "-disable-lifetime-markers", "-fno-rtti", "-ffreestanding", "-fno-builtin", "-fno-threadsafe-statics", "-cl-single-precision-constant", "-fdeclspec", "-ffp-contract=off", "-nostdsysteminc", "-nobuiltininc", "-isystem", "/mxe", "-w", "-main-file-name", "program_source"};
  std::vector<std::string> kept; for (const char *const *m = s.macros; m && m[0] && m[1]; m += 2) kept.push_back("-D" + std::string(m[0]) + "=" + m[1]); for (const std::string &k : kept) words.push_back(k.c_str()); words.push_back("/program_source");
  if (!CompilerInvocation::CreateFromArgs(*call, words, tell)) return false;
  LangOptions &l = call->getLangOpts(); l.Metal = 1; l.Half = 1; l.NativeHalfType = 1; l.NativeHalfArgsAndReturns = 1; call->getPreprocessorOpts().Includes = {"metal_stdlib", "mxe_values"}; call->getFrontendOpts().DisableFree = false;
  CompilerInstance ci; ci.setInvocation(call); ci.createDiagnostics(new TextDiagnosticPrinter(out, options.get()), true); ci.setFileManager(new FileManager(FileSystemOptions(), files));
  return ci.ExecuteAction(action) && !ci.getDiagnostics().hasErrorOccurred();
}
char *copy(const std::string &t) { return t.empty() ? nullptr : strdup(t.c_str()); }
}  // namespace

/// Each call has its own compiler, so several threads can compile at the same time.
extern "C" void mxe_msl_compile(const MXESource *s, MXECompiled *out) {
  memset(out, 0, sizeof *out); Program seen; std::string messages, left, functions, text = valued(s->text, *s) + "\n";
  // A function that needs something unknown is left out, the others can be used.
  Look look(seen, left); if (!run(look, text, *s, messages) || (seen.functions.empty() && !left.empty())) { messages = left + messages; out->messages = copy(messages.empty() ? "error: the program was not understood" : messages); return; }
  for (const Seen &x : seen.functions) {
    text += x.text;
    functions += x.entry.stage + " " + x.entry.name + "\n";
    // A row without spaces is ignored by frameworks predating reflection.
    for (const auto &a : x.entry.parameters) {
      if (!a.arguments.empty()) functions += "args," + std::to_string(a.place) + "," + a.arguments + "\n";
      for (const auto &child : a.children) functions += "child," + std::to_string(a.place) + "," + child + "\n";
    }
  }
  llvm::LLVMContext context; EmitLLVMOnlyAction make(&context); if (!run(make, text, *s, messages)) { out->messages = copy(messages); return; }
  std::unique_ptr<llvm::Module> m = make.takeModule(); if (!m) { out->messages = copy("error: the compiler made nothing"); return; }
  for (const Seen &x : seen.functions) if (std::string why; !msl::wrap(*m, x.entry, why)) { out->messages = copy("error: " + why); return; }
  msl::place(*m); llvm::SmallVector<char, 0> code; llvm::raw_svector_ostream stream(code); llvm::WriteBitcodeToFile(*m, stream);
  out->bytes = code.size(); out->code = malloc(code.size()); memcpy(out->code, code.data(), code.size()); out->functions = copy(functions + seen.constants); out->messages = copy(left + messages);
}
extern "C" void mxe_msl_free(MXECompiled *l) { free(l->code); free(l->functions); free(l->messages); memset(l, 0, sizeof *l); }
