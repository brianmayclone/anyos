// Compiles functions written in the Metal shading language to what ../metal/air.h reads.
#pragma once
#include <stddef.h>
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif

typedef struct MXESource {
  const char *text;             ///< the program
  const char *const *macros;    ///< name and value in turn, NULL ends the list
  uint32_t language;            ///< MTLLanguageVersion, 0 for the newest
  uint32_t precise;             ///< not zero: no fast mathematics
  const char *const *values;    ///< of function constants: name or "#INDEX" and a constant expression in turn, NULL ends the list; may be NULL
} MXESource;

typedef struct MXECompiled {
  void *code; size_t bytes;     ///< LLVM bitcode with all functions, NULL if it did not work
  char *functions;              ///< a line for each: "vertex NAME", "fragment NAME" or "kernel NAME", then "constant INDEX TYPE NAME" for function constants
  char *messages;               ///< errors and warnings of the compiler, NULL if there are none
} MXECompiled;

void mxe_msl_compile(const MXESource *source, MXECompiled *out);
void mxe_msl_free(MXECompiled *library);
#ifdef __cplusplus
}
#endif
