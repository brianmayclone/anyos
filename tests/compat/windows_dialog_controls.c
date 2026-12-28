// SPDX-License-Identifier: MIT
// The steps of Word before it shows its dialog to open a file: options with a
// selection of several files, a default extension and additional controls. The
// dialog itself is not shown. The exit code is the line of the first failure.
typedef unsigned char u8;
typedef unsigned short u16;
typedef unsigned int u32;
#define API __declspec(dllimport)
API void ExitProcess(u32);
API u32 CoInitializeEx(void *, u32);
API u32 CoCreateInstance(const void *, void *, u32, const void *, void **);
API void CoTaskMemFree(void *);
typedef struct { u32 a; u16 b, c; u8 d[8]; } Guid;
static const Guid open_class = {0xdc1c5a9c, 0xe88a, 0x4dde, {0xa5, 0xa1, 0x60, 0xf8, 0x2a, 0x20, 0xae, 0xf7}},
    save_class = {0xc0b4e2f3, 0xba21, 0x4773, {0x8d, 0xba, 0x33, 0x5e, 0xc9, 0x46, 0xeb, 0x8b}},
    dialog_id = {0x42f85136, 0xdb7e, 0x439c, {0x85, 0xf1, 0xe4, 0x07, 0x5d, 0x13, 0x5f, 0xc8}},
    custom_id = {0xe6fdd21a, 0x163f, 0x4975, {0x9c, 0x8c, 0xa6, 0x9f, 0x1b, 0xa3, 0x70, 0x34}};
#define CALL(o, slot, ...) ((u32 (*)())(*(void ***)(o))[slot])(o, ##__VA_ARGS__)
#define OK(x) do { if ((x) != 0) ExitProcess(__LINE__); } while (0)
#define FAILS(x) do { if (!((x) >> 31)) ExitProcess(__LINE__); } while (0)
#define IS(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
enum { OPTIONS = 9, GET_OPTIONS, EXTENSION = 22, MENU_OPEN = 3, MENU, BUTTON, COMBO, RADIO, CHECK, EDIT, SEPARATOR, LABEL,
       SET_LABEL, STATE, SET_STATE, TEXT, SET_TEXT, CHECKED, SET_CHECKED, ADD, REMOVE, REMOVE_ALL, ITEM_STATE,
       SET_ITEM_STATE, SELECTED, SET_SELECTED, GROUP, GROUP_END, PROMINENT, ITEM_TEXT };
static int same(const u16 *a, const u16 *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
static void controls(void *c) {
    u32 v = 9;
    int on = 9;
    u16 *text = (u16 *)1;
    OK(CALL(c, MENU_OPEN, 50));
    FAILS(CALL(c, MENU_OPEN, 50)); // a number once
    FAILS(CALL(c, SELECTED, 50, &v)); // no item yet
    OK(CALL(c, ADD, 50, 1, L"Open"));
    OK(CALL(c, ADD, 50, 2, L"Open read-only"));
    FAILS(CALL(c, ADD, 50, 2, L"Again"));
    FAILS(CALL(c, ADD, 51, 1, L"No such control"));
    OK(CALL(c, SELECTED, 50, &v));
    IS(v == 1); // the button itself
    OK(CALL(c, REMOVE, 50, 1));
    OK(CALL(c, SELECTED, 50, &v));
    IS(v == 2);

    OK(CALL(c, GROUP, 60, L"Group"));
    OK(CALL(c, COMBO, 61));
    OK(CALL(c, GROUP_END));
    OK(CALL(c, ADD, 61, 7, L"Seven"));
    OK(CALL(c, ADD, 61, 8, L"Eight"));
    FAILS(CALL(c, SELECTED, 61, &v));
    FAILS(CALL(c, SET_SELECTED, 61, 9));
    OK(CALL(c, SET_SELECTED, 61, 8));
    OK(CALL(c, SELECTED, 61, &v));
    IS(v == 8);
    OK(CALL(c, ITEM_STATE, 61, 8, &v));
    IS(v == 3);
    OK(CALL(c, SET_ITEM_STATE, 61, 8, 2));
    OK(CALL(c, ITEM_STATE, 61, 8, &v));
    IS(v == 2);
    OK(CALL(c, REMOVE_ALL, 61));
    FAILS(CALL(c, SELECTED, 61, &v));

    OK(CALL(c, CHECK, 70, L"Check", 1));
    OK(CALL(c, CHECKED, 70, &on));
    IS(on == 1);
    OK(CALL(c, SET_CHECKED, 70, 0));
    OK(CALL(c, CHECKED, 70, &on));
    IS(on == 0);
    FAILS(CALL(c, CHECKED, 61, &on));
    OK(CALL(c, EDIT, 71, L"first"));
    OK(CALL(c, SET_TEXT, 71, L"second"));
    OK(CALL(c, TEXT, 71, &text));
    IS(same(text, L"second"));
    CoTaskMemFree(text);
    FAILS(CALL(c, TEXT, 70, &text));
    IS(!text);
    OK(CALL(c, LABEL, 72, L"Text"));
    OK(CALL(c, SET_LABEL, 72, L"Other"));
    FAILS(CALL(c, SET_LABEL, 99, L"Other"));
    OK(CALL(c, STATE, 72, &v));
    IS(v == 3);
    OK(CALL(c, SET_STATE, 72, 0));
    OK(CALL(c, STATE, 72, &v));
    IS(v == 0);
    FAILS(CALL(c, STATE, 99, &v));
}
void mainCRTStartup(void) {
    OK(CoInitializeEx(0, 2));
    for (int save = 0; save < 2; ++save) {
        void *dialog = 0, *custom = 0, *back = 0;
        u32 options = 0;
        OK(CoCreateInstance(save ? &save_class : &open_class, 0, 1, &dialog_id, &dialog));
        if (!save) {
            OK(CALL(dialog, OPTIONS, 0x20001a00)); // Word: several files, must exist, no small dialog
            OK(CALL(dialog, GET_OPTIONS, &options));
            IS(options == 0x20001a00);
        }
        OK(CALL(dialog, EXTENSION, L"docx"));
        OK(CALL(dialog, 0, &custom_id, &custom));
        controls(custom);
        OK(CALL(custom, 0, &dialog_id, &back));
        IS(back == dialog);
        CALL(back, 2);
        CALL(custom, 2);
        IS(CALL(dialog, 2) == 0); // frees the controls too
    }
    ExitProcess(0);
}
