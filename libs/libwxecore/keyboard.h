// SPDX-License-Identifier: MIT
// Shared keyboard layout mapping for PE32 and PE32+.
#ifdef _M_IX86
#define KEYBOARD(name,bytes) WIN(name,bytes)
static u32 WxeKeyboardLayout(void) {return wxe_call(0x2a5,0,0,0,0);}
u32 __stdcall GetCurrentThreadId(void);
#else
#define KEYBOARD(name,bytes) EXPORT
IMPORT unsigned WxeKeyboardLayout(void);
IMPORT unsigned GetCurrentThreadId(void);
#endif

// anyOS has one active global layout. The other compiled layouts are
// available for selection but are not simultaneously active input locales.
uintptr_t KEYBOARD(GetKeyboardLayout,4) GetKeyboardLayout(unsigned thread) {
  if (thread && thread != GetCurrentThreadId()) {
    SetLastError(50);
    return 0;
  }
  // LayoutId in kernel/src/drivers/input/layout. HKL carries LANGID in
  // its low word. Use that same ID as the device for a standard layout.
  static const unsigned ids[] = {0x0409, 0x0407, 0x0807, 0x040c, 0x0415};
  unsigned index = WxeKeyboardLayout();
  if (index >= sizeof ids / sizeof ids[0]) {
    SetLastError(50);
    return 0;
  }
  return ids[index] * 0x10001u;
}

int KEYBOARD(GetKeyboardLayoutList,8) GetKeyboardLayoutList(int count, uintptr_t *layouts) {
  if (count < 0 || (count && !layouts)) {
    SetLastError(87);
    return 0;
  }
  uintptr_t layout = GetKeyboardLayout(0);
  if (!layout) return 0;
  if (count) layouts[0] = layout;
  return 1;
}

#undef KEYBOARD
