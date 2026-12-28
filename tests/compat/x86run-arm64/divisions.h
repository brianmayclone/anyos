#pragma once
#include "x86run.h"
#include "tasks.h"

void divisions_choose(struct task *task, int wide);
/* Checks the state of a division that failed, and goes on behind it. */
int divisions_failed(struct task *task, x86_thread *thread, const x86_event *event);
int divisions_right(const struct task *task, int wide);
