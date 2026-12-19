// SPDX-License-Identifier: MIT
// Shared PE32/PE32+ C locale. The WXE clock and CRT use UTC. Microsoft
// STL also calls _Strftime with a null LC_TIME snapshot in this locale.
typedef struct {
    char *out;
    size_t left;
} TimeBuffer;

static int time_invalid(void) {
    *_errno() = 22;
    return 0;
}
static int time_put(TimeBuffer *b, char c) {
    if (b->left < 2)
        return 0;
    *b->out++ = c;
    --b->left;
    return 1;
}
static int time_digits(TimeBuffer *b, unsigned n, unsigned width, char pad) {
    char digits[10];
    unsigned used = 0;
    do {
        digits[used++] = '0' + n % 10;
        n /= 10;
    } while (n);
    while (width > used) {
        if (!time_put(b, pad))
            return 0;
        --width;
    }
    while (used)
        if (!time_put(b, digits[--used]))
            return 0;
    return 1;
}

static const char *const time_days[] = {
    "Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"
};
static const char *const time_months[] = {
    "January", "February", "March", "April", "May", "June", "July", "August",
    "September", "October", "November", "December"
};

#ifndef _M_IX86
DISPATCH_IMPORT void *malloc(size_t);

// MSVC's time facets own these strings and free them with the CRT allocator.
// Each abbreviation and full name has its own preceding colon.
static void *time_list(const char *const *items, unsigned count, int wide) {
    size_t units = 1;
    for (unsigned i = 0; i < count; ++i) {
        units += 5;
        for (const char *s = items[i]; *s; ++s) ++units;
    }
    void *list = malloc(units * (wide ? sizeof(u16) : 1));
    if (!list) return NULL;
    unsigned n = 0;
    for (unsigned i = 0; i < count; ++i) {
        for (unsigned full = 0; full <= 1; ++full) {
            if (wide) ((u16 *)list)[n] = ':';
            else ((char *)list)[n] = ':';
            ++n;
            for (unsigned j = 0; items[i][j] && (full || j < 3); ++j, ++n) {
                if (wide) ((u16 *)list)[n] = items[i][j];
                else ((char *)list)[n] = items[i][j];
            }
        }
    }
    if (wide) ((u16 *)list)[n] = 0;
    else ((char *)list)[n] = 0;
    return list;
}
__declspec(dllexport) char *_Getdays(void) { return time_list(time_days, 7, 0); }
__declspec(dllexport) char *_Getmonths(void) { return time_list(time_months, 12, 0); }
__declspec(dllexport) u16 *_W_Getdays(void) { return time_list(time_days, 7, 1); }
__declspec(dllexport) u16 *_W_Getmonths(void) { return time_list(time_months, 12, 1); }

// UCRT LC_TIME: 2x7 weekdays, 2x12 months, AM/PM and three date/time
// patterns. Both encodings and all their backing strings share one allocation.
typedef struct {
    char *text[43];
    int calendar, refs;
    u16 *wide[43], *locale;
    char narrow_data[43][24];
    u16 wide_data[43][24];
} TimeSnapshot;
static TimeSnapshot *snapshot(void) {
    static const char *const patterns[] = {"AM", "PM", "MM/dd/yy", "dddd, MMMM dd, yyyy", "HH:mm:ss"};
    TimeSnapshot *s = malloc(sizeof *s);
    if (!s) return NULL;
    s->calendar = s->refs = 1;
    s->locale = NULL; // C locale
    for (unsigned i = 0; i < 43; ++i) {
        const char *name = i < 14 ? time_days[i % 7] :
                           i < 38 ? time_months[(i-14) % 12] : patterns[i-38];
        s->text[i] = s->narrow_data[i];
        s->wide[i] = s->wide_data[i];
        unsigned count = i < 7 || (i >= 14 && i < 26) ? 3 : 23;
        unsigned j = 0;
        for (; j < count && name[j]; ++j) {
            s->text[i][j] = name[j];
            s->wide[i][j] = name[j];
        }
        s->text[i][j] = 0;
        s->wide[i][j] = 0;
    }
    return s;
}
__declspec(dllexport) void *_Gettnames(void) { return snapshot(); }
__declspec(dllexport) void *_W_Gettnames(void) { return snapshot(); }
#endif

// All recursive calls use literal patterns, with no user-controlled nesting.
static int time_format(TimeBuffer *b, const char *fmt, const CrtTime *t) {
    while (*fmt) {
        char c = *fmt++;
        if (c != '%') {
            if (!time_put(b, c))
                return 0;
            continue;
        }
        int alt = *fmt == '#';
        fmt += alt;
        c = *fmt++;
        const char *word = NULL, *pattern = NULL;
        unsigned digits = 2, limit = 0, value = 0;
        switch (c) {
        case 'a': case 'A':
            if ((unsigned)t->wday > 6) return time_invalid();
            word = time_days[t->wday];
            break;
        case 'b': case 'B': case 'h':
            if ((unsigned)t->mon > 11) return time_invalid();
            word = time_months[t->mon];
            break;
        case 'Y': case 'y': case 'C':
            if (t->year < -1900 || t->year > 8099) return time_invalid();
            value = t->year + 1900;
            if (c == 'y') value %= 100;
            if (c == 'C') value /= 100;
            if (c == 'Y') digits = 4;
            break;
        case 'd': case 'e':
            if (t->mday < 1) return time_invalid();
            value = t->mday; limit = 31; break;
        case 'm':
            if ((unsigned)t->mon > 11) return time_invalid();
            value = t->mon + 1; break;
        case 'j':
            if ((unsigned)t->yday > 365) return time_invalid();
            value = t->yday + 1; digits = 3; break;
        case 'w': case 'u':
            value = c == 'u' && !t->wday ? 7 : t->wday;
            if ((unsigned)t->wday > 6) return time_invalid();
            digits = 1; break;
        case 'H': case 'I': case 'p':
            if ((unsigned)t->hour > 23) return time_invalid();
            value = t->hour;
            if (c == 'p') word = value < 12 ? "AM" : "PM";
            if (c == 'I') value = (value + 11) % 12 + 1;
            break;
        case 'M': value = t->min; limit = 59; break;
        case 'S': value = t->sec; limit = 60; break;
        case 'U': case 'W':
            if ((unsigned)t->wday > 6 || (unsigned)t->yday > 365) return time_invalid();
            value = (t->yday + 7 - (c == 'W' ? (t->wday + 6) % 7 : t->wday)) / 7;
            break;
        case 'x': pattern = alt ? "%A, %B %#d, %Y" : "%m/%d/%y"; break;
        case 'X': pattern = "%T"; break;
        case 'c': pattern = alt ? "%#x %T" : "%x %T"; break;
        case 'D': pattern = alt ? "%#m/%#d/%#y" : "%m/%d/%y"; break;
        case 'F': pattern = alt ? "%#Y-%#m-%#d" : "%Y-%m-%d"; break;
        case 'R': pattern = alt ? "%#H:%#M" : "%H:%M"; break;
        case 'T': pattern = alt ? "%#R:%#S" : "%R:%S"; break;
        case 'r': pattern = alt ? "%#I:%#M:%#S %p" : "%I:%M:%S %p"; break;
        case 'z': word = "+0000"; break;
        case 'Z': word = "UTC"; break;
        case 'n': word = "\n"; break;
        case 't': word = "\t"; break;
        case '%': word = "%"; break;
        default: return time_invalid();
        }
        if (pattern) {
            if (!time_format(b, pattern, t))
                return 0;
        } else if (word) {
            unsigned count = c == 'a' || c == 'b' || c == 'h' ? 3 : UINT32_MAX;
            while (*word && count--)
                if (!time_put(b, *word++))
                    return 0;
        } else {
            if (limit && value > limit)
                return time_invalid();
            if (!time_digits(b, value, alt ? 0 : digits, c == 'e' ? ' ' : '0'))
                return 0;
        }
    }
    return 1;
}

__declspec(dllexport) size_t _Strftime(char *out, size_t size, const char *fmt,
                                       const CrtTime *time, const void *locale_time) {
    if (!out || !size)
        return time_invalid();
    out[0] = 0;
    // LC_TIME is currently invariant. Both the default locale and snapshots
    // created by the CRT select these same tables.
    (void)locale_time;
    if (!fmt || !time)
        return time_invalid();
    TimeBuffer buffer = {out, size};
    if (!time_format(&buffer, fmt, time)) {
        out[0] = 0;
        return 0;
    }
    *buffer.out = 0;
    return size - buffer.left;
}
__declspec(dllexport) size_t strftime(char *out, size_t size, const char *fmt, const CrtTime *time) {
    return _Strftime(out, size, fmt, time, NULL);
}
