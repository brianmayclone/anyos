// Shared by the files for services in processes of their own (NSXPC…).
//
// Both sides hold one end of a pair of sockets. A message is a head and an
// archived dictionary; descriptors of files follow it, one byte each. New
// connections go as descriptors through a "control" socket, which belongs to a
// listener and which its endpoints share.
#pragma once
#import "../private.h"
#import <Foundation/NSXPCConnection.h>
#include <pthread.h>

// ---- interfaces
@interface NSXPCInterface (MXE)
- (const char *)_typesOf:(SEL)s;
@end

// ---- messages (xpcmessage.m)
enum { XPC_CALL, XPC_REPLY, XPC_FAILED, XPC_RELEASE };

// What travels next to a message.
@interface MXEXPCParcel : NSObject {
@public
  NSXPCConnection *_connection;
  NSMutableArray *_handles; // of files, in the order of their numbers
}
@end

// Write and read whole messages. `_MXEReceive` gives nil at the end.
PRIVATE BOOL _MXESend(int socket, NSDictionary *message, MXEXPCParcel *parcel);
PRIVATE NSDictionary *_MXEReceive(int socket, MXEXPCParcel *parcel);
enum { XPC_GREETING = 1 }; // bytes that a service sends first on each connection it takes
PRIVATE void _MXEServiceDoubt(int process);
PRIVATE BOOL _MXESendDescriptor(int control, int descriptor, int number);
PRIVATE int _MXEReceiveDescriptor(int control, int *number);
PRIVATE void _MXEPair(int ends[2]);

// The arguments of a call from `first` on, by their number. A block for the
// answer goes to `reply`.
PRIVATE NSDictionary *_MXEPack(NSInvocation *i, NSUInteger first, NSXPCInterface *kind, SEL s, BOOL ofReply, NSXPCConnection *c, id *reply);
PRIVATE void _MXEUnpack(NSDictionary *arguments, NSInvocation *i, NSUInteger first, NSXPCInterface *kind, SEL s, BOOL ofReply, NSXPCConnection *c);

// ---- blocks with any arguments (xpcblock.m)
// Makes a block of the given signature that hands its arguments to `called`.
PRIVATE id _MXEMakeBlock(const char *signature, void (^called)(NSInvocation *));
PRIVATE void _MXECallBlock(id block, NSInvocation *i);

// ---- connections (xpcconnection.m)
@interface MXERemote : NSObject { // stands for an object on the other side
@public
  NSXPCConnection *_connection;
  NSXPCInterface *_kind;
  NSUInteger _number; // 0: the object that the other side exports
  void (^_failed)(NSError *);
  BOOL _waits, _owned;
}
@end
@interface NSXPCConnection (MXE)
- (id)_initWithSocket:(int)s process:(int)p;
- (NSUInteger)_export:(id)o as:(NSXPCInterface *)kind;
- (MXERemote *)_remote:(NSUInteger)number as:(NSXPCInterface *)kind;
- (void)_send:(NSInvocation *)i to:(MXERemote *)r;
- (void)_reply:(NSNumber *)number as:(NSXPCInterface *)kind selector:(SEL)s with:(NSInvocation *)i;
- (void)_dropped:(NSNumber *)number;
- (void)_forget:(NSUInteger)number;
@end

// ---- services (xpcservice.m)
@interface NSXPCListenerEndpoint (MXE)
- (int)_control;
- (id)_initWithControl:(int)c;
@end
PRIVATE BOOL _MXEServiceExists(NSString *name);
// Starts the service if it does not run. Gives a socket, or -1.
PRIVATE int _MXEServiceConnect(NSString *name, int *process);
