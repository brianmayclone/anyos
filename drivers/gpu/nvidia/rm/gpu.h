/* SPDX-License-Identifier: MIT */
#pragma once
#include "port.h"
#include "nv.h"

/* No translation between the card and memory, so nothing to remember. */
struct nv_dma_device { int unused; };
struct os_work_queue { struct queue queue; };

/* The cores ignore this argument in builds without separate stacks. */
extern nvidia_stack_t any_stack;
extern struct queue common_queue;
extern nv_parm_t nv_parms[];

struct gpu {
	nv_state_t nv; /* first, the core passes this pointer around */
	struct gpu *next;
	struct ak_pci *pci;
	nv_dma_device_t dma;
	struct os_work_queue work;
	struct ak_semaphore *fault, *late;
	struct timer recovery;
	int irq, started;
	unsigned index;
};
extern struct gpu *gpus;

struct ak_pci *pci_find(unsigned bus, unsigned slot, unsigned function);
int map_kind(NvU32 cache);
void picture_show(void); /* picture.c */
