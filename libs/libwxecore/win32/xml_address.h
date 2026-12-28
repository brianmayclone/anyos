// SPDX-License-Identifier: MIT
// Documents are named by a path or by an address such as file:///C:/a.xml.
// Programs also write file:\\C:\a.xml.
#pragma once
enum { XML_ADDRESS_LIMIT = 520 };
u32 __stdcall PathCreateFromUrlW(const u16 *, u16 *, u32 *, u32);
static int xml_is_address(const u16 *name) {
    static const char scheme[] = "file:";
    for (u32 i = 0; i < 5; ++i)
        if (!name || (name[i] | (i < 4 ? 32 : 0)) != scheme[i]) return 0;
    return 1;
}
// The path in `room`, or the name itself when it is no address of a file. The
// path has its length in front like every BSTR, because the callers ask for it.
static const u16 *xml_path(const u16 *name, u16 room[XML_ADDRESS_LIMIT]) {
    u32 units = XML_ADDRESS_LIMIT - 2;
    if (!xml_is_address(name) || PathCreateFromUrlW(name, room + 2, &units, 0)) return name;
    room[0] = (u16)(units * 2);
    room[1] = 0;
    return room + 2;
}
