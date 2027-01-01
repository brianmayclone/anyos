// SPDX-License-Identifier: MIT
// Shared by ToUnicodeEx and the character tables of the layout DLLs.
static inline int wxe_caps_key(unsigned language, unsigned key) {
    if (key >= 'A' && key <= 'Z') return 1;
    // Spanish ISO has the letter pairs ñ/Ñ and ç/Ç on OEM keys.
    return (language & 0xffff) == 0x040a && (key == 0xc0 || key == 0xbf);
}
