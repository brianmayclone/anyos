// SPDX-License-Identifier: MIT
// Read-only MSI condition evaluation for an active session. Never turn
// invalid syntax or unavailable costing state into an installed feature.
IMPORT unsigned GetEnvironmentVariableW(const Unit *, Unit *, unsigned);
enum { COND_NONE = 2, COND_ERROR = 3, COND_LIMIT = 32767 };
struct Condition {
    const Unit *p;
    unsigned session, terms;
};
struct Operand {
    const Unit *s;
    Unit *owned;
    unsigned n;
    int numeric, number;
};

static Unit cond_fold(Unit ch) {
    if ((ch >= 'a' && ch <= 'z') || (ch >= 0xe0 && ch <= 0xf6) ||
        (ch >= 0xf8 && ch <= 0xfe))
        return ch - 32;
    return ch;
}
static void cond_space(struct Condition *c) {
    while (*c->p == ' ' || *c->p == '\t' || *c->p == '\r' || *c->p == '\n')
        ++c->p;
}
static int cond_letter(Unit ch) {
    return (ch >= 'A' && ch <= 'Z') || (ch >= 'a' && ch <= 'z') || ch == '_';
}
static int cond_part(Unit ch) {
    return cond_letter(ch) || ch == '.' || (ch >= '0' && ch <= '9');
}
static int cond_keyword(struct Condition *c, const char *word) {
    const Unit *at = c->p;
    while (*word)
        if (cond_fold(*at++) != (unsigned char)*word++)
            return 0;
    if (cond_part(*at))
        return 0;
    c->p = at;
    cond_space(c);
    return 1;
}

// Do not overflow signed arithmetic on -2147483648 or accept partial digits.
static int cond_integer(const Unit *s, unsigned n, int *out) {
    unsigned neg = n && *s == '-', value = 0, limit = 0x7fffffffu + neg;
    if (n <= neg)
        return 0;
    for (unsigned i = neg; i < n; ++i) {
        unsigned digit = s[i] - '0';
        if (digit > 9 || value > (limit - digit) / 10)
            return 0;
        value = value * 10 + digit;
    }
    *out = neg ? (int)(0u - value) : (int)value;
    return 1;
}
static int cond_operand(struct Condition *c, struct Operand *v) {
    const Unit *begin = c->p;
    if (*begin == '"') {
        v->s = ++c->p;
        while (*c->p && *c->p != '"')
            ++c->p;
        if (!*c->p)
            return 0;
        v->n = (unsigned)(c->p++ - v->s);
    } else if (*begin == '-' || (*begin >= '0' && *begin <= '9')) {
        if (*begin == '-')
            ++c->p;
        while (*c->p >= '0' && *c->p <= '9')
            ++c->p;
        v->numeric = 1;
        if (!cond_integer(begin, (unsigned)(c->p - begin), &v->number))
            return 0;
    } else {
        // Keywords are operators even when a value was expected.
        if (cond_keyword(c, "AND") || cond_keyword(c, "OR") || cond_keyword(c, "NOT") ||
            cond_keyword(c, "XOR") || cond_keyword(c, "EQV") || cond_keyword(c, "IMP"))
            return 0;
        int env = *begin == '%';
        if (env)
            begin = ++c->p;
        if (!cond_letter(*begin))
            return 0;
        while (cond_part(*c->p))
            ++c->p;
        unsigned n = (unsigned)(c->p - begin);
        if (n > 255)
            return 0;
        Unit key[256];
        for (unsigned i = 0; i < n; ++i)
            key[i] = begin[i];
        key[n] = 0;
        n = 0;
        if (env) {
            n = GetEnvironmentVariableW(key, NULL, 0);
        } else if (MsiGetPropertyW(c->session, key, NULL, &n)) {
            return 0;
        }
        if (n > COND_LIMIT + (unsigned)env)
            return 0;
        v->s = L"";
        if (n) {
            unsigned cap = n + !env;
            v->owned = allocate(cap * sizeof(Unit));
            if (!v->owned)
                return 0;
            v->s = v->owned;
            if (env) {
                v->n = GetEnvironmentVariableW(key, v->owned, cap);
                if (v->n >= cap)
                    return 0;
            } else {
                v->n = cap;
                if (MsiGetPropertyW(c->session, key, v->owned, &v->n) || v->n >= cap)
                    return 0;
            }
        }
    }
    cond_space(c);
    return 1;
}

enum { C_EQ, C_NE, C_LT, C_LE, C_GT, C_GE, C_HAS, C_START, C_END };
static int cond_cmp(const Unit *a, const Unit *b, unsigned n, int fold) {
    for (unsigned i = 0; i < n; ++i) {
        int cmp = fold ? cond_fold(a[i]) - cond_fold(b[i]) : a[i] - b[i];
        if (cmp)
            return cmp;
    }
    return 0;
}
static int cond_compare(struct Operand *a, struct Operand *b, int op, int fold) {
    int order;
    if (a->numeric || b->numeric) {
        int x = a->number, y = b->number;
        if ((!a->numeric && !cond_integer(a->s, a->n, &x)) ||
            (!b->numeric && !cond_integer(b->s, b->n, &y)))
            return op == C_NE;
        if (op == C_HAS) return (x & y) != 0;
        if (op == C_START) return (int)((unsigned)x >> 16) == y;
        if (op == C_END) return (x & 65535) == y;
        order = (x > y) - (x < y);
    } else if (op >= C_HAS) {
        if (!a->n || a->n < b->n) return 0;
        unsigned last = a->n - b->n;
        if (op == C_START || op == C_END)
            return !cond_cmp(a->s + (op == C_END ? last : 0), b->s, b->n, fold);
        // Keep adversarial near-matches from monopolizing a UI thread.
        if (b->n && last + 1 > 4194304u / b->n)
            return COND_ERROR;
        for (unsigned i = 0; i <= last; ++i)
            if (!cond_cmp(a->s + i, b->s, b->n, fold))
                return 1;
        return 0;
    } else {
        order = cond_cmp(a->s, b->s, a->n < b->n ? a->n : b->n, fold);
        if (!order) order = (int)a->n - (int)b->n;
    }
    switch (op) {
    case C_EQ: return order == 0;
    case C_NE: return order != 0;
    case C_LT: return order < 0;
    case C_LE: return order <= 0;
    case C_GT: return order > 0;
    case C_GE: return order >= 0;
    default: return COND_ERROR;
    }
}
static int cond_term(struct Condition *c) {
    struct Operand a = {0}, b = {0};
    int answer = COND_ERROR;
    if (!cond_operand(c, &a))
        goto done;
    int fold = *c->p == '~';
    if (fold)
        ++c->p;
    Unit first = *c->p;
    if (first != '=' && first != '>' && first != '<') {
        if (!fold)
            answer = a.numeric ? a.number != 0 : a.n != 0;
        goto done;
    }
    Unit next = *++c->p;
    int op = C_EQ;
    if (first != '=') {
        if (first == '<')
            op = next == '=' ? C_LE : next == '>' ? C_NE : next == '<' ? C_START : C_LT;
        else
            op = next == '=' ? C_GE : next == '<' ? C_HAS : next == '>' ? C_END : C_GT;
        if (op != C_LT && op != C_GT)
            ++c->p;
    }
    cond_space(c);
    if (cond_operand(c, &b))
        answer = cond_compare(&a, &b, op, fold);
done:
    discard(a.owned);
    discard(b.owned);
    return answer;
}

// Parse all operands, including logically redundant ones. A malformed
// subexpression must never authorize the execution of an action.
static int cond_expr(struct Condition *c, int min, unsigned depth) {
    if (depth >= 32 || ++c->terms > 512)
        return COND_ERROR;
    int invert = 0, lhs;
    while (cond_keyword(c, "NOT"))
        invert ^= 1;
    if (*c->p == '(') {
        ++c->p;
        cond_space(c);
        lhs = cond_expr(c, 1, depth + 1);
        if (*c->p != ')')
            return COND_ERROR;
        ++c->p;
        cond_space(c);
    } else {
        lhs = cond_term(c);
    }
    if (lhs > 1)
        return COND_ERROR;
    lhs ^= invert;
    for (;;) {
        const Unit *save = c->p;
        int precedence = cond_keyword(c, "AND") ? 5 : cond_keyword(c, "OR") ? 4 :
                         cond_keyword(c, "XOR") ? 3 : cond_keyword(c, "EQV") ? 2 :
                         cond_keyword(c, "IMP") ? 1 : 0;
        if (precedence < min) {
            c->p = save;
            return lhs;
        }
        int rhs = cond_expr(c, precedence + 1, depth + 1);
        if (rhs > 1)
            return COND_ERROR;
        switch (precedence) {
        case 5: lhs &= rhs; break;
        case 4: lhs |= rhs; break;
        case 3: lhs ^= rhs; break;
        case 2: lhs = lhs == rhs; break;
        case 1: lhs = !lhs || rhs; break;
        }
    }
}

int API MsiEvaluateConditionW(unsigned session, const Unit *text) {
    lock_slots();
    struct Slot *s = lookup(session, SESSION);
    if (!s || s->session->script_mode)
        return (int)finish(COND_ERROR);
    unsigned revision = s->session->props->revision;
    finish(0);
    if (!text)
        return COND_NONE;
    for (unsigned n = 0; text[n]; ++n)
        if (n >= COND_LIMIT)
            return COND_ERROR;
    struct Condition c = {text, session, 0};
    cond_space(&c);
    if (!*c.p)
        return COND_NONE;
    int result = cond_expr(&c, 1, 0);
    if (*c.p)
        return COND_ERROR;
    lock_slots();
    s = lookup(session, SESSION);
    return (int)finish(s && s->session->props->revision == revision ? result : COND_ERROR);
}

int API MsiEvaluateConditionA(unsigned session, const char *text) {
    if (!text)
        return MsiEvaluateConditionW(session, NULL);
    unsigned n = 0;
    while (text[n]) {
        if (n >= 4u * COND_LIMIT)
            return COND_ERROR;
        ++n;
    }
    int units = MultiByteToWideChar(0, 0, text, n + 1, NULL, 0);
    if (units <= 0 || units > COND_LIMIT + 1)
        return COND_ERROR;
    Unit *wide = allocate(units * sizeof(Unit));
    if (!wide)
        return COND_ERROR;
    int result = COND_ERROR;
    if (MultiByteToWideChar(0, 0, text, n + 1, wide, units) == units && !wide[units - 1])
        result = MsiEvaluateConditionW(session, wide);
    discard(wide);
    return result;
}
