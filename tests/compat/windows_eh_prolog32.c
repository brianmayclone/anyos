// SPDX-License-Identifier: MIT
// PE32 MSVCRT _EH_prolog receives the exception handler in EAX. Install
// a real predecessor so a hardcoded end-of-chain marker cannot pass.
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(unsigned);
extern unsigned __cdecl probe(void);
unsigned saved_sp;

__asm__(
    ".text\n"
    "_continue_search:\n"
    "movl $1, %eax\n"
    "ret\n"
    "_handler:\n"
    "movl $1, %eax\n"
    "ret\n"
    ".globl _probe\n"
    "_probe:\n"
    "pushl %ebp\n"
    "pushl %ebx\n"
    "pushl %esi\n"
    "pushl %edi\n"
    "pushl $_continue_search\n"
    "pushl %fs:0\n"
    "movl %esp, _saved_sp\n"
    "movl %esp, %fs:0\n"
    "movl $0x13572468, %ebp\n"
    "movl $_handler, %eax\n"
    "call *__imp___EH_prolog\n"
    // Snapshot the returned stack and chain. Restore from the saved
    // stack independently of the helper's ESP, EBP and chain contents.
    "movl %esp, %ecx\n"
    "movl %fs:0, %edx\n"
    "movl _saved_sp, %ebx\n"
    "leal -16(%ebx), %esp\n"
    "movl (%ebx), %eax\n"
    "movl %eax, %fs:0\n"
    "movl $1, %eax\n"
    "cmpl %esp, %ecx\n"
    "jne 1f\n"
    "incl %eax\n"
    "cmpl %ecx, %edx\n"
    "jne 1f\n"
    "incl %eax\n"
    "cmpl %ebx, (%ecx)\n"
    "jne 1f\n"
    "incl %eax\n"
    "cmpl $_handler, 4(%ecx)\n"
    "jne 1f\n"
    "incl %eax\n"
    "cmpl $-1, 8(%ecx)\n"
    "jne 1f\n"
    "incl %eax\n"
    "cmpl $0x13572468, 12(%ecx)\n"
    "jne 1f\n"
    "incl %eax\n"
    "leal 12(%ecx), %ebx\n"
    "cmpl %ebx, %ebp\n"
    "jne 1f\n"
    "xorl %eax, %eax\n"
    "1:\n"
    "addl $24, %esp\n"
    "popl %edi\n"
    "popl %esi\n"
    "popl %ebx\n"
    "popl %ebp\n"
    "ret\n");

void mainCRTStartup(void) {
    unsigned before, after;
    __asm__ volatile("movl %%fs:0,%0" : "=r"(before) : : "memory");
    unsigned result = probe();
    __asm__ volatile("movl %%fs:0,%0" : "=r"(after) : : "memory");
    ExitProcess(before == after ? result : 8);
}
