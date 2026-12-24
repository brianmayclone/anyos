// SPDX-License-Identifier: MIT
#pragma once
typedef struct { u16 year, month, weekday, day, hour, minute, second, ms; } SystemTime;
typedef struct { SystemTime st; u16 day_of_year; } Udate;
