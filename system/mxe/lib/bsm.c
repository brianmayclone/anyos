// libbsm: who has sent a message. The layout of the token is that of the trailer.
#include <mach/message.h>
#include <sys/types.h>
pid_t audit_token_to_pid(audit_token_t t) { return (pid_t)t.val[5]; }
uid_t audit_token_to_euid(audit_token_t t) { return t.val[1]; }
gid_t audit_token_to_egid(audit_token_t t) { return t.val[2]; }
uid_t audit_token_to_ruid(audit_token_t t) { return t.val[3]; }
gid_t audit_token_to_rgid(audit_token_t t) { return t.val[4]; }
