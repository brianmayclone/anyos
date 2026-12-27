// Fourier transforms of 2, 3, 5 and their products, for the type of numbers that `Number` and `Pair` name.
// Nothing is scaled, except that a forward transform of real numbers gives twice the sum.
// Included once by the file for single and once by that for double precision.
enum { FORWARD = 1, INVERSE = -1 };
typedef struct { Count length; Pair *turns; } Plan;  // all roots of one
static Plan *plan(Count n) { Plan *p = malloc(sizeof *p); p->length = n; p->turns = malloc((n ? n : 1) * sizeof *p->turns); for (Count i = 0; i < n; i++) { double w = -2 * M_PI * (double)i / (double)n; p->turns[i] = (Pair){(Number)cos(w), (Number)sin(w)}; } return p; }
static void forget(Plan *p) { if (p) { free(p->turns); free(p); } }
static inline Pair times(Pair a, Pair b) { return (Pair){a.real * b.real - a.imag * b.imag, a.real * b.imag + a.imag * b.real}; }
// `n` numbers that are `far` apart become their transform, one after the other. `step` leads to the next root for this length.
static void transform(const Plan *p, const Pair *in, Pair *out, Count n, Count far, Count step, int way) {
  if (n == 1) { *out = *in; return; } Count f = n % 4 == 0 ? 4 : n % 2 == 0 ? 2 : n % 3 == 0 ? 3 : n % 5 == 0 ? 5 : n, m = n / f; for (Count k = 0; k < f; k++) transform(p, in + k * far, out + k * m, m, far * f, step * f, way);
  Number s = (Number)way; Pair v[f];
  for (Count i = 0; i < m; i++) {
    for (Count k = 0; k < f; k++) { Pair t = p->turns[i * k * step]; t.imag *= s; v[k] = times(out[k * m + i], t); }
    if (f == 2) { out[i] = (Pair){v[0].real + v[1].real, v[0].imag + v[1].imag}; out[i + m] = (Pair){v[0].real - v[1].real, v[0].imag - v[1].imag}; }
    else if (f == 4) {
      Pair a = {v[0].real + v[2].real, v[0].imag + v[2].imag}, b = {v[0].real - v[2].real, v[0].imag - v[2].imag}, c = {v[1].real + v[3].real, v[1].imag + v[3].imag}, d = {s * (v[1].imag - v[3].imag), s * (v[3].real - v[1].real)};
      out[i] = (Pair){a.real + c.real, a.imag + c.imag}; out[i + m] = (Pair){b.real + d.real, b.imag + d.imag}; out[i + 2 * m] = (Pair){a.real - c.real, a.imag - c.imag}; out[i + 3 * m] = (Pair){b.real - d.real, b.imag - d.imag};
    } else for (Count k = 0; k < f; k++) { Pair t = v[0]; for (Count j = 1; j < f; j++) { Pair w = p->turns[j * k % f * m * step]; w.imag *= s; w = times(v[j], w); t.real += w.real; t.imag += w.imag; } out[k * m + i] = t; }
  }
}
#define ROOM 1024
static void complex(const Plan *p, Count n, const Number *re, const Number *im, Stride s, Number *to_re, Number *to_im, Stride t, int way) {
  Pair near[2 * ROOM], *a = n <= ROOM ? near : malloc(2 * n * sizeof *a), *b = a + n; EACH a[i] = (Pair){AT(re, s), AT(im, s)}; transform(p, a, b, n, 1, p->length / n, way); EACH { AT(to_re, t) = b[i].real; AT(to_im, t) = b[i].imag; } if (a != near) free(a);
}
// `n` real numbers, those with even places in one array and those with odd places in the other. The first number of the
// transform and the one in its middle are real and share the first place.
static void real(const Plan *p, Count n, const Number *re, const Number *im, Stride s, Number *to_re, Number *to_im, Stride t, int way) {
  Count h = n / 2; Pair near[2 * ROOM], *a = h <= ROOM ? near : malloc(2 * h * sizeof *a), *b = a + h; Count step = p->length / n;
  if (way > 0) {
    for (Count i = 0; i < h; i++) a[i] = (Pair){AT(re, s), AT(im, s)}; transform(p, a, b, h, 1, step * 2, way); to_re[0] = 2 * (b[0].real + b[0].imag); to_im[0] = 2 * (b[0].real - b[0].imag);
    for (Count i = 1; i < h; i++) { Pair x = b[i], y = {b[h - i].real, -b[h - i].imag}, e = {x.real + y.real, x.imag + y.imag}, o = {x.imag - y.imag, y.real - x.real}; o = times(o, p->turns[i * step]); AT(to_re, t) = e.real + o.real; AT(to_im, t) = e.imag + o.imag; }
  } else {
    a[0] = (Pair){re[0] + im[0], re[0] - im[0]};
    for (Count i = 1; i < h; i++) { Pair x = {AT(re, s), AT(im, s)}, y = {re[(Stride)(h - i) * s], -im[(Stride)(h - i) * s]}, e = {x.real + y.real, x.imag + y.imag}, o = {x.real - y.real, x.imag - y.imag}, w = p->turns[i * step]; w.imag = -w.imag; o = times(o, w); a[i] = (Pair){e.real - o.imag, e.imag + o.real}; }
    transform(p, a, b, h, 1, step * 2, way); for (Count i = 0; i < h; i++) { AT(to_re, t) = b[i].real; AT(to_im, t) = b[i].imag; }
  }
  if (a != near) free(a);
}
