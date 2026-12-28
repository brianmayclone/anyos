// The outer form of the functions that a pipeline starts with. The compiler makes
// ordinary C++ functions of them. A shell around each has one argument for every
// value that the graphics card provides, and says in metadata what it is.
#pragma once
#include <cstdint>
#include <string>
#include <vector>

namespace clang { class ASTContext; class FunctionDecl; class VarDecl; }
namespace llvm { class Module; }

namespace msl {
/// One value, whole or a member of a structure.
struct Piece {
  std::string what;                  ///< name of the attribute, such as "buffer" or "user"; empty without one
  std::vector<std::string> words;    ///< what follows it in parentheses
  std::vector<std::string> also;     ///< "flat", "centroid_perspective" and so on
  std::string name, type;            ///< in the source; the type as Metal calls it
  uint64_t offset = 0;               ///< in its structure
  char element = 'f';                ///< f real, i whole, u whole without sign, b truth
  unsigned bits = 32, count = 1;     ///< of an element, and how many
  bool absent = false;               ///< a function constant says that this specialization goes without it
};
enum class Form { Value, Pieces, Buffer, Group, Texture, Sampler, Table, Bundle };
struct Parameter {
  Form form = Form::Value; std::vector<Piece> pieces; uint64_t bytes = 0, align = 1; bool writes = false, pointer = false; int place = -1; std::string type;
  std::vector<Piece> pixel;  ///< members of an imageblock that are colours of the targets
  uint64_t offset = 0; std::vector<Parameter> members;  ///< of a structure or an array with textures, samplers and buffers in it
  std::string arguments;  ///< compiler layout of explicitly indexed argument buffer fields
  std::vector<std::string> children;  ///< child layout rows, keyed by their parent path
  template <class F> void leaves(F &&f, uint64_t at = 0) const { if (form != Form::Bundle) f(*this, at + offset); else for (const Parameter &m : members) m.leaves(f, at + offset); }
};
struct Entry {
  std::string stage, name, inner;    ///< `inner` is the C function that takes everything by address
  std::string call;    ///< its name with the namespaces it is in
  std::vector<Parameter> parameters; std::vector<Piece> results; uint64_t result_bytes = 0; bool returns = false, early = false;
};

/// Reads the declaration of a function. False with a reason in `error` if it cannot be started.
bool describe(clang::ASTContext &context, const clang::FunctionDecl &function, Entry &entry, std::string &error);
/// Reads the declaration of a function constant, `out.words` is its index. False if it is another variable.
bool constant(clang::ASTContext &context, const clang::VarDecl &variable, Piece &out);
/// Source of the function `entry.inner`.
std::string inner(const Entry &entry, const std::vector<std::string> &types, const std::string &result);
/// The parameter types as text for `inner`.
void spelled(clang::ASTContext &context, const clang::FunctionDecl &function, std::vector<std::string> &types, std::string &result);
/// Adds the shell to the finished module.
bool wrap(llvm::Module &module, const Entry &entry, std::string &error);
/// Gives every pointer the memory it leads to. All memory looks alike to the compiler.
void place(llvm::Module &module);
}  // namespace msl
