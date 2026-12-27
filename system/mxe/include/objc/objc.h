/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <Availability.h>
#include <sys/cdefs.h>
#include <sys/types.h>
#ifdef __cplusplus
#define OBJC_EXPORT extern "C" __attribute__((visibility("default")))
#else
#define OBJC_EXPORT extern __attribute__((visibility("default")))
#endif
#if !__OBJC__
typedef struct objc_class *Class; typedef struct objc_object { Class isa; } *id;
#endif
typedef struct objc_selector *SEL;
#ifdef OBJC_OLD_DISPATCH_PROTOTYPES
typedef id (*IMP)(id, SEL, ...);
#else
typedef void (*IMP)(void);
#endif
#if __OBJC_BOOL_IS_BOOL
typedef bool BOOL;
#else
typedef signed char BOOL;
#endif
#ifndef YES
#define YES __objc_yes
#define NO __objc_no
#endif
#ifndef __OBJC__
#undef YES
#undef NO
#define YES ((BOOL)1)
#define NO ((BOOL)0)
#endif
#if defined(__cplusplus)
#define __DARWIN_NULL nullptr
#else
#define __DARWIN_NULL ((void *)0)
#endif
#ifndef Nil
#define Nil __DARWIN_NULL
#define nil __DARWIN_NULL
#endif
OBJC_EXPORT const char *sel_getName(SEL); OBJC_EXPORT SEL sel_registerName(const char *); OBJC_EXPORT SEL sel_getUid(const char *);
OBJC_EXPORT BOOL sel_isEqual(SEL, SEL); OBJC_EXPORT BOOL sel_isMapped(SEL); OBJC_EXPORT const char *object_getClassName(id);
