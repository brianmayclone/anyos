"""Isolated test realm only. Use its TERMSRV keytab via KRB5_KTNAME."""
import sys

import gssapi

context = gssapi.SecurityContext(usage="accept")
for step in range(3):
    data = bytes.fromhex(sys.stdin.readline())
    if step == 0:
        reply = context.step(data)
        assert context.complete
        assert str(context.initiator_name) == "alice@LAB.TEST"
    elif step == 1:
        result = context.unwrap(data)
        assert result.encrypted
        reply = result.message
    else:
        reply = context.wrap(data, encrypt=True).message
    print(reply.hex(), flush=True)
