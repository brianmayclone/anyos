/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <objc/objc.h>
#include <stdarg.h>
#include <stdint.h>
typedef struct objc_method *Method; typedef struct objc_ivar *Ivar; typedef struct objc_category *Category; typedef struct objc_property *objc_property_t;
#ifdef __OBJC__
@class Protocol;
#else
typedef struct objc_object Protocol;
#endif
struct objc_method_description { SEL name; char *types; };
typedef struct { const char *name, *value; } objc_property_attribute_t;
/* For other languages that make classes. A hook gets the one before it, to ask that too. */
typedef BOOL (*objc_hook_getClass)(const char *name, Class *out); typedef BOOL (*objc_hook_getImageName)(Class c, const char **out); typedef const char *(*objc_hook_lazyClassNamer)(Class c);
OBJC_EXPORT void objc_setHook_getClass(objc_hook_getClass f, objc_hook_getClass *old); OBJC_EXPORT void objc_setHook_getImageName(objc_hook_getImageName f, objc_hook_getImageName *old); OBJC_EXPORT void objc_setHook_lazyClassNamer(objc_hook_lazyClassNamer f, objc_hook_lazyClassNamer *old);
struct objc_image_info; OBJC_EXPORT Class objc_readClassPair(Class c, const struct objc_image_info *info); OBJC_EXPORT Class _objc_realizeClassFromSwift(Class c, void *before); OBJC_EXPORT Class objc_loadClassref(Class *ref);
typedef uintptr_t objc_AssociationPolicy;
enum { OBJC_ASSOCIATION_ASSIGN = 0, OBJC_ASSOCIATION_RETAIN_NONATOMIC = 1, OBJC_ASSOCIATION_COPY_NONATOMIC = 3, OBJC_ASSOCIATION_RETAIN = 01401, OBJC_ASSOCIATION_COPY = 01403 };
OBJC_EXPORT Class object_getClass(id); OBJC_EXPORT Class object_setClass(id, Class); OBJC_EXPORT BOOL object_isClass(id);
OBJC_EXPORT id object_getIvar(id, Ivar); OBJC_EXPORT void object_setIvar(id, Ivar, id); OBJC_EXPORT void object_setIvarWithStrongDefault(id, Ivar, id);
OBJC_EXPORT Ivar object_setInstanceVariable(id, const char *, void *); OBJC_EXPORT Ivar object_getInstanceVariable(id, const char *, void **);
OBJC_EXPORT id object_copy(id, size_t); OBJC_EXPORT id object_dispose(id); OBJC_EXPORT void *object_getIndexedIvars(id);
OBJC_EXPORT Class objc_getClass(const char *); OBJC_EXPORT Class objc_getMetaClass(const char *); OBJC_EXPORT Class objc_lookUpClass(const char *);
OBJC_EXPORT Class objc_getRequiredClass(const char *); OBJC_EXPORT int objc_getClassList(Class *, int); OBJC_EXPORT Class *objc_copyClassList(unsigned *);
OBJC_EXPORT const char **objc_copyClassNamesForImage(const char *, unsigned *); OBJC_EXPORT const char **objc_copyImageNames(unsigned *); OBJC_EXPORT const char *class_getImageName(Class);
OBJC_EXPORT const char *class_getName(Class); OBJC_EXPORT BOOL class_isMetaClass(Class); OBJC_EXPORT Class class_getSuperclass(Class); OBJC_EXPORT Class class_setSuperclass(Class, Class);
OBJC_EXPORT int class_getVersion(Class); OBJC_EXPORT void class_setVersion(Class, int); OBJC_EXPORT size_t class_getInstanceSize(Class);
OBJC_EXPORT Ivar class_getInstanceVariable(Class, const char *); OBJC_EXPORT Ivar class_getClassVariable(Class, const char *); OBJC_EXPORT Ivar *class_copyIvarList(Class, unsigned *);
OBJC_EXPORT Method class_getInstanceMethod(Class, SEL); OBJC_EXPORT Method class_getClassMethod(Class, SEL); OBJC_EXPORT IMP class_getMethodImplementation(Class, SEL);
OBJC_EXPORT IMP class_getMethodImplementation_stret(Class, SEL); OBJC_EXPORT BOOL class_respondsToSelector(Class, SEL); OBJC_EXPORT Method *class_copyMethodList(Class, unsigned *);
OBJC_EXPORT BOOL class_conformsToProtocol(Class, Protocol *); OBJC_EXPORT Protocol *__unsafe_unretained *class_copyProtocolList(Class, unsigned *);
OBJC_EXPORT objc_property_t class_getProperty(Class, const char *); OBJC_EXPORT objc_property_t *class_copyPropertyList(Class, unsigned *);
OBJC_EXPORT const uint8_t *class_getIvarLayout(Class); OBJC_EXPORT const uint8_t *class_getWeakIvarLayout(Class);
OBJC_EXPORT void class_setIvarLayout(Class, const uint8_t *); OBJC_EXPORT void class_setWeakIvarLayout(Class, const uint8_t *);
OBJC_EXPORT BOOL class_addMethod(Class, SEL, IMP, const char *); OBJC_EXPORT IMP class_replaceMethod(Class, SEL, IMP, const char *);
OBJC_EXPORT BOOL class_addIvar(Class, const char *, size_t, uint8_t, const char *); OBJC_EXPORT BOOL class_addProtocol(Class, Protocol *);
OBJC_EXPORT BOOL class_addProperty(Class, const char *, const objc_property_attribute_t *, unsigned); OBJC_EXPORT void class_replaceProperty(Class, const char *, const objc_property_attribute_t *, unsigned);
OBJC_EXPORT id class_createInstance(Class, size_t); OBJC_EXPORT id objc_constructInstance(Class, void *); OBJC_EXPORT void *objc_destructInstance(id);
OBJC_EXPORT Class objc_allocateClassPair(Class, const char *, size_t); OBJC_EXPORT void objc_registerClassPair(Class); OBJC_EXPORT void objc_disposeClassPair(Class);
OBJC_EXPORT Class objc_initializeClassPair(Class, const char *, Class, Class); OBJC_EXPORT Class objc_duplicateClass(Class, const char *, size_t);
OBJC_EXPORT SEL method_getName(Method); OBJC_EXPORT IMP method_getImplementation(Method); OBJC_EXPORT const char *method_getTypeEncoding(Method); OBJC_EXPORT unsigned method_getNumberOfArguments(Method);
OBJC_EXPORT char *method_copyReturnType(Method); OBJC_EXPORT char *method_copyArgumentType(Method, unsigned); OBJC_EXPORT struct objc_method_description *method_getDescription(Method);
OBJC_EXPORT void method_getReturnType(Method, char *, size_t); OBJC_EXPORT void method_getArgumentType(Method, unsigned, char *, size_t);
OBJC_EXPORT IMP method_setImplementation(Method, IMP); OBJC_EXPORT void method_exchangeImplementations(Method, Method);
OBJC_EXPORT const char *ivar_getName(Ivar); OBJC_EXPORT const char *ivar_getTypeEncoding(Ivar); OBJC_EXPORT ptrdiff_t ivar_getOffset(Ivar);
OBJC_EXPORT const char *property_getName(objc_property_t); OBJC_EXPORT const char *property_getAttributes(objc_property_t);
OBJC_EXPORT objc_property_attribute_t *property_copyAttributeList(objc_property_t, unsigned *); OBJC_EXPORT char *property_copyAttributeValue(objc_property_t, const char *);
OBJC_EXPORT Protocol *objc_getProtocol(const char *); OBJC_EXPORT Protocol *__unsafe_unretained *objc_copyProtocolList(unsigned *);
OBJC_EXPORT BOOL protocol_conformsToProtocol(Protocol *, Protocol *); OBJC_EXPORT BOOL protocol_isEqual(Protocol *, Protocol *); OBJC_EXPORT const char *protocol_getName(Protocol *);
OBJC_EXPORT struct objc_method_description protocol_getMethodDescription(Protocol *, SEL, BOOL, BOOL);
OBJC_EXPORT struct objc_method_description *protocol_copyMethodDescriptionList(Protocol *, BOOL, BOOL, unsigned *);
OBJC_EXPORT objc_property_t protocol_getProperty(Protocol *, const char *, BOOL, BOOL); OBJC_EXPORT objc_property_t *protocol_copyPropertyList(Protocol *, unsigned *);
OBJC_EXPORT Protocol *__unsafe_unretained *protocol_copyProtocolList(Protocol *, unsigned *);
OBJC_EXPORT void objc_enumerationMutation(id); OBJC_EXPORT void objc_setEnumerationMutationHandler(void (*)(id)); OBJC_EXPORT void objc_setForwardHandler(void *, void *);
OBJC_EXPORT IMP imp_implementationWithBlock(id); OBJC_EXPORT id imp_getBlock(IMP); OBJC_EXPORT BOOL imp_removeBlock(IMP);
OBJC_EXPORT id objc_loadWeak(id *); OBJC_EXPORT void objc_destroyWeak(id *); OBJC_EXPORT id objc_storeWeak(id *, id);
OBJC_EXPORT void objc_setAssociatedObject(id, const void *, id, objc_AssociationPolicy); OBJC_EXPORT id objc_getAssociatedObject(id, const void *); OBJC_EXPORT void objc_removeAssociatedObjects(id);
#define _C_ID '@'
#define _C_CLASS '#'
#define _C_SEL ':'
