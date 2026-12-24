/* Programs get fixed answers instead of the addresses of kernel tables. */
#include <stdint.h>
#include <stdio.h>
#include <string.h>

struct __attribute__((packed)) table { uint16_t limit; uint64_t base; };

int main(void)
{
    struct table g, i, again;
    uint64_t sw = 0, ldt = ~0ull, task = ~0ull;
    uint16_t mem = 0;
    memset(&g, 0xaa, sizeof g);
    __asm__ volatile("sgdt %0" : "=m"(g));
    __asm__ volatile("sidt 8(%1)" : "=m"(*(char (*)[32])&(char[32]){0}) : "r"((char *)&i - 8) : "memory");
    __asm__ volatile("smsw %0" : "=r"(sw));
    __asm__ volatile("smsw %0" : "=m"(mem));
    __asm__ volatile("sldt %0" : "=r"(ldt));
    __asm__ volatile("str %0" : "=r"(task));
    for (int n = 0; n < 1000; n++) {
        __asm__ volatile("sgdt %0" : "=m"(again));
        if (memcmp(&again, &g, sizeof g)) { puts("linux_table_registers: FAIL changes"); return 1; }
    }
    printf("gdt %llx idt %llx msw %llx ldt %llx tr %llx\n", (unsigned long long)g.base, (unsigned long long)i.base,
           (unsigned long long)sw, (unsigned long long)ldt, (unsigned long long)task);
    if ((sw & 1) == 0 || mem != (uint16_t)sw) { puts("linux_table_registers: FAIL msw"); return 1; }
    puts("linux_table_registers: PASS");
    return 0;
}
