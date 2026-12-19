// The kernel maps the fixed system package at this bias. Support only
// x86-64 ELF shared objects with SysV hash and explicit PLT relocations.
#include <elf.h>
#define BASE 0x50000000UL
typedef void (*Create)(ANativeActivity *, void *, size_t);

static int matches(const char *s, const char *target, size_t remaining) {
  while (remaining--) {
    if (*s != *target)
      return 0;
    if (!*s)
      return 1;
    s++;
    target++;
  }
  return 0;
}
static uintptr_t resolve(const char *s, size_t left) {
#define BIND(api)                                                              \
  if (matches(s, #api, left))                                                  \
  return (uintptr_t)&api
  BIND(AInputQueue_getEvent);
  BIND(AInputQueue_finishEvent);
  BIND(AInputEvent_getType);
  BIND(AMotionEvent_getAction);
  BIND(AMotionEvent_getX);
  BIND(AMotionEvent_getY);
  BIND(ANativeWindow_lock);
  BIND(ANativeWindow_unlockAndPost);
  BIND(ANativeWindow_setBuffersGeometry);
  BIND(ALooper_pollOnce);
  BIND(AChoreographer_getInstance);
  BIND(AChoreographer_postFrameCallback);
  if (matches(s, "_ZNSt6chrono3_V212steady_clock3nowEv", left))
    return (uintptr_t)monotonic_ns;
  if (matches(s, "__android_log_print", left))
    return (uintptr_t)unsupported_log;
  if (matches(s, "vasprintf", left))
    return (uintptr_t)unsupported_format;
  if (matches(s, "android_set_abort_message", left))
    return (uintptr_t)abort_message;
  if (matches(s, "abort", left))
    return (uintptr_t)abort_activity;
#undef BIND
  return 0;
}

static int contains(const Elf64_Phdr *p, uintptr_t offset, size_t length) {
  return offset >= p->p_vaddr && length <= p->p_memsz &&
         offset - p->p_vaddr <= p->p_memsz - length;
}

static Create link_activity(void) {
  const Elf64_Ehdr *eh = (const void *)BASE;
  if (eh->e_phnum > 32 || eh->e_phentsize != sizeof(Elf64_Phdr) ||
      eh->e_phoff != sizeof(*eh))
    return 0;
  const Elf64_Phdr *ph = (const void *)(BASE + eh->e_phoff), *dynamic = 0,
                   *ro = 0, *rx = 0, *rw = 0;
  for (unsigned i = 0; i < eh->e_phnum; i++) {
    const Elf64_Phdr *p = &ph[i];
    if (p->p_type == PT_DYNAMIC)
      dynamic = p;
    if (p->p_type != PT_LOAD)
      continue;
    if (!p->p_vaddr && p->p_flags == PF_R)
      ro = p;
    if (p->p_flags == (PF_R | PF_X))
      rx = p;
  }
  if (!ro || !rx || !dynamic || dynamic->p_memsz > 4096)
    return 0;
  for (unsigned i = 0; i < eh->e_phnum; i++) {
    const Elf64_Phdr *p = &ph[i];
    if (p->p_type == PT_LOAD && p->p_flags == (PF_R | PF_W) &&
        contains(p, dynamic->p_vaddr, dynamic->p_memsz))
      rw = p;
  }
  if (!rw)
    return 0;
  const Elf64_Dyn *dyn = (const void *)(BASE + dynamic->p_vaddr);
  uintptr_t tags[24] = {0};
  for (unsigned i = 0; i < dynamic->p_memsz / sizeof(*dyn); i++) {
    uintptr_t tag = dyn[i].d_tag;
    if (!tag)
      break;
    if (tag < 24)
      tags[tag] = dyn[i].d_un.d_val;
  }
  if (tags[DT_PLTREL] != DT_RELA || tags[DT_SYMENT] != sizeof(Elf64_Sym) ||
      tags[DT_RELASZ] || tags[DT_RELSZ] || !tags[DT_HASH] ||
      !contains(ro, tags[DT_HASH], 8) ||
      !contains(ro, tags[DT_STRTAB], tags[DT_STRSZ]) ||
      !contains(ro, tags[DT_JMPREL], tags[DT_PLTRELSZ]) ||
      tags[DT_PLTRELSZ] % sizeof(Elf64_Rela))
    return 0;
  const unsigned count = ((const unsigned *)(BASE + tags[DT_HASH]))[1];
  if (count > 256 || !contains(ro, tags[DT_SYMTAB], count * sizeof(Elf64_Sym)))
    return 0;
  const Elf64_Sym *syms = (const void *)(BASE + tags[DT_SYMTAB]);
  const char *strings = (const void *)(BASE + tags[DT_STRTAB]);
  const Elf64_Rela *rel = (const void *)(BASE + tags[DT_JMPREL]);
  for (unsigned i = 0; i < tags[DT_PLTRELSZ] / sizeof(*rel); i++) {
    unsigned idx = ELF64_R_SYM(rel[i].r_info);
    if (idx >= count || ELF64_R_TYPE(rel[i].r_info) != R_X86_64_JUMP_SLOT ||
        rel[i].r_addend || !contains(rw, rel[i].r_offset, 8) ||
        rel[i].r_offset % 8 || syms[idx].st_shndx != SHN_UNDEF)
      return 0;
    unsigned name = syms[idx].st_name;
    if (name >= tags[DT_STRSZ])
      return 0;
    uintptr_t value = resolve(strings + name, tags[DT_STRSZ] - name);
    if (!value)
      return 0;
    *(uintptr_t *)(BASE + rel[i].r_offset) = value;
  }
  for (unsigned i = 1; i < count; i++) {
    unsigned name = syms[i].st_name;
    if (name < tags[DT_STRSZ] && syms[i].st_shndx != SHN_UNDEF &&
        ELF64_ST_TYPE(syms[i].st_info) == STT_FUNC &&
        contains(rx, syms[i].st_value, 1) &&
        matches(strings + name, "ANativeActivity_onCreate",
                tags[DT_STRSZ] - name))
      return (Create)(BASE + syms[i].st_value);
  }
  return 0;
}
