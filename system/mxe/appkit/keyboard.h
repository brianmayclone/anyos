// The same printable keys back AppKit events and the Carbon keyboard tables.
#pragma once
#import <AppKit/NSEvents.h>
#include "display.h"

enum { MXEPlain, MXEShifted, MXECapitals, MXEOption, MXEShiftOption, MXEControl, MXECommand, MXEKeyTables };

static inline unsigned carbon_modifiers(NSEventModifierFlags f) {
    return (f & NSEventModifierFlagCommand ? 1 : 0)
         | (f & NSEventModifierFlagShift ? 2 : 0)
         | (f & NSEventModifierFlagCapsLock ? 4 : 0)
         | (f & NSEventModifierFlagOption ? 8 : 0)
         | (f & NSEventModifierFlagControl ? 16 : 0);
}

// Carbon modifiers in the low byte, including the right-hand modifier keys.
static inline unsigned key_table(unsigned modifiers) {
    if (modifiers & 0x90) return MXEControl;
    if (modifiers & 0x48) return modifiers & 0x22 ? MXEShiftOption : MXEOption;
    if (modifiers & 1) return MXECommand;
    if (modifiers & 0x22) return MXEShifted;
    return modifiers & 4 ? MXECapitals : MXEPlain;
}

static inline UniChar layout_character(unsigned key, unsigned table) {
    if (key >= 128) return 0;
    UniChar low = MXEKeys.layer[0][key], high = MXEKeys.layer[1][key];
    UniChar c = low;
    switch (table) {
    case MXEShifted: c = high; break;
    case MXEOption: c = MXEKeys.layer[2][key]; break;
    case MXEShiftOption: c = MXEKeys.layer[3][key]; break;
    case MXECapitals:
        if (high && [[NSString stringWithCharacters:&high length:1]
                      isEqual:[[NSString stringWithCharacters:&low length:1] uppercaseString]]) c = high;
        break;
    case MXEControl:
        if (c >= '@' && c < 0x7f) return c & 31;
        break;
    }
    return c ? c : low;
}
