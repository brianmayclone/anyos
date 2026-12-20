/* Minimal freestanding C string support for linked native libraries. */
#include <stddef.h>
size_t strlen(const char *s) {
    const char *end = s;
    while (*end) ++end;
    return (size_t)(end - s);
}
