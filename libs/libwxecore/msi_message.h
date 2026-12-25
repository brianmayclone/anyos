// SPDX-License-Identifier: MIT
// Formatting for immediate installer sessions. Expand record fields first,
// so a field can itself refer to a session property. Bound both passes.
IMPORT unsigned GetEnvironmentVariableW(const Unit *, Unit *, unsigned);
struct Message {
    Unit *text;
    unsigned len, cap;
};

static unsigned extend(struct Message *m, unsigned extra) {
    if (extra > LIMIT || m->len > LIMIT - extra)
        return NO_MEMORY;
    if (m->len + extra + 1 <= m->cap)
        return 0;
    unsigned cap = m->cap ? m->cap : 64;
    while (cap <= m->len + extra)
        cap *= 2;
    Unit *text = allocate(cap * sizeof(Unit));
    if (!text)
        return NO_MEMORY;
    for (unsigned i = 0; i < m->len; ++i)
        text[i] = m->text[i];
    discard(m->text);
    m->text = text;
    m->cap = cap;
    return 0;
}

static unsigned append_unit(struct Message *m, Unit value) {
    if (extend(m, 1))
        return NO_MEMORY;
    m->text[m->len++] = value;
    m->text[m->len] = 0;
    return 0;
}

static unsigned append_field(struct Message *m, unsigned record, unsigned index) {
    unsigned n = 0;
    unsigned result = MsiRecordGetStringW(record, index, NULL, &n);
    if (result || !n)
        return result;
    if (extend(m, n))
        return NO_MEMORY;
    ++n;
    result = MsiRecordGetStringW(record, index, m->text + m->len, &n);
    if (!result)
        m->len += n;
    return result;
}

static unsigned substitute_fields(struct Message *m, unsigned record, const Unit *pattern) {
    if (!*pattern) {
        unsigned count = MsiRecordGetFieldCount(record);
        if (count > 65535)
            return BAD_HANDLE;
        for (unsigned i = 1; i <= count; ++i) {
            Unit index[5];
            unsigned n = i, digits = 0;
            do {
                index[digits++] = '0' + n % 10;
            } while ((n /= 10));
            while (digits)
                if (append_unit(m, index[--digits]))
                    return NO_MEMORY;
            if (append_unit(m, ':') || append_unit(m, ' '))
                return NO_MEMORY;
            unsigned result = append_field(m, record, i);
            if (result || append_unit(m, ' '))
                return result ? result : NO_MEMORY;
        }
    }
    while (*pattern) {
        if (*pattern == '[' && pattern[1] >= '0' && pattern[1] <= '9') {
            const Unit *end = pattern + 1;
            unsigned index = 0;
            while (*end >= '0' && *end <= '9') {
                if (index <= 65535)
                    index = index * 10 + *end - '0';
                ++end;
            }
            if (*end == ']') {
                unsigned result = append_field(m, record, index);
                if (result)
                    return result;
                pattern = end + 1;
                continue;
            }
        }
        if (append_unit(m, *pattern++))
            return NO_MEMORY;
    }
    return 0;
}

static unsigned append_place(struct Message *, unsigned, const Unit *);

static unsigned append_property(struct Message *m, unsigned session, const Unit *key) {
    if (*key == '%' && key[1]) {
        unsigned need = GetEnvironmentVariableW(key + 1, NULL, 0);
        if (!need)
            return 0;
        if (extend(m, need))
            return NO_MEMORY;
        unsigned n = GetEnvironmentVariableW(key + 1, m->text + m->len, need);
        if (n >= need)
            return MORE_DATA;
        m->len += n;
        return 0;
    }
    if (!session || !*key)
        return 0;
    if (*key == '#' || *key == '$' || *key == '!')
        return append_place(m, session, key);
    unsigned n = 0;
    unsigned result = MsiGetPropertyW(session, key, NULL, &n);
    if (result || !n)
        return result;
    if (extend(m, n))
        return NO_MEMORY;
    ++n;
    result = MsiGetPropertyW(session, key, m->text + m->len, &n);
    if (!result)
        m->len += n;
    return result;
}

static unsigned expand_properties(struct Message *out, unsigned session, Unit *text) {
    unsigned start = 0;
    int group = 0, referenced = 0, missing = 0;
    while (text && *text) {
        if (*text == '{' && !group) {
            start = out->len;
            group = 1;
            missing = referenced = 0;
        } else if (*text == '}' && group) {
            group = 0;
            if (referenced) {
                if (!missing)
                    for (unsigned i = start + 1; i < out->len; ++i)
                        out->text[i - 1] = out->text[i];
                out->len = missing ? start : out->len - 1;
                out->text[out->len] = 0;
                ++text;
                continue;
            }
        } else if (*text == '[') {
            if (text[1] == '\\' && text[2] && text[3] == ']') {
                if (append_unit(out, text[2]))
                    return NO_MEMORY;
                text += 4;
                continue;
            }
            Unit *end = text + 1;
            while (*end && *end != ']' && *end != '[')
                ++end;
            if (*end == '[')
                return NOT_SUPPORTED;
            if (*end == ']') {
                *end = 0;
                unsigned prior = out->len;
                unsigned result = append_property(out, session, text + 1);
                if (result)
                    return result;
                referenced = 1;
                missing |= prior == out->len;
                text = end + 1;
                continue;
            }
        }
        if (append_unit(out, *text++))
            return NO_MEMORY;
    }
    return 0;
}

static unsigned format_record(unsigned session, unsigned record, struct Message *out) {
    lock_slots();
    if ((session && !lookup(session, SESSION)) || !lookup(record, RECORD))
        return finish(BAD_HANDLE);
    finish(0);
    struct Message pattern = {0}, fields = {0};
    unsigned result = append_field(&pattern, record, 0);
    if (!result)
        result = substitute_fields(&fields, record, pattern.text ? pattern.text : L"");
    discard(pattern.text);
    if (!result)
        result = expand_properties(out, session, fields.text);
    discard(fields.text);
    return result;
}

unsigned API MsiFormatRecordW(unsigned session, unsigned record, Unit *out, unsigned *size) {
    if (!size)
        return INVALID;
    struct Message message = {0};
    unsigned result = format_record(session, record, &message);
    if (!result && !copy(message.text ? message.text : L"", out, size))
        result = MORE_DATA;
    discard(message.text);
    return result;
}

// What the actions of a package report belongs to the installation log. Errors,
// warnings and notes also go to the system log, where they explain a failure.
IMPORT void OutputDebugStringA(const char *);
static void message_note(unsigned category, const Unit *text) {
    char line[320];
    unsigned n = 0;
    if (category > 2 && category != 4)
        return;
    for (const char *prefix = "[msi] "; *prefix; ++prefix)
        line[n++] = *prefix;
    for (; *text && n < sizeof line - 2; ++text)
        if (*text != '\n' && *text != '\r')
            line[n++] = *text >= 32 && *text < 127 ? (char)*text : '?';
    line[n++] = '\n';
    line[n] = 0;
    OutputDebugStringA(line);
}

int API MsiProcessMessage(unsigned session, unsigned kind, unsigned record) {
    unsigned category = kind >> 24;
    if (!session || category >= 32)
        return -1;
    // A record handler sees the original fields before any formatting.
    // Release both locks before re-entering the application.
    lock_slots();
    if (!lookup(session, SESSION) || !lookup(record, RECORD)) {
        finish(BAD_HANDLE);
        return -1;
    }
    finish(0);
    while (__atomic_test_and_set(&external_ui.lock, __ATOMIC_ACQUIRE))
        __builtin_ia32_pause();
    InstallRecordHandler callback = (external_ui.record_filter & (1u << category))
                                        ? external_ui.record : NULL;
    void *record_context = external_ui.record_context;
    __atomic_clear(&external_ui.lock, __ATOMIC_RELEASE);
    if (callback) {
        int response = callback(record_context, kind, record);
        if (response)
            return response;
    }
    struct Message message = {0};
    if (format_record(session, record, &message)) {
        discard(message.text);
        return -1;
    }
    // A handler may replace itself or call additional MSI functions.
    while (__atomic_test_and_set(&external_ui.lock, __ATOMIC_ACQUIRE))
        __builtin_ia32_pause();
    InstallHandlerW handler = (external_ui.filter & (1u << category)) ? external_ui.handler : NULL;
    void *context = external_ui.context;
    int ansi = external_ui.ansi;
    __atomic_clear(&external_ui.lock, __ATOMIC_RELEASE);
    const Unit *text = message.text ? message.text : L"";
    int response = 0;
    if (handler && ansi) {
        int bytes = WideCharToMultiByte(0, 0, text, -1, NULL, 0, NULL, NULL);
        char *encoded = bytes > 0 ? allocate(bytes) : NULL;
        response = -1;
        if (encoded && WideCharToMultiByte(0, 0, text, -1, encoded, bytes, NULL, NULL))
            response = ((InstallHandlerA)handler)(context, kind, encoded);
        discard(encoded);
    } else if (handler) {
        response = handler(context, kind, text);
    } else
        message_note(category, text);
    discard(message.text);
    return response;
}
