// Gives a class its CFTypeID, for objects that are used through functions of C.
#pragma once
#include <CoreFoundation/CoreFoundation.h>
#include <CoreFoundation/CFRuntime.h>
#include <dispatch/dispatch.h>
#define CF_TYPE(Name) static CFTypeID Name##_id; CFTypeID Name##GetTypeID(void) { static dispatch_once_t o; dispatch_once(&o, ^{ static const CFRuntimeClass k = {.className = #Name}; Name##_id = _CFRuntimeRegisterClass(&k); }); return Name##_id; }
#define TYPE_ID(Name) - (CFTypeID)_cfTypeID { return Name##GetTypeID(); }
