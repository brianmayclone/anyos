// Names of the progress of copying files.
#include <CoreFoundation/CoreFoundation.h>
#define NAME(k, v) const CFStringRef k = CFSTR(v);
NAME(kFSOperationBytesCompleteKey, "FSOperationBytesCompleteKey") NAME(kFSOperationTotalBytesKey, "FSOperationTotalBytesKey")
