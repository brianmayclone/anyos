// Passwords that outlive the program, in the anyOS keyring.
#pragma once
#import <Foundation/Foundation.h>
// Adds what earlier runs have kept. Call it before each use: without a
// connection to the desktop, and after an error, it tries again. False if there
// may be passwords that are not in `items`.
BOOL kept_load(NSMutableArray *items);
// False if the keyring did not take it. True as well if it keeps nothing for
// this program, whose passwords then end with it.
BOOL kept_store(NSMutableDictionary *item);
BOOL kept_delete(NSDictionary *item);
// The number of its record is no attribute of an item.
extern NSString *const kept_number;
