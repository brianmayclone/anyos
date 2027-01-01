// SPDX-License-Identifier: MIT
// The size of a whole stream, however much of it has been read, the length of
// a text, or 4 for a number.
unsigned API MsiRecordDataSize(unsigned record, unsigned field) {
    lock_slots();
    struct Slot *s = lookup(record, RECORD);
    if (!s)
        return finish(0);
    struct Cursor *cursor;
    if (binary_field(s, field))
        return finish(open_cursor(s, field, &cursor) ? 0 : cursor->data.n);
    struct RecordField f;
    Unit *scratch = NULL;
    unsigned size = 0;
    if (!read_field(s, field, &f, &scratch)) {
        if (!f.text)
            size = f.number == INT32_MIN ? 0 : 4;
        else
            while (f.text[size])
                ++size;
    }
    discard(scratch);
    return finish(size);
}

// WXE installs a package as it is and does not change its tables.
unsigned API MsiDatabaseApplyTransformW(unsigned database, const Unit *file, unsigned ignored) {
    (void)database, (void)file, (void)ignored;
    return 120; // ERROR_CALL_NOT_IMPLEMENTED
}
