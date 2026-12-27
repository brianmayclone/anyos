// Compiles an app before it starts. The result lies beside the package, where
// the app can read but not change it. Android checks that it fits the package
// and the system, and otherwise runs the app as if there were none.
#pragma once

// The kind of code to make ("+COMPILE=verify" or "speed"), or NULL for an
// ordinary start.
const char* ahead_wanted(int count, char** args);
// Make an empty folder for the result of `apk`, which belongs to `owner`.
const char* ahead_begin(const char* apk, unsigned owner);
// Put a complete result in place of the old one, or drop an incomplete one.
int ahead_finish(const char* apk, int complete);
// The folder with the result of `apk` below `root`, if there is one.
const char* ahead_result(const char* root, const char* apk);
// Run the compiler and end. Everything is in place for the app, except its data.
_Noreturn void ahead_run(const char* kind, char** env);
