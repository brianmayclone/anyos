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

// The WXE layout table contains ordinary keyboard devices only. There
// is no installed input method engine, even for an unknown caller HKL.
int KEYBOARD(ImmIsIME,4) ImmIsIME(uintptr_t layout) {
  (void)layout;
  return 0;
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

#include "keyboard_tables.h"
short KEYBOARD(VkKeyScanExW,8) VkKeyScanExW(unsigned short ch, uintptr_t layout) {
  if (!layout) layout = GetKeyboardLayout(0);
  switch (ch) {
    case 8: case 9: case 13: case 27: case 32: return ch;
  }
  for (unsigned i = 0; i < sizeof wxe_keys / sizeof wxe_keys[0]; i++)
    if (wxe_keys[i].lang == (layout & 0xffff) && wxe_keys[i].ch == ch)
      return wxe_keys[i].vk;
  if (ch >= 1 && ch <= 26) return 0x200 | ('A' + ch - 1);
  return -1;
}

short KEYBOARD(VkKeyScanW,4) VkKeyScanW(unsigned short ch) {
  return VkKeyScanExW(ch, GetKeyboardLayout(0));
}
#undef KEYBOARD
