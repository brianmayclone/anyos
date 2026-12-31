// SPDX-License-Identifier: MIT
// Shared keyboard layout mapping for PE32 and PE32+.
#include "keyboard_caps.h"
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
  static const unsigned ids[] = {0x0409, 0x0407, 0x0807, 0x040c, 0x0415, 0x040a};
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

// The number of the layout with eight digits, the key of its entry in the
// registry.
int KEYBOARD(GetKeyboardLayoutNameW,4) GetKeyboardLayoutNameW(unsigned short *out) {
  if (!out) {
    SetLastError(87);
    return 0;
  }
  unsigned id = (unsigned)GetKeyboardLayout(0) & 0xffff;
  for (int i = 7; i >= 0; --i, id >>= 4) out[i] = L"0123456789ABCDEF"[id & 15];
  out[8] = 0;
  return 1;
}
int KEYBOARD(GetKeyboardLayoutNameA,4) GetKeyboardLayoutNameA(char *out) {
  unsigned short wide[9];
  if (!GetKeyboardLayoutNameW(out ? wide : 0)) return 0;
  for (int i = 0; i < 9; ++i) out[i] = (char)wide[i];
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
// Translate a single key with the caller's keyboard snapshot. The anyOS
// layouts provide stateless BMP characters, with Ctrl+Alt denoting AltGr.
int KEYBOARD(ToUnicodeEx,28) ToUnicodeEx(unsigned vk, unsigned scan, const unsigned char *state,
                                        unsigned short *out, int capacity, unsigned flags,
                                        uintptr_t layout) {
  if (!state || !out || capacity <= 0 || vk > 255) {
    SetLastError(87);
    return 0;
  }
  if ((scan & 0x8000) && !(flags & 2)) return 0;
  unsigned shift = state[0x10] >> 7;
  unsigned ctrl = state[0x11] >> 7;
  unsigned alt = state[0x12] >> 7;
  unsigned ch = 0;
  if (ctrl && !alt) {
    if (vk >= 'A' && vk <= 'Z') ch = vk - 'A' + 1;
    else if (vk == 13) ch = 10;
    else if (vk == 8) ch = 127;
    else if (vk == 27) ch = 27;
  } else if (vk == 8 || vk == 9 || vk == 13 || vk == 27 || vk == 32) {
    ch = vk;
  } else if (vk >= 0x60 && vk <= 0x69) {
    ch = '0' + vk - 0x60;
  } else if (vk >= 0x6a && vk <= 0x6f) {
    ch = "*+,-./"[vk - 0x6a];
  } else {
    if (!layout) layout = GetKeyboardLayout(0);
    if (wxe_caps_key((unsigned)layout, vk)) shift ^= state[0x14] & 1;
    unsigned key = vk | (shift << 8) | (ctrl && alt ? 0x600 : 0);
    for (unsigned i = 0; i < sizeof wxe_keys / sizeof wxe_keys[0]; i++) {
      if (wxe_keys[i].lang == (layout & 0xffff) && wxe_keys[i].vk == key) {
        ch = wxe_keys[i].ch;
        break;
      }
    }
  }
  if (!ch) return 0;
  out[0] = ch;
  return 1;
}

int KEYBOARD(ToUnicode,24) ToUnicode(unsigned vk, unsigned scan, const unsigned char *state,
                                    unsigned short *out, int capacity, unsigned flags) {
  return ToUnicodeEx(vk, scan, state, out, capacity, flags, 0);
}
#undef KEYBOARD
