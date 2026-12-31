// SPDX-License-Identifier: MIT
// The SELECT statements of the installer database: tables, joins and order.
// Included by msi_database.h.
static void spaces(const Unit **q) {
    while (**q == ' ' || **q == '\t' || **q == '\r' || **q == '\n')
        ++*q;
}
static int keyword(const Unit **q, const char *word) {
    spaces(q);
    while (*word) {
        if (upper(**q) != *word++)
            return 0;
        ++*q;
    }
    return **q == ' ' || **q == '\t' || **q == '\r' || **q == '\n';
}
static int identifier(const Unit **q, Unit *out) {
    spaces(q);
    int quoted = **q == '`';
    if (quoted)
        ++*q;
    unsigned n = 0;
    for (;;) {
        Unit c = **q;
        if (quoted ? !c || c == '`'
                   : !(c == '_' || (c >= '0' && c <= '9') || (upper(c) >= 'A' && upper(c) <= 'Z')))
            break;
        if (n == 63)
            return 0;
        out[n++] = c;
        ++*q;
    }
    out[n] = 0;
    if (quoted && *(*q)++ != '`')
        return 0;
    spaces(q);
    return n != 0;
}

// _Columns supplies the schema, including the biased integer fields.
static int open_table(struct Database *db, struct View *v, const Unit *table) {
    unsigned id = table_id(db, table);
    if (!id)
        return 0;
    unsigned n = db->columns.n / 8, total = 0, width = 0;
    for (unsigned i = 0; i < n; ++i) {
        const Byte *row = db->columns.p + i * 2;
        if (u16(row) != id)
            continue;
        unsigned col = u16(row + n * 2) ^ 0x8000;
        if (!col || col > MAX_FIELDS || v->columns[col - 1].width)
            return 0;
        struct Column *c = &v->columns[col - 1];
        c->name = u16(row + n * 4);
        unsigned type = u16(row + n * 6) ^ 0x8000;
        c->text = type & 0x800;
        c->binary = (type & ~0x1000u) == 0x900;
        c->primary = type & 0x2000;
        c->width = type & 255;
        // A number with one byte takes two in the file.
        if (c->text || c->width == 1) c->width = 2;
        if (c->width != 2 && c->width != 4)
            return 0;
        width += c->width;
        ++total;
    }
    if (!total || !stream(db, table, &v->data) || v->data.n % width)
        return 0;
    v->rows = v->data.n / width;
    v->fields = total;
    v->table_id = id;
    v->physical = total;
    unsigned off = 0;
    for (unsigned i = 0; i < total; ++i) {
        if (!v->columns[i].width)
            return 0;
        v->columns[i].offset = off;
        off += v->columns[i].width * v->rows;
        v->projection[i] = i;
    }
    return 1;
}

struct JoinField {
    unsigned side, index;
};

// Resolve a column, with or without its table. A name that both tables have
// is rejected rather than silently selecting the wrong one.
static int join_field(struct Database *db, const Unit **q, Unit tables[2][64],
                      struct View inputs[2], struct JoinField *out) {
    Unit name[64];
    unsigned first = 0, last = 1, found = 0;
    if (!identifier(q, name))
        return 0;
    if (**q == '.') {
        first = last = compare(name, tables[0]) ? 1 : 0;
        if (first && compare(name, tables[1]))
            return 0;
        ++*q;
        if (!identifier(q, name))
            return 0;
    }
    for (unsigned side = first; side <= last; ++side)
        for (unsigned i = 0; i < inputs[side].fields; ++i)
            if (matches(db, inputs[side].columns[i].name, name)) {
                *out = (struct JoinField){side, i};
                ++found;
            }
    return found == 1;
}

// A condition or an order may refer to a column that the caller did not
// project. It then follows the others. Returns the count of fields at failure.
static unsigned join_column(struct JoinField *columns, unsigned *count, struct JoinField field) {
    unsigned i = 0;
    while (i < *count && (columns[i].side != field.side || columns[i].index != field.index))
        ++i;
    if (i == *count && *count < MAX_FIELDS)
        columns[(*count)++] = field;
    return i;
}

static unsigned key_at(struct View *v, unsigned index, unsigned row) {
    const struct Column *col = &v->columns[index];
    const Byte *p = v->data.p + col->offset + row * col->width;
    return col->width == 2 ? u16(p) : u32(p);
}

enum { MAX_ORDER = 8 };

static int follows(struct View *v, const unsigned *cols, unsigned count, unsigned a, unsigned b) {
    for (unsigned i = 0; i < count; ++i) {
        const unsigned x = key_at(v, cols[i], a), y = key_at(v, cols[i], b);
        if (x != y)
            return x > y;
    }
    return 0;
}

// MSI stores signed integers biased by their sign bit, with zero
// reserved for NULL. Unsigned comparison thus sorts NULL first, then
// negative and positive sequence numbers. Texts sort by their number in the
// string pool, not by the alphabet. Keep physical record IDs intact.
static int order_rows(struct View *v, const unsigned *cols, unsigned count) {
    if (v->rows > LIMIT)
        return 0;
    if (v->rows < 2)
        return 1;
    unsigned *rows = allocate(v->rows * sizeof(unsigned));
    unsigned *tmp = allocate(v->rows * sizeof(unsigned));
    if (!rows || !tmp) {
        discard(rows);
        discard(tmp);
        return 0;
    }
    for (unsigned i = 0; i < v->rows; ++i)
        rows[i] = i;
    for (unsigned span = 1; span < v->rows; span *= 2) {
        for (unsigned start = 0; start < v->rows; start += span * 2) {
            unsigned mid = start + span, end = mid + span;
            if (mid > v->rows) mid = v->rows;
            if (end > v->rows) end = v->rows;
            unsigned a = start, b = mid;
            for (unsigned i = start; i < end; ++i) {
                int left = b == end || (a < mid && !follows(v, cols, count, rows[a], rows[b]));
                tmp[i] = left ? rows[a++] : rows[b++];
            }
        }
        unsigned *swap = rows;
        rows = tmp;
        tmp = swap;
    }
    discard(tmp);
    v->order = rows;
    return 1;
}

static int order_table(struct Database *db, struct View *v, const Unit *table, const Unit *q) {
    unsigned cols[MAX_ORDER], count = 0;
    if (!keyword(&q, "ORDER") || !keyword(&q, "BY"))
        return 0;
    do {
        Unit name[64];
        if (count)
            ++q;
        if (count == MAX_ORDER || !identifier(&q, name))
            return 0;
        if (*q == '.') {
            ++q;
            if (compare(name, table) || !identifier(&q, name))
                return 0;
        }
        unsigned col = 0;
        while (col < v->physical && !matches(db, v->columns[col].name, name))
            ++col;
        if (col == v->physical || v->columns[col].binary)
            return 0;
        cols[count++] = col;
    } while (*q == ',');
    return !*q && order_rows(v, cols, count);
}

// Materialize the projection in the same column-major layout as a native
// MSI stream. Limit both the comparison work and the result size in case
// the query has many duplicate keys. Equal string IDs share the same pool.
static int join_rows(struct Database *db, struct View *out, struct View input[2],
                     struct JoinField *columns, const unsigned key[2]) {
    const struct Column *left = &input[0].columns[key[0]], *right = &input[1].columns[key[1]];
    if (left->width != right->width || left->text != right->text ||
        (input[0].rows && input[1].rows > 4 * LIMIT / input[0].rows))
        return 0;
    unsigned width = 0;
    for (unsigned i = 0; i < out->fields; ++i) {
        out->columns[i] = input[columns[i].side].columns[columns[i].index];
        width += out->columns[i].width;
        out->projection[i] = i;
    }
    for (unsigned pass = 0; pass < 2; ++pass) {
        unsigned matched = 0;
        for (unsigned a = 0; a < input[0].rows; ++a) {
            unsigned x = key_at(&input[0], key[0], a);
            if (!x)
                continue;
            if (left->text && x >= db->pool.n / 4)
                return 0;
            for (unsigned b = 0; b < input[1].rows; ++b) {
                unsigned y = key_at(&input[1], key[1], b);
                if (right->text && y >= db->pool.n / 4)
                    return 0;
                if (x != y)
                    continue;
                if (pass) {
                    for (unsigned i = 0; i < out->fields; ++i) {
                        struct View *v = &input[columns[i].side];
                        struct Column *c = &v->columns[columns[i].index];
                        unsigned row = columns[i].side ? b : a;
                        const Byte *src = v->data.p + c->offset + row * c->width;
                        Byte *dst = out->data.p + out->columns[i].offset + matched * c->width;
                        for (unsigned j = 0; j < c->width; ++j)
                            dst[j] = src[j];
                    }
                }
                if (++matched > 16 * LIMIT / width)
                    return 0;
            }
        }
        if (!pass) {
            out->rows = matched;
            out->data.n = matched * width;
            out->data.p = allocate(out->data.n ? out->data.n : 1);
            if (!out->data.p)
                return 0;
            unsigned offset = 0;
            for (unsigned i = 0; i < out->fields; ++i) {
                out->columns[i].offset = offset;
                offset += matched * out->columns[i].width;
            }
        }
    }
    return 1;
}

// A word at the end of a statement or in front of its next part
static int word(const Unit **q, const char *text) {
    const Unit *p = *q;
    while (*text)
        if (upper(*p++) != *text++)
            return 0;
    if (*p == '_' || (*p >= '0' && *p <= '9') || (upper(*p) >= 'A' && upper(*p) <= 'Z'))
        return 0;
    *q = p;
    spaces(q);
    return 1;
}

static int comparison(const Unit **q, struct Term *term) {
    static const struct { char text[3]; Byte compare; } signs[] = {
        {"<>", DIFFERENT}, {"<=", AT_MOST}, {">=", AT_LEAST}, {"=", EQUAL}, {"<", LESS}, {">", GREATER}};
    if (word(q, "IS")) {
        term->compare = word(q, "NOT") ? FILLED : EMPTY;
        term->given = 1;
        return word(q, "NULL");
    }
    for (unsigned i = 0; i < sizeof signs / sizeof signs[0]; ++i) {
        const char *s = signs[i].text;
        if ((*q)[0] != s[0] || (s[1] && (*q)[1] != s[1]))
            continue;
        *q += s[1] ? 2 : 1;
        spaces(q);
        term->compare = signs[i].compare;
        return 1;
    }
    return 0;
}

// What follows the column of a condition: the comparison and its value
static int predicate(const Unit **q, struct Term *term, int text) {
    if (!comparison(q, term))
        return 0;
    if (term->compare >= EMPTY)
        return 1;
    if (text && term->compare > DIFFERENT)
        return 0;
    if (**q == '?') {
        ++*q;
    } else if (text) {
        if (*(*q)++ != '\'')
            return 0;
        // The ANSI entry point releases its converted query after OpenView.
        const Unit *start = *q;
        unsigned n = 0;
        while (start[n] && start[n] != '\'')
            if (++n > 65535)
                return 0;
        if (start[n] != '\'')
            return 0;
        term->text = allocate((n + 1) * sizeof(Unit));
        if (!term->text)
            return 0;
        for (unsigned i = 0; i < n; ++i)
            term->text[i] = start[i];
        term->text[n] = 0;
        term->given = 1;
        *q = start + n + 1;
    } else {
        const int minus = **q == '-';
        unsigned value = 0, digits = 0;
        for (*q += minus; **q >= '0' && **q <= '9' && digits < 9; ++*q, ++digits)
            value = value * 10 + (**q - '0');
        if (!digits || (**q >= '0' && **q <= '9'))
            return 0;
        term->number = minus ? -(int)value : (int)value;
        term->given = 1;
    }
    spaces(q);
    return 1;
}

// All conditions that AND connects, up to the end or an order
static int conditions(struct Database *db, struct View *v, const Unit *table, const Unit **q) {
    do {
        Unit name[64];
        if (v->conditions == MAX_TERMS || !identifier(q, name))
            return 0;
        if (**q == '.') {
            ++*q;
            if (compare(name, table) || !identifier(q, name))
                return 0;
        }
        struct Term *term = &v->terms[v->conditions++];
        while (term->column < v->fields && !matches(db, v->columns[term->column].name, name))
            ++term->column;
        if (term->column == v->fields || v->columns[term->column].binary ||
            !predicate(q, term, v->columns[term->column].text))
            return 0;
    } while (word(q, "AND"));
    return 1;
}

static int prepare_join(struct Database *db, struct View *out, const Unit *fields,
                        unsigned count, Unit tables[2][64], const Unit *q) {
    if (!count || !identifier(&q, tables[1]) || !compare(tables[0], tables[1]) ||
        !keyword(&q, "WHERE"))
        return 0;
    struct View *input = allocate(2 * sizeof(*input));
    if (!input)
        return 0;
    struct JoinField columns[MAX_FIELDS], a, b;
    int ok = 0;
    if (!open_table(db, &input[0], tables[0]) || !open_table(db, &input[1], tables[1]))
        goto done;
    for (unsigned i = 0; i < count; ++i) {
        if (i)
            ++fields;
        if (!join_field(db, &fields, tables, input, &columns[i]))
            goto done;
    }
    if (!join_field(db, &q, tables, input, &a) || *q++ != '=' ||
        !join_field(db, &q, tables, input, &b) || a.side == b.side)
        goto done;
    unsigned projected = count, order[MAX_ORDER], keys = 0;
    struct JoinField field;
    if (upper(*q) == 'A') {
        if (!keyword(&q, "AND") || !join_field(db, &q, tables, input, &field) ||
            !input[field.side].columns[field.index].text || !predicate(&q, &out->terms[0], 1) || *q)
            goto done;
        out->conditions = 1;
        out->terms[0].column = join_column(columns, &count, field);
        if (out->terms[0].column == MAX_FIELDS)
            goto done;
    } else if (*q) {
        if (!keyword(&q, "ORDER") || !keyword(&q, "BY"))
            goto done;
        do {
            if (keys)
                ++q;
            if (keys == MAX_ORDER || !join_field(db, &q, tables, input, &field) ||
                input[field.side].columns[field.index].binary)
                goto done;
            order[keys] = join_column(columns, &count, field);
            if (order[keys++] == MAX_FIELDS)
                goto done;
        } while (*q == ',');
        if (*q)
            goto done;
    }
    unsigned key[2];
    key[a.side] = a.index;
    key[b.side] = b.index;
    out->fields = count;
    ok = join_rows(db, out, input, columns, key) && (!keys || order_rows(out, order, keys));
    out->fields = projected;
done:
    discard(input[0].data.p);
    discard(input[1].data.p);
    discard(input);
    return ok;
}

static int prepare(struct Database *db, struct View *v, const Unit *q) {
    if (!keyword(&q, "SELECT"))
        return 0;
    spaces(&q);
    const Unit *fields = q;
    unsigned count = 0;
    Unit name[64], tables[2][64];
    Unit *table = tables[0];
    if (*q == '*')
        ++q;
    else
        for (;;) {
            if (++count > MAX_FIELDS || !identifier(&q, name))
                return 0;
            if (*q == '.') {
                ++q;
                if (!identifier(&q, name))
                    return 0;
            }
            if (*q != ',')
                break;
            ++q;
        }
    if (!keyword(&q, "FROM") || !identifier(&q, table))
        return 0;
    if (*q == ',')
        return prepare_join(db, v, fields, count, tables, q + 1);
    if (!open_table(db, v, table))
        return 0;
    unsigned total = v->fields;
    if (upper(*q) == 'W' && (!keyword(&q, "WHERE") || !conditions(db, v, table, &q)))
        return 0;
    if (*q && !order_table(db, v, table, q))
        return 0;
    if (count)
        v->fields = count;
    for (unsigned i = 0; i < count; ++i) {
        if (i)
            ++fields;
        if (!identifier(&fields, name))
            return 0;
        if (*fields == '.') {
            ++fields;
            if (compare(name, table) || !identifier(&fields, name))
                return 0;
        }
        unsigned j = 0;
        while (j < total && !matches(db, v->columns[j].name, name))
            ++j;
        if (j == total)
            return 0;
        v->projection[i] = j;
    }
    return 1;
}

// HOLD and FREE keep temporary rows in memory. A session holds them until
// it ends, so both only verify the table.
static int prepare_alter(struct Database *db, const Unit *q) {
    Unit table[64];
    if (!keyword(&q, "ALTER") || !keyword(&q, "TABLE") || !identifier(&q, table) ||
        !table_id(db, table))
        return 0;
    static const char *const words[] = {"HOLD", "FREE"};
    for (unsigned i = 0; i < 2; ++i) {
        const Unit *p = q;
        const char *word = words[i];
        while (*word && upper(*p) == *word)
            ++p, ++word;
        spaces(&p);
        if (!*word && !*p)
            return 1;
    }
    return 0;
}
