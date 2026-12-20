// The ANSI range is limited to one byte per character. TEXTMETRICA
// shares the eleven LONGs with TEXTMETRICW but the four WCHARs become bytes.
typedef struct {
    int height, ascent, descent, internal, external, average, maximum, weight, overhang, aspect_x, aspect_y;
    unsigned char first, last, fallback, space, italic, underlined, struck, family, charset, pad[3];
} TextMetricsA;
_Static_assert(sizeof(TextMetricsA) == 56, "TEXTMETRICA layout");

#ifdef _M_IX86
int WIN(GetTextMetricsA, 8) GetTextMetricsA(u32 dc, TextMetricsA *out) {
#else
EXPORT int GetTextMetricsA(Handle dc, TextMetricsA *out) {
#endif
    TextMetrics m;
    if (!out || !GetTextMetricsW(dc, &m))
        return 0;
    *out = (TextMetricsA){m.height, m.ascent, m.descent, m.internal, m.external,
                         m.average, m.maximum, m.weight, m.overhang, m.aspect_x, m.aspect_y,
                         m.first, m.last > 255 ? 255 : m.last, m.fallback, m.space,
                         m.italic, m.underlined, m.struck, m.family, m.charset, {0}};
    return 1;
}
