// SPDX-License-Identifier: MIT
u32 WIN(RtlNtStatusToDosError, 4) RtlNtStatusToDosError(u32 status) {
    if (!status || (status & 0x20000000u)) return status; // Customer status.
    if ((status >> 28) == 0xd) status &= ~0x10000000u;
    if ((status >> 16) == 0xc007 || (status >> 16) == 0x8007)
        return status & 0xffff;
    switch (status) {
    case 0x00000102: return 1460;
    case 0x00000103: return 997;
    case 0x80000005: return 234;
    case 0x80000006: return 18;
    case 0x8000001a: return 259;
    case 0xc0000001: return 31;
    case 0xc0000002: return 1;
    case 0xc0000004: return 24;
    case 0xc0000005: return 998;
    case 0xc0000008: return 6;
    case 0xc000000d: return 87;
    case 0xc000000f: case 0xc0000034: return 2;
    case 0xc0000010: return 1;
    case 0xc0000011: return 38;
    case 0xc0000017: return 8;
    case 0xc0000018: return 487;
    case 0xc0000022: case 0xc0000121: return 5;
    case 0xc0000024: return 6;
    case 0xc0000023: return 122;
    case 0xc0000033: return 123;
    case 0xc0000035: return 183;
    case 0xc000003a: return 3;
    case 0xc0000043: return 32;
    case 0xc0000054: case 0xc0000055: return 33;
    case 0xc0000056: return 5;
    case 0xc0000061: return 1314;
    case 0xc000007f: return 112;
    case 0xc000009a: return 1450;
    case 0xc00000a2: return 19;
    case 0xc00000a3: return 21;
    // States of named pipes
    case 0xc00000ab: case 0xc00000ac: case 0xc00000ae: return 231;
    case 0xc00000ad: return 230;
    case 0xc00000b0: return 233;
    case 0xc00000b1: return 232;
    case 0xc00000b2: return 535;
    case 0xc00000b3: return 536;
    case 0xc00000b4: return 230;
    case 0xc00000b5: return 121;
    case 0xc00000ba: return 5;
    case 0xc00000bb: return 50;
    case 0xc0000101: return 145;
    case 0xc0000103: return 267;
    case 0xc0000106: return 206;
    case 0xc0000120: return 995;
    case 0xc0000135: return 126;
    case 0xc0000139: return 127;
    case 0xc000014b: return 109;
    case 0xc000017c: return 1018;
    case 0xc0000181: return 1021;
    case 0xc0000185: return 1117;
    case 0xc0000225: return 1168;
    case 0xc0000604: return 1655;
    default: return 317; // ERROR_MR_MID_NOT_FOUND
    }
}
// The same without a note in the thread, which we never leave anyway.
u32 WIN(RtlNtStatusToDosErrorNoTeb, 4) RtlNtStatusToDosErrorNoTeb(u32 status) { return RtlNtStatusToDosError(status); }
