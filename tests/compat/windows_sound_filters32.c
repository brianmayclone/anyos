// SPDX-License-Identifier: MIT
// PE32: builds the way of an MP3 file from DirectShow filters, as Age of Empires III does:
// file, MPEG-1 splitter, DMO wrapper with the MP3 decoder, sound output. Expect exit 0 and "filters ok".
#include <stdint.h>
typedef uint32_t U;
typedef int64_t L;
typedef struct {
    void **vt;
} Object;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API U CreateFileW(const uint16_t *, U, U, void *, U, U, U);
API int WriteFile(U, const void *, U, U *, void *);
API U GetStdHandle(U);
API int CloseHandle(U);
API int DeleteFileW(const uint16_t *);
API U GetTempPathW(U, uint16_t *);
API U CoInitialize(void *);
API U CoCreateInstance(const U *, void *, U, const U *, void **);
API void CoTaskMemFree(void *);
#define M(o, n, ...) ((U(__stdcall *)(Object *, ##__VA_ARGS__))((o)->vt[n]))
static void say(const char *text, U n) {
    U done;
    WriteFile(GetStdHandle((U)-11), text, n, &done, 0);
}
static __declspec(noreturn) void fail(U line) {
    char text[] = "filters failed at 000\n";
    text[18] = (char)('0' + line / 100 % 10), text[19] = (char)('0' + line / 10 % 10), text[20] = (char)('0' + line % 10);
    say(text, sizeof text - 1);
    ExitProcess(line);
}
#define NEED(x) do { if (!(x)) fail(__LINE__); } while (0)
#define OK(x) NEED((x) == 0)
void *memset(void *p, int v, unsigned n) { for (char *c = p; n--;) *c++ = (char)v; return p; }
void *memcpy(void *p, const void *q, unsigned n) { const char *s = q; for (char *c = p; n--;) *c++ = *s++; return p; }
__asm__(".section .rdata,\"dr\"\n.globl _tone\n.globl _tone_end\n_tone: .incbin \"tone.mp3\"\n_tone_end: .byte 0\n.text");
extern const uint8_t tone[], tone_end[];

#define DS(a) {a, 0x11ce0ad4, 0x20003ab0, 0x70a70baf}
static const U graph_class[] = {0xe436ebb3, 0x11ce524f, 0x2000539f, 0x70a70baf};
static const U graph_iid[] = DS(0x56a868a9), control_iid[] = DS(0x56a868b1), event_iid[] = DS(0x56a868c0);
static const U base_iid[] = DS(0x56a86895);
static const U seek_iid[] = {0x36b73880, 0x11cfc2c8, 0x8000468b, 0x60ef6c5f};
static const U wrapper_class[] = {0x94297043, 0x4dfdbd82, 0x7781deb0, 0x206d9c73};
static const U wrapper_iid[] = {0x52d6f586, 0x48249f0f, 0x2ce3c88f, 0xc23049a0};
static const U splitter_class[] = {0x336475d0, 0x11ce942a, 0xaa0070a8, 0xb5ea2f00};
static const U mp3_decoder[] = {0xbbeea841, 0x4f520a63, 0xb3a9aba7, 0x8ad34ea8};
static const U other_decoder[] = {0x2eeb4adf, 0x4ef24578, 0xee78bca1, 0x2ec41ed1};
static const U audio_decoders[] = {0x57f2db8b, 0x4513e6bb, 0xd2dc439d, 0x253159a6};

// The only pin of a direction that nothing is connected to
static Object *open_pin(Object *filter, U direction) {
    Object *pins, *pin, *found = 0, *peer;
    U n, way;
    OK(M(filter, 10, Object **)(filter, &pins));
    while (!M(pins, 3, U, Object **, U *)(pins, 1, &pin, &n)) {
        OK(M(pin, 9, U *)(pin, &way));
        U joined = !M(pin, 6, Object **)(pin, &peer);
        if (joined) M(peer, 2)(peer);
        if (way == direction && !joined) found = pin;
        else M(pin, 2)(pin);
    }
    M(pins, 2)(pins);
    return found;
}
static void tag_of(Object *pin, U *tag, U *rate) {
    Object *types;
    U n, *type;
    OK(M(pin, 12, Object **)(pin, &types));
    OK(M(types, 3, U, U **, U *)(types, 1, &type, &n));
    NEED(n == 1 && type[0] == 0x73647561 && type[16] >= 18);
    *tag = *(uint16_t *)type[17];
    *rate = ((U *)type[17])[1];
    CoTaskMemFree((void *)type[17]);
    CoTaskMemFree(type);
    M(types, 2)(types);
}

void mainCRTStartup(void) {
    static uint16_t path[300];
    const char *name = "filters.mp3";
    U n = GetTempPathW(280, path), done, h, tag, rate, code = 0;
    do path[n++] = (uint8_t)*name; while (*name++);
    h = CreateFileW(path, 0x40000000, 0, 0, 2, 0, 0);
    NEED(h != UINT32_MAX && WriteFile(h, tone, (U)(tone_end - tone), &done, 0));
    CloseHandle(h);
    NEED(CoInitialize(0) <= 1);

    // The wrapper without a decoder has no pins. A decoder that is not installed is refused.
    Object *decoder, *wrapper, *pins, *graph, *control, *event, *seek, *source, *splitter, *out, *in;
    OK(CoCreateInstance(wrapper_class, 0, 1, base_iid, (void **)&decoder));
    OK(M(decoder, 0, const U *, Object **)(decoder, wrapper_iid, &wrapper));
    OK(M(decoder, 10, Object **)(decoder, &pins));
    NEED(M(pins, 3, U, Object **, U *)(pins, 1, &in, &n) == 1 && !n);
    M(pins, 2)(pins);
    NEED(M(wrapper, 3, const U *, const U *)(wrapper, other_decoder, audio_decoders) >> 31);
    OK(M(wrapper, 3, const U *, const U *)(wrapper, mp3_decoder, audio_decoders));
    M(wrapper, 2)(wrapper);

    OK(CoCreateInstance(graph_class, 0, 3, graph_iid, (void **)&graph));
    OK(M(graph, 0, const U *, Object **)(graph, control_iid, &control));
    OK(M(graph, 0, const U *, Object **)(graph, event_iid, &event));
    OK(M(graph, 0, const U *, Object **)(graph, seek_iid, &seek));
    static const uint16_t decoder_name[] = {'M', 'P', '3', 0}, source_name[] = {'F', 0};
    OK(M(graph, 3, Object *, const uint16_t *)(graph, decoder, decoder_name));
    OK(CoCreateInstance(splitter_class, 0, 1, base_iid, (void **)&splitter));
    OK(M(graph, 3, Object *, const uint16_t *)(graph, splitter, 0));
    source = graph;
    static const uint16_t missing[] = {'c', ':', '\\', 'n', 'o', 'n', 'e', '.', 'm', 'p', '3', 0};
    NEED(M(graph, 14, const uint16_t *, const uint16_t *, Object **)(graph, missing, source_name, &source) >> 31 && !source);
    OK(M(graph, 14, const uint16_t *, const uint16_t *, Object **)(graph, path, source_name, &source));
    Object *same = 0;
    OK(M(graph, 6, const uint16_t *, Object **)(graph, decoder_name, &same));
    NEED(same == decoder);
    M(same, 2)(same);

    NEED((out = open_pin(source, 1)) && (in = open_pin(splitter, 0)) && !open_pin(splitter, 1));
    OK(M(graph, 11, Object *, Object *)(graph, out, in));
    M(out, 2)(out), M(in, 2)(in);
    NEED((out = open_pin(splitter, 1)) && (in = open_pin(decoder, 0)));
    tag_of(out, &tag, &rate);
    NEED(tag == 0x55 && rate >= 8000);
    OK(M(graph, 7, Object *, Object *, void *)(graph, out, in, 0));
    M(out, 2)(out), M(in, 2)(in);
    NEED((out = open_pin(decoder, 1)));
    tag_of(out, &tag, &rate);
    NEED(tag == 1 && rate >= 8000);
    OK(M(graph, 12, Object *)(graph, out));
    M(out, 2)(out);

    // The graph plays the two seconds of the file and tells their end.
    L length = 0;
    OK(M(seek, 10, L *)(seek, &length));
    NEED(length >= 20000000 && length < 20900000);
    NEED(M(control, 7)(control) <= 1);
    OK(M(event, 9, U, U *)(event, 5000, &code));
    NEED(code == 1);
    OK(M(control, 9)(control));

    // A way that does not fit leaves nothing connected.
    static const U parser_class[] = {0xd51bd5a1, 0x11cf7548, 0x800020a5, 0x8af57ec7};
    static const U pins_iid[] = DS(0x56a86892), filters_iid[] = DS(0x56a86893);
    Object *parser, *list, *wrong;
    NEED((out = open_pin(source, 1)) == 0);
    OK(M(graph, 4, Object *)(graph, source));
    OK(M(graph, 4, Object *)(graph, splitter));
    OK(M(graph, 3, Object *, const uint16_t *)(graph, source, 0));
    OK(M(graph, 3, Object *, const uint16_t *)(graph, splitter, 0));
    OK(CoCreateInstance(parser_class, 0, 1, base_iid, (void **)&parser));
    OK(M(graph, 3, Object *, const uint16_t *)(graph, parser, 0));
    NEED((out = open_pin(source, 1)) && (in = open_pin(parser, 0)));
    NEED(M(graph, 11, Object *, Object *)(graph, out, in) == 0x80040217u);
    M(out, 2)(out), M(in, 2)(in);
    NEED((in = open_pin(decoder, 0)));
    M(in, 2)(in);
    NEED((in = open_pin(splitter, 0)));
    M(in, 2)(in);
    OK(M(graph, 4, Object *)(graph, parser));
    NEED(M(parser, 2)(parser) == 0);
    // Neither does a file that is gone, and the way can be made again.
    DeleteFileW(path);
    NEED((out = open_pin(source, 1)) && M(graph, 12, Object *)(graph, out) >> 31);
    NEED((in = open_pin(splitter, 0)));
    M(in, 2)(in);
    h = CreateFileW(path, 0x40000000, 0, 0, 2, 0, 0);
    NEED(h != UINT32_MAX && WriteFile(h, tone, (U)(tone_end - tone), &done, 0));
    CloseHandle(h);
    OK(M(graph, 12, Object *)(graph, out));
    M(out, 2)(out);
    // The splitter still leads to its decoder, so the source does not get to another one and stays free.
    Object *second;
    OK(CoCreateInstance(wrapper_class, 0, 1, base_iid, (void **)&second));
    OK(M(second, 0, const U *, Object **)(second, wrapper_iid, &wrapper));
    OK(M(wrapper, 3, const U *, const U *)(wrapper, mp3_decoder, audio_decoders));
    M(wrapper, 2)(wrapper);
    OK(M(graph, 3, Object *, const uint16_t *)(graph, second, 0));
    NEED((in = open_pin(splitter, 0)) == 0 && !M(source, 10, Object **)(source, &pins));
    OK(M(pins, 3, U, Object **, U *)(pins, 1, &out, &n));
    M(pins, 2)(pins);
    OK(M(out, 6, Object **)(out, &in));
    OK(M(graph, 9, Object *)(graph, out));
    NEED(M(graph, 9, Object *)(graph, in) <= 1);
    M(out, 2)(out), M(in, 2)(in);
    NEED((out = open_pin(source, 1)) && (in = open_pin(second, 0)));
    NEED(M(graph, 11, Object *, Object *)(graph, out, in) >> 31);
    M(out, 2)(out), M(in, 2)(in);
    NEED((out = open_pin(source, 1)) && (in = open_pin(splitter, 0)));
    M(in, 2)(in);
    NEED((in = open_pin(second, 0)));
    M(in, 2)(in);
    OK(M(graph, 4, Object *)(graph, second));
    NEED(M(second, 2)(second) == 0);
    OK(M(graph, 12, Object *)(graph, out));
    M(out, 2)(out);
    // A list of filters is no list of pins.
    OK(M(graph, 5, Object **)(graph, &list));
    NEED(M(list, 0, const U *, Object **)(list, pins_iid, &wrong) == 0x80004002u);
    OK(M(list, 0, const U *, Object **)(list, filters_iid, &wrong));
    M(wrong, 2)(wrong), M(list, 2)(list);

    // Another file with the same decoder, connected by the graph
    OK(M(graph, 4, Object *)(graph, source));
    M(source, 2)(source);
    OK(M(graph, 4, Object *)(graph, splitter));
    NEED(M(splitter, 2)(splitter) == 0);
    OK(M(graph, 14, const uint16_t *, const uint16_t *, Object **)(graph, path, source_name, &source));
    NEED((out = open_pin(source, 1)));
    OK(M(graph, 12, Object *)(graph, out));
    M(out, 2)(out);
    NEED(!open_pin(decoder, 0) && M(control, 7)(control) <= 1);
    M(source, 2)(source), M(control, 2)(control), M(event, 2)(event), M(seek, 2)(seek);
    NEED(M(graph, 2)(graph) == 0);
    NEED(M(decoder, 2)(decoder) == 0);
    DeleteFileW(path);
    say("filters ok\n", 11);
    ExitProcess(0);
}
