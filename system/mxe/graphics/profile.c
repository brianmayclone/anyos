// ICC profiles of the colour spaces with a name, computed from the numbers of
// their standards: where red, green, blue and white are, and the curve. Layout
// as in ICC.1:2010 (version 4).
#include "cg.h"

typedef struct { const char *name, *title; double red[2], green[2], blue[2], white[2], curve[5]; } Known;
#define D65 {.3127, .3290}
#define SRGB {2.4, 1 / 1.055, .055 / 1.055, 1 / 12.92, .04045}
#define VIDEO {1 / .45, 1 / 1.099, .099 / 1.099, 1 / 4.5, .081}
#define POWER(g) {g, 1, 0, 0, 0}
#define RED709 {.64, .33}, {.30, .60}, {.15, .06}
#define REDP3 {.680, .320}, {.265, .690}, {.150, .060}
#define RED2020 {.708, .292}, {.170, .797}, {.131, .046}
static const Known known[] = {
  {"SRGB", "sRGB", RED709, D65, SRGB}, {"ExtendedSRGB", "sRGB", RED709, D65, SRGB}, {"GenericRGB", "sRGB", RED709, D65, SRGB},
  {"LinearSRGB", "sRGB, linear", RED709, D65, POWER(1)}, {"ExtendedLinearSRGB", "sRGB, linear", RED709, D65, POWER(1)}, {"GenericRGBLinear", "sRGB, linear", RED709, D65, POWER(1)},
  {"AdobeRGB1998", "RGB of 1998, wide", {.64, .33}, {.21, .71}, {.15, .06}, D65, POWER(563 / 256.)},
  {"DisplayP3", "P3 for displays", REDP3, D65, SRGB}, {"ExtendedDisplayP3", "P3 for displays", REDP3, D65, SRGB},
  {"LinearDisplayP3", "P3, linear", REDP3, D65, POWER(1)}, {"ExtendedLinearDisplayP3", "P3, linear", REDP3, D65, POWER(1)}, {"DCIP3", "P3 for cinemas", REDP3, {.314, .351}, POWER(2.6)},
  {"ITUR_709", "ITU-R BT.709", RED709, D65, VIDEO}, {"ITUR_2020", "ITU-R BT.2020", RED2020, D65, VIDEO}, {"ExtendedITUR_2020", "ITU-R BT.2020", RED2020, D65, VIDEO}, {"ITUR_2020_sRGBGamma", "ITU-R BT.2020, sRGB curve", RED2020, D65, SRGB},
  {"LinearITUR_2020", "ITU-R BT.2020, linear", RED2020, D65, POWER(1)}, {"ExtendedLinearITUR_2020", "ITU-R BT.2020, linear", RED2020, D65, POWER(1)},
  {"ROMMRGB", "ROMM RGB", {.7347, .2653}, {.1596, .8404}, {.0366, .0001}, {.3457, .3585}, {1.8, 1, 0, 1 / 16., .03125}},
  {"ACESCGLinear", "ACEScg", {.713, .293}, {.165, .830}, {.128, .044}, {.32168, .33767}, POWER(1)},
  // Gray: only the curve counts.
  {"GenericGray", "Gray", {0}, {0}, {0}, D65, POWER(2.2)}, {"GenericGrayGamma2_2", "Gray", {0}, {0}, {0}, D65, POWER(2.2)}, {"ExtendedGray", "Gray", {0}, {0}, {0}, D65, POWER(2.2)},
  {"LinearGray", "Gray, linear", {0}, {0}, {0}, D65, POWER(1)}, {"ExtendedLinearGray", "Gray, linear", {0}, {0}, {0}, D65, POWER(1)},
};
static const double D50[3] = {.9642, 1, .8249};

typedef struct { double m[3][3]; } Matrix;
static Matrix times(Matrix a, Matrix b) { Matrix o = {}; for (int i = 0; i < 3; i++) for (int j = 0; j < 3; j++) for (int k = 0; k < 3; k++) o.m[i][j] += a.m[i][k] * b.m[k][j]; return o; }
static Matrix inverse(Matrix a) {
  Matrix o; double d = 0;
  for (int i = 0; i < 3; i++) for (int j = 0; j < 3; j++) { const int p = (j + 1) % 3, q = (j + 2) % 3, r = (i + 1) % 3, s = (i + 2) % 3; o.m[i][j] = a.m[p][r] * a.m[q][s] - a.m[p][s] * a.m[q][r]; }
  for (int k = 0; k < 3; k++) d += a.m[0][k] * o.m[k][0];
  for (int i = 0; i < 9; i++) o.m[i / 3][i % 3] /= d;
  return o;
}
static void apply(Matrix a, const double *v, double *o) { for (int i = 0; i < 3; i++) o[i] = a.m[i][0] * v[0] + a.m[i][1] * v[1] + a.m[i][2] * v[2]; }
static void light(const double *xy, double *o) { o[0] = xy[0] / xy[1]; o[1] = 1; o[2] = (1 - xy[0] - xy[1]) / xy[1]; }
// From this white to that of a profile, after Bradford.
static Matrix adapt(const double *white) {
  const Matrix b = {{{.8951, .2664, -.1614}, {-.7502, 1.7135, .0367}, {.0389, -.0685, 1.0296}}}; double from[3], to[3]; apply(b, white, from); apply(b, D50, to);
  Matrix s = {}; for (int i = 0; i < 3; i++) s.m[i][i] = to[i] / from[i];
  return times(inverse(b), times(s, b));
}

static void put(CFMutableDataRef d, const void *p, size_t n) { CFDataAppendBytes(d, p, (CFIndex)n); }
static void number(CFMutableDataRef d, uint32_t v) { v = CFSwapInt32HostToBig(v); put(d, &v, 4); }
static void fixed(CFMutableDataRef d, double v) { number(d, (uint32_t)(int32_t)lround(v * 65536)); }
static void text(CFMutableDataRef d, const char *s) {
  const size_t n = strlen(s); put(d, "mluc\0\0\0", 8); number(d, 1); number(d, 12); put(d, "enUS", 4); number(d, (uint32_t)n * 2); number(d, 28);
  for (size_t i = 0; i < n; i++) put(d, (char[]){0, s[i]}, 2);
}
static void place(CFMutableDataRef d, const double *v) { put(d, "XYZ \0\0\0", 8); for (int i = 0; i < 3; i++) fixed(d, v[i]); }

CFDataRef MXEProfileOf(CFStringRef name, bool gray) {
  char s[64]; if (!name || !CFStringGetCString(name, s, sizeof s, kCFStringEncodingUTF8) || strncmp(s, "kCGColorSpace", 13)) return NULL;
  const Known *k = NULL; for (size_t i = 0; i < sizeof known / sizeof *known; i++) if (!strcmp(known[i].name, s + 13)) k = &known[i];
  if (!k || gray != !k->red[1]) return NULL;
  double white[3]; light(k->white, white); const Matrix change = adapt(white); double colors[3][3] = {};
  if (!gray) {
    const double *at[] = {k->red, k->green, k->blue}; Matrix m; for (int c = 0; c < 3; c++) { double v[3]; light(at[c], v); for (int i = 0; i < 3; i++) m.m[i][c] = v[i]; }
    double share[3]; apply(inverse(m), white, share);
    for (int c = 0; c < 3; c++) { double v[3]; for (int i = 0; i < 3; i++) v[i] = m.m[i][c] * share[c]; apply(change, v, colors[c]); }
  }
  // What the tags hold. The three curves are one.
  CFMutableDataRef body = CFDataCreateMutable(NULL, 0); struct { char tag[5]; uint32_t at, size; } tags[10]; uint32_t n = 0; const uint32_t start = 128 + 4 + (gray ? 5 : 10) * 12;
#define TAG(name, ...) do { while (CFDataGetLength(body) & 3) put(body, "", 1); memcpy(tags[n].tag, name, 5); tags[n].at = (uint32_t)CFDataGetLength(body); __VA_ARGS__; tags[n].size = (uint32_t)CFDataGetLength(body) - tags[n].at; n++; } while (0)
  TAG("desc", text(body, k->title)); TAG("cprt", text(body, "No copyright, use freely")); TAG("wtpt", place(body, D50));
  TAG("chad", put(body, "sf32\0\0\0", 8); for (int i = 0; i < 9; i++) fixed(body, change.m[i / 3][i % 3]));
  if (!gray) { TAG("rXYZ", place(body, colors[0])); TAG("gXYZ", place(body, colors[1])); TAG("bXYZ", place(body, colors[2])); }
  TAG("rTRC", put(body, "para\0\0\0", 8); const bool plain = !k->curve[3]; put(body, (char[]){0, plain ? 0 : 3, 0, 0}, 4); for (int i = 0; i < (plain ? 1 : 5); i++) fixed(body, k->curve[i]));
  if (gray) memcpy(tags[n - 1].tag, "kTRC", 5); else for (int c = 1; c < 3; c++) { tags[n] = tags[n - 1]; tags[n++].tag[0] = " gb"[c]; }
  while (CFDataGetLength(body) & 3) put(body, "", 1);

  CFMutableDataRef d = CFDataCreateMutable(NULL, 0); static const uint8_t none[44];
  number(d, start + (uint32_t)CFDataGetLength(body)); number(d, 0); number(d, 0x04300000); put(d, gray ? "mntrGRAYXYZ " : "mntrRGB XYZ ", 12);
  put(d, (uint8_t[]){0x07, 0xea, 0, 1, 0, 1, 0, 0, 0, 0, 0, 0}, 12); put(d, "acsp", 4); put(d, none, 28); for (int i = 0; i < 3; i++) fixed(d, D50[i]); put(d, none, 44); put(d, none, 4);
  number(d, n); for (uint32_t i = 0; i < n; i++) { put(d, tags[i].tag, 4); number(d, start + tags[i].at); number(d, tags[i].size); }
  put(d, CFDataGetBytePtr(body), (size_t)CFDataGetLength(body)); CFRelease(body);
  return d;
}
