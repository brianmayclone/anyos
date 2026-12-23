// The part of ncurses that asks what a terminal can do. Every terminal of
// anyOS understands the sequences of xterm, so one description is enough.
#include <stdarg.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

char PC; char *BC, *UP; short ospeed;

static const struct { char name[3]; short value; } numbers[] = {{"co", 80}, {"li", 24}, {"it", 8}, {"Co", 256}, {"pa", 32767}};
static const char *const flags = "am bs km mi ms xn ut ";
static const struct { char name[3]; const char *value; } strings[] = {
    {"cl", "\33[H\33[2J"}, {"cm", "\33[%i%d;%dH"}, {"ce", "\33[K"}, {"cb", "\33[1K"}, {"cd", "\33[J"}, {"ho", "\33[H"}, {"cs", "\33[%i%d;%dr"}, {"ch", "\33[%i%dG"}, {"cv", "\33[%i%dd"},
    {"cr", "\r"}, {"bl", "\a"}, {"ta", "\t"}, {"bt", "\33[Z"}, {"do", "\n"}, {"le", "\b"}, {"nd", "\33[C"}, {"up", "\33[A"}, {"DO", "\33[%dB"}, {"LE", "\33[%dD"}, {"RI", "\33[%dC"}, {"UP", "\33[%dA"},
    {"sf", "\n"}, {"sr", "\33M"}, {"SF", "\33[%dS"}, {"SR", "\33[%dT"}, {"al", "\33[L"}, {"dl", "\33[M"}, {"dc", "\33[P"}, {"AL", "\33[%dL"}, {"DL", "\33[%dM"}, {"DC", "\33[%dP"}, {"IC", "\33[%d@"}, {"ec", "\33[%dX"}, {"im", "\33[4h"}, {"ei", "\33[4l"},
    {"so", "\33[7m"}, {"se", "\33[27m"}, {"us", "\33[4m"}, {"ue", "\33[24m"}, {"md", "\33[1m"}, {"mh", "\33[2m"}, {"mr", "\33[7m"}, {"mb", "\33[5m"}, {"mk", "\33[8m"}, {"ZH", "\33[3m"}, {"ZR", "\33[23m"}, {"me", "\33[m"},
    {"AF", "\33[38;5;%dm"}, {"AB", "\33[48;5;%dm"}, {"op", "\33[39;49m"}, {"ti", "\33[?1049h"}, {"te", "\33[?1049l"}, {"ks", "\33[?1h\33="}, {"ke", "\33[?1l\33>"}, {"vi", "\33[?25l"}, {"ve", "\33[?25h"}, {"vs", "\33[?25h"}, {"sc", "\0337"}, {"rc", "\0338"},
    {"ku", "\33OA"}, {"kd", "\33OB"}, {"kr", "\33OC"}, {"kl", "\33OD"}, {"kh", "\33OH"}, {"@7", "\33OF"}, {"kb", "\177"}, {"kB", "\33[Z"}, {"kI", "\33[2~"}, {"kD", "\33[3~"}, {"kP", "\33[5~"}, {"kN", "\33[6~"},
    {"k1", "\33OP"}, {"k2", "\33OQ"}, {"k3", "\33OR"}, {"k4", "\33OS"}, {"k5", "\33[15~"}, {"k6", "\33[17~"}, {"k7", "\33[18~"}, {"k8", "\33[19~"}, {"k9", "\33[20~"}, {"k;", "\33[21~"}, {"F1", "\33[23~"}, {"F2", "\33[24~"}};

int tgetent(char *buffer, const char *name) { (void)buffer; return name && *name && strcmp(name, "dumb") ? 1 : 0; }
int tgetflag(const char *n) { char k[4] = {n[0], n[0] ? n[1] : 0, ' ', 0}; return n[0] && n[1] && strstr(flags, k) != NULL; }
int tgetnum(const char *n) { for (size_t i = 0; i < sizeof numbers / sizeof *numbers; i++) if (!strncmp(numbers[i].name, n, 2)) return numbers[i].value; return -1; }
char *tgetstr(const char *n, char **area) {
    for (size_t i = 0; i < sizeof strings / sizeof *strings; i++) if (!strncmp(strings[i].name, n, 2)) { if (!area || !*area) return (char *)strings[i].value; char *at = *area; *area = stpcpy(at, strings[i].value) + 1; return at; }
    return NULL;
}
// Descriptions of programs come in two forms. The newer one has a stack:
// `%p1` puts a value on it and `%d` takes it off.
static char *expand(const char *c, const int *given) {
    static _Thread_local char out[256]; size_t n = 0; int v[9], stack[16], top = 0; memcpy(v, given, sizeof v);
#define PUSH(x) do { int value = (x); if (top < 16) stack[top++] = value; } while (0)
#define POP (top ? stack[--top] : 0)
    for (; *c && n < sizeof out - 16; c++) {
        if (*c != '%') { out[n++] = *c; continue; }
        switch (*++c) {
        case 'i': v[0]++; v[1]++; break;
        case 'p': if (c[1] >= '1' && c[1] <= '9') PUSH(v[*++c - '1']); break;
        case '{': { long x = strtol(c + 1, (char **)&c, 10); PUSH((int)x); if (*c != '}') c--; break; }
        case '\'': if (c[1] && c[2] == '\'') { PUSH((unsigned char)c[1]); c += 2; } break;
        case 'd': n += (size_t)snprintf(out + n, sizeof out - n, "%d", POP); break;
        case '2': case '3': if (c[1] == 'd') { n += (size_t)snprintf(out + n, sizeof out - n, *c == '2' ? "%2d" : "%3d", POP); c++; } break;
        case 'c': { int x = POP; out[n++] = (char)x; break; }
        case '%': out[n++] = '%'; break;
#define TWO(sign, result) case sign: { int b = POP, a = POP; PUSH(result); break; }
        TWO('+', (int)((unsigned)a + (unsigned)b)) TWO('-', (int)((unsigned)a - (unsigned)b)) TWO('*', (int)((unsigned)a * (unsigned)b)) TWO('/', b > 0 ? a / b : 0) TWO('m', b > 0 ? a % b : 0)
        TWO('&', a & b) TWO('|', a | b) TWO('^', a ^ b) TWO('=', a == b) TWO('<', a < b) TWO('>', a > b) TWO('A', a && b) TWO('O', a || b)
        case '!': PUSH(!POP); break; case '~': PUSH(~POP); break;
        // `%? test %t then %e else %;`
        case 't': if (POP) break; // fall through
        case 'e': { bool then = *c == 't'; int depth = 0; for (c++; *c; c++) if (*c == '%' && c[1]) { c++; if (*c == '?') depth++; else if (*c == ';' && !depth--) break; else if (*c == 'e' && !depth && then) break; } if (!*c) c--; break; }
        case 0: c--; break;
        default: break; // `%?` and `%;` do nothing by themselves
        }
    }
    out[n] = 0; return out;
}
char *tgoto(const char *cap, int column, int row) {
    static _Thread_local char out[128]; size_t n = 0; int v[2] = {row, column}, at = 0; if (!cap) return NULL; if (strstr(cap, "%p")) return expand(cap, (int[9]){row, column});
    for (; *cap && n < sizeof out - 16; cap++) {
        if (*cap != '%') { out[n++] = *cap; continue; }
        switch (*++cap) {
        case 'i': v[0]++; v[1]++; break;
        case 'r': { int t = v[0]; v[0] = v[1]; v[1] = t; break; }
        case 'd': case '2': case '3': n += (size_t)snprintf(out + n, sizeof out - n, *cap == 'd' ? "%d" : *cap == '2' ? "%02d" : "%03d", v[at++ & 1]); break;
        case '.': out[n++] = (char)v[at++ & 1]; break;
        case '+': if (cap[1]) out[n++] = (char)(v[at++ & 1] + *++cap); break;
        case 0: cap--; break;
        default: out[n++] = *cap;
        }
    }
    out[n] = 0; return out;
}
char *tparm(const char *cap, ...) { int v[9] = {0}; va_list l; if (!cap) return NULL; va_start(l, cap); for (int i = 0; i < 9; i++) v[i] = (int)va_arg(l, long); va_end(l); return expand(cap, v); }
// Old descriptions ask for pauses, which this one never does.
int tputs(const char *s, int lines, int (*put)(int)) { (void)lines; if (!s) return -1; while (*s) put((unsigned char)*s++); return 0; }
