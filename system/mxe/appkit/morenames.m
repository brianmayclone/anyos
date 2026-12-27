// Names that programs look up and MXE itself does not use.
#import <Foundation/Foundation.h>
#define NAME(k, v) NSString *const k = @v;
NAME(NSApplicationDidHideNotification, "NSApplicationDidHideNotification")
NAME(NSApplicationDidUnhideNotification, "NSApplicationDidUnhideNotification")
NAME(NSDeviceResolution, "NSDeviceResolution")
NAME(NSFontWeightTrait, "NSCTFontWeightTrait")
NAME(NSFontWidthTrait, "NSCTFontProportionTrait")
NAME(NSPICTPboardType, "Apple PICT pasteboard type")
NAME(NSPrintSavePath, "NSSavePath")
NAME(NSWorkspaceSessionDidBecomeActiveNotification, "NSWorkspaceSessionDidBecomeActiveNotification")
