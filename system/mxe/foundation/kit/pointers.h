// Places that hold an object, a weak reference or a plain pointer, as the options say.
#pragma once
#import <Foundation/NSPointerTables.h>

void pointer_put(NSPointerFunctionsOptions o, void **to, const void *p);
// Objects come back autoreleased, a weak one that is gone as nil.
void *pointer_take(NSPointerFunctionsOptions o, void **from);
void pointer_drop(NSPointerFunctionsOptions o, void **at);
