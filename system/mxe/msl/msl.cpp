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
#include <mutex>
using namespace clang;

static const char stdlib[] = {
#include "metal_stdlib.inc"
    0};

namespace {
struct Seen { msl::Entry entry; std::string text; };
struct Reader : ASTConsumer {
  std::vector<Seen> &out; std::string &error; Reader(std::vector<Seen> &o, std::string &e) : out(o), error(e) {}
  void walk(ASTContext &c, const DeclContext *in) {
    for (const Decl *d : in->decls()) {
      if (auto *n = dyn_cast<NamespaceDecl>(d)) { if (n->getName() != "metal") walk(c, n); continue; } if (auto *l = dyn_cast<LinkageSpecDecl>(d)) { walk(c, l); continue; }
      auto *f = dyn_cast<FunctionDecl>(d); if (!f || !f->isThisDeclarationADefinition()) continue; Seen s; std::string why;
      if (!msl::describe(c, *f, s.entry, why)) { if (!why.empty()) error += "error: " + why + "\n"; continue; }
      std::vector<std::string> types; std::string result; msl::spelled(c, *f, types, result); s.text = msl::inner(s.entry, types, result); out.push_back(std::move(s));
    }
  }
  void HandleTranslationUnit(ASTContext &c) override { if (!c.getDiagnostics().hasErrorOccurred()) walk(c, c.getTranslationUnitDecl()); }
};
struct Look : ASTFrontendAction {
  std::vector<Seen> &out; std::string &error; Look(std::vector<Seen> &o, std::string &e) : out(o), error(e) {}
  std::unique_ptr<ASTConsumer> CreateASTConsumer(CompilerInstance &, StringRef) override { return std::make_unique<Reader>(out, error); }
};

bool run(FrontendAction &action, const std::string &text, const MXESource &s, std::string &messages) {
  auto files = llvm::makeIntrusiveRefCnt<llvm::vfs::InMemoryFileSystem>(); auto add = [&](StringRef name, StringRef t) { files->addFile(name, 0, llvm::MemoryBuffer::getMemBufferCopy(t, name)); };
  files->setCurrentWorkingDirectory("/"); add("/program_source", text); add("/mxe/metal_stdlib", StringRef(stdlib));
  for (const char *n : {"metal_atomic", "metal_common", "metal_compute", "metal_computational", "metal_config", "metal_extended_vector", "metal_geometric", "metal_graphics", "metal_integer", "metal_math", "metal_matrix", "metal_pack", "metal_packed_vector", "metal_relational", "metal_simdgroup", "metal_texture", "metal_types", "metal_type_traits", "metal_limits", "metal_array", "simd/simd.h"}) add(std::string("/mxe/") + n, "#include <metal_stdlib>\n");
  llvm::raw_string_ostream out(messages); auto options = llvm::makeIntrusiveRefCnt<DiagnosticOptions>(); options->ShowCarets = true;
  DiagnosticsEngine tell(new DiagnosticIDs, options, new TextDiagnosticPrinter(out, options.get())); auto call = std::make_shared<CompilerInvocation>();
  std::vector<const char *> words = {"-triple", "spir64-unknown-unknown", "-x", "c++", "-std=c++17", "-O1", "-disable-llvm-passes", "-disable-lifetime-markers", "-fno-rtti", "-ffreestanding", "-fno-builtin", "-fno-threadsafe-statics", "-cl-single-precision-constant", "-fdeclspec", "-ffp-contract=off", "-nostdsysteminc", "-nobuiltininc", "-isystem", "/mxe", "-w", "-main-file-name", "program_source"};
  std::vector<std::string> kept; for (const char *const *m = s.macros; m && m[0] && m[1]; m += 2) kept.push_back("-D" + std::string(m[0]) + "=" + m[1]); for (const std::string &k : kept) words.push_back(k.c_str()); words.push_back("/program_source");
  if (!CompilerInvocation::CreateFromArgs(*call, words, tell)) return false;
  LangOptions &l = call->getLangOpts(); l.Metal = 1; l.Half = 1; l.NativeHalfType = 1; l.NativeHalfArgsAndReturns = 1; call->getPreprocessorOpts().Includes.push_back("metal_stdlib"); call->getFrontendOpts().DisableFree = false;
  CompilerInstance ci; ci.setInvocation(call); ci.createDiagnostics(new TextDiagnosticPrinter(out, options.get()), true); ci.setFileManager(new FileManager(FileSystemOptions(), files));
  return ci.ExecuteAction(action) && !ci.getDiagnostics().hasErrorOccurred();
}
char *copy(const std::string &t) { return t.empty() ? nullptr : strdup(t.c_str()); }
}  // namespace

extern "C" void mxe_msl_compile(const MXESource *s, MXECompiled *out) {
  static std::mutex one; std::lock_guard<std::mutex> hold(one); memset(out, 0, sizeof *out); std::vector<Seen> seen; std::string messages, functions, text = s->text; text += "\n";
  Look look(seen, messages); if (!run(look, text, *s, messages) || !messages.empty()) { out->messages = copy(messages.empty() ? "error: the program was not understood" : messages); return; }
  for (const Seen &x : seen) { text += x.text; functions += x.entry.stage + " " + x.entry.name + "\n"; }
  llvm::LLVMContext context; EmitLLVMOnlyAction make(&context); if (!run(make, text, *s, messages)) { out->messages = copy(messages); return; }
  std::unique_ptr<llvm::Module> m = make.takeModule(); if (!m) { out->messages = copy("error: the compiler made nothing"); return; }
  for (const Seen &x : seen) if (std::string why; !msl::wrap(*m, x.entry, why)) { out->messages = copy("error: " + why); return; }
  msl::place(*m); llvm::SmallVector<char, 0> code; llvm::raw_svector_ostream stream(code); llvm::WriteBitcodeToFile(*m, stream);
  out->bytes = code.size(); out->code = malloc(code.size()); memcpy(out->code, code.data(), code.size()); out->functions = copy(functions); out->messages = copy(messages);
}
extern "C" void mxe_msl_free(MXECompiled *l) { free(l->code); free(l->functions); free(l->messages); memset(l, 0, sizeof *l); }
