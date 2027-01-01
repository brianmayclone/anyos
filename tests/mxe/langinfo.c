// Explicit locales must not replace the thread's locale.
#include <locale.h>
#include <langinfo.h>
#include <stdio.h>
#include <string.h>

static int checks, failures;
#define CHECK(x) do { checks++; if (!(x)) { failures++; printf("FAIL %d: %s\n", __LINE__, #x); } } while (0)

static int matches(locale_t locale, nl_item item, const char *expected) {
    const char *value = nl_langinfo_l(item, locale);
    return value && !strcmp(value, expected);
}

int main(void) {
    locale_t c = newlocale(LC_ALL_MASK, "C", NULL);
    locale_t utf = newlocale(LC_ALL_MASK, "C.UTF-8", NULL);
    CHECK(c && utf);
    if (c && utf) {
        locale_t saved = uselocale(utf);
        CHECK(saved != NULL);
        if (!saved) goto cleanup;
        CHECK(MB_CUR_MAX_L(c) == 1 && MB_CUR_MAX_L(utf) > 1);
        CHECK(matches(c, CODESET, "US-ASCII"));
        CHECK(uselocale(NULL) == utf);
        CHECK(matches(LC_C_LOCALE, CODESET, "US-ASCII"));
        CHECK(matches(c, D_FMT, "%m/%d/%y"));
        CHECK(matches(c, RADIXCHAR, "."));
        CHECK(matches(c, THOUSEP, ""));
        CHECK(matches(c, 9999, ""));
        CHECK(uselocale(c) == utf);
        CHECK(matches(utf, CODESET, "UTF-8"));
        CHECK(uselocale(saved) == c);
    }
cleanup:
    if (c) freelocale(c);
    if (utf) freelocale(utf);
    printf("langinfo: %d checks, %d failures\n", checks, failures);
    return failures != 0;
}
