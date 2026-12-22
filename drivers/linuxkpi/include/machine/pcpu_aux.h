/* SPDX-License-Identifier: MIT */
#ifndef ANYOS_MACHINE_PCPU_AUX_H
#define ANYOS_MACHINE_PCPU_AUX_H
#include_next <machine/pcpu_aux.h>
#undef curthread
#define curthread anyos_thread()
#endif
