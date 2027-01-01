// SPDX-License-Identifier: MIT
// A choice returns a one-based index. 255 is reserved for errors.
static U choice(U argc, const W **argv) {
    const W *usage = L"choice [/c keys] [/n] [/cs] [/t seconds /d key] [/m prompt]\r\n";
    const W *keys = L"YN", *prompt = 0, *fallback = 0;
    U timeout_ms = UINT32_MAX, selected = 0, count = 0;
    int hide = 0, sensitive = 0, custom = 0;
    if (argc == 1 && eq(argv[0], L"/?")) return out(usage) ? 0 : 255;
    for (U i = 0; i < argc; ++i) {
        const W *flag = argv[i];
        if (eq(flag,L"/n") && !hide) hide = 1;
        else if (eq(flag,L"/cs") && !sensitive) sensitive = 1;
        else if (++i >= argc) goto bad;
        else if (eq(flag,L"/c") && !custom) keys = argv[i], custom = 1;
        else if (eq(flag,L"/m") && !prompt) prompt = argv[i];
        else if (eq(flag,L"/d") && !fallback) fallback = argv[i];
        else if (eq(flag,L"/t") && timeout_ms == UINT32_MAX && number(argv[i],9999,&timeout_ms)) timeout_ms *= 1000;
        else goto bad;
    }
    if (!*keys || !!fallback != (timeout_ms != UINT32_MAX) || (fallback && (!*fallback || fallback[1]))) goto bad;
    for (; keys[count]; ++count) {
        W c = keys[count];
        if (count >= 254 || !((lower(c) >= 'a' && lower(c) <= 'z') || (c >= '0' && c <= '9'))) goto bad;
        for (U j = 0; j < count; ++j)
            if (sensitive ? keys[j] == c : lower(keys[j]) == lower(c)) goto bad;
        if (fallback && (sensitive ? *fallback == c : lower(*fallback) == lower(c))) selected = count + 1;
    }
    if (fallback && !selected) goto bad;
    if (prompt) out(prompt), out(L" ");
    if (!hide) {
        out(L"[");
        for (U i = 0; i < count; ++i) {
            W c[2] = {keys[i],0};
            if (i) out(L",");
            out(c);
        }
        out(L"]?");
    }
    U start = GetTickCount();
    while (timeout_ms == UINT32_MAX || GetTickCount() - start < timeout_ms) {
        int key = keypress();
        if (key < 0) return 255;
        if (key == 3) return 0;
        if (key && key <= 65535) for (U i = 0; i < count; ++i) {
            if (sensitive ? keys[i] == key : lower(keys[i]) == lower((W)key)) {
                selected = i + 1;
                goto done;
            }
        }
        Sleep(10);
    }
done:;
    W response[4] = {keys[selected - 1], '\r', '\n', 0};
    out(response);
    return selected;
bad:
    error(usage);
    return 255;
}
