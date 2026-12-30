// Product queries that name an installation context (Windows Installer 3.0).
// WXE has one inventory. The package itself tells whether it belongs to the
// machine or to the user.
enum { CONTEXT_USER = 2, CONTEXT_MACHINE = 4, CONTEXT_ALL = 7 };

static unsigned product_context(const Unit *product, unsigned *context) {
    Unit package[256], scope[8];
    unsigned size = 8;
    *context = CONTEXT_MACHINE;
    unsigned status = local_package(product, package);
    if (status)
        return indexed_product(product) ? 0 : status;
    status = property_row(package, L"ALLUSERS", scope, &size);
    if (status == UNKNOWN_PROPERTY || (!status && !*scope))
        *context = CONTEXT_USER;
    return 0;
}

unsigned API MsiGetProductInfoExW(const Unit *product, const Unit *sid, unsigned context,
                                  const Unit *property, Unit *out, unsigned *size) {
    if (!guid(product) || !property || (out && !size) ||
        (context != 1 && context != CONTEXT_USER && context != CONTEXT_MACHINE) ||
        (sid && context == CONTEXT_MACHINE))
        return INVALID;
    unsigned actual, status = product_context(product, &actual);
    if (status)
        return status;
    if (actual != context)
        return UNKNOWN_PRODUCT;
    return MsiGetProductInfoW(product, property, out, size);
}

unsigned API MsiEnumProductsExW(const Unit *product, const Unit *sid, unsigned contexts, unsigned n,
                                Unit *found, unsigned *context, Unit *owner, unsigned *owner_size) {
    if ((product && !guid(product)) || !contexts || contexts & ~CONTEXT_ALL ||
        (owner && !owner_size) || (sid && contexts == CONTEXT_MACHINE))
        return INVALID;
    for (unsigned i = 0;; ++i) {
        Unit code[39];
        if (product) {
            if (i)
                return NO_MORE;
            for (unsigned j = 0; j < 39; ++j)
                code[j] = upper(product[j]);
        } else {
            unsigned status = enum_products(NULL, i, code);
            if (status)
                return status;
        }
        unsigned actual;
        if (product_context(code, &actual)) {
            if (product)
                return UNKNOWN_PRODUCT;
            continue;
        }
        if (!(actual & contexts) || n--)
            continue;
        if (found)
            for (unsigned j = 0; j < 39; ++j)
                found[j] = code[j];
        if (context)
            *context = actual;
        // The current user is the only one, and needs no further name.
        if (owner_size && !copy(L"", owner, owner_size))
            return MORE_DATA;
        return 0;
    }
}

// Queries, repair and removal use the package kept at installation time. An
// additional source is checked and accepted, but never needed again.
unsigned API MsiSourceListAddSourceExW(const Unit *product, const Unit *sid, unsigned context,
                                       unsigned options, const Unit *source, unsigned index) {
    (void)index;
    unsigned kind = options & 0x3fffffff;
    if (!guid(product) || !source || !*source || (kind != 1 && kind != 2) ||
        (context != 1 && context != CONTEXT_USER && context != CONTEXT_MACHINE) ||
        (sid && context == CONTEXT_MACHINE))
        return INVALID;
    if (options & 0x40000000)
        return 1647; // ERROR_UNKNOWN_PATCH
    unsigned actual, status = product_context(product, &actual);
    if (status)
        return status;
    return actual == context ? 0 : UNKNOWN_PRODUCT;
}

// WXE keeps the package itself and no list of places to find it again.
unsigned API MsiSourceListClearAllW(const Unit *product, const Unit *user, unsigned reserved) {
    (void)user;
    unsigned context;
    return !guid(product) || reserved ? INVALID : product_context(product, &context);
}
unsigned API MsiSourceListGetInfoW(const Unit *product, const Unit *sid, unsigned context, unsigned options,
                                   const Unit *property, Unit *out, unsigned *size) {
    static const Unit *const none[] = {L"MediaPackagePath", L"DiskPrompt", L"LastUsedSource", L"LastUsedType"};
    if (options != 0x40000000 && options)
        return INVALID;
    unsigned status = MsiSourceListAddSourceExW(product, sid, context, options | 1, L".", 0);
    if (status)
        return status;
    if (!property || (out && !size))
        return INVALID;
    for (unsigned i = 0; i < 4; ++i)
        if (!compare(property, none[i]))
            return copy(L"", out, size) ? 0 : MORE_DATA;
    if (compare(property, L"PackageName"))
        return UNKNOWN_PROPERTY;
    Unit package[256];
    status = local_package(product, package);
    if (status)
        return status;
    unsigned name = 0;
    for (unsigned i = 0; package[i]; ++i)
        if (package[i] == '\\')
            name = i + 1;
    return copy(package + name, out, size) ? 0 : MORE_DATA;
}
