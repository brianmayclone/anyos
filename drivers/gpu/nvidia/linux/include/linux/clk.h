/* SPDX-License-Identifier: MIT
 * Only Tegra processors have these clocks. */
#pragma once
struct clk;
static inline unsigned long clk_get_rate(struct clk *clk) { return 0; }
