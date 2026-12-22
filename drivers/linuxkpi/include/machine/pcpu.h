/* SPDX-License-Identifier: MIT
 * FreeBSD finds the current thread and processor through %gs, which belongs
 * to the kernel here. Everything goes through two functions instead. */
#ifndef ANYOS_MACHINE_PCPU_H
#define ANYOS_MACHINE_PCPU_H
#include_next <machine/pcpu.h>

struct thread *anyos_thread(void);
struct pcpu *anyos_processor(void);

#undef PCPU_GET
#undef PCPU_ADD
#undef PCPU_PTR
#undef PCPU_SET
#undef get_pcpu
#define get_pcpu()		anyos_processor()
#define PCPU_PTR(member)	(&anyos_processor()->pc_##member)
#define PCPU_GET(member)	(*PCPU_PTR(member))
#define PCPU_SET(member, val)	((void)(PCPU_GET(member) = (val)))
#define PCPU_ADD(member, val)	((void)__sync_fetch_and_add(PCPU_PTR(member), (val)))
#endif
