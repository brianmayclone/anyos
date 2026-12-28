// SPDX-License-Identifier: MIT
// Run the shared class table checks without the machine-wide HKCR fixture.
#include "class_probe.h"

static U cookie;
static U revoke_in_query(Server *s, const Id *iid, void **out) {
    // Revocation hides the cookie immediately, but the current lookup
    // must keep its factory reference until QueryInterface returns.
    CHECK(61, !CoRevokeClassObject(cookie) && s->refs == 2);
    return query(s, iid, out);
}
static const void *const reentrant[] = {revoke_in_query, add, release, create, lock};

void mainCRTStartup(void) {
    CHECK(60, !CoInitializeEx(0, 2));
    classes();

    Server temp = {reentrant, 1};
    CHECK(62, !CoRegisterClassObject(&cls, &temp, 1, 1, &cookie));
    CHECK(63, !get(1) && temp.refs == 1 && CoRevokeClassObject(cookie) == 0x80070057u);

    // Only the last uninitialization tears down this STA's registrations.
    CHECK(64, CoInitializeEx(0, 2) == 1);
    CHECK(65, !CoRegisterClassObject(&cls, &server, 4, 1, &cookie));
    CoUninitialize();
    CHECK(66, !get(4) && server.refs == 2);
    CoUninitialize();
    CHECK(67, server.refs == 1);
    CHECK(68, !CoInitializeEx(0, 2) && get(4) == 0x80040154u);
    CHECK(69, CoRevokeClassObject(cookie) == 0x80070057u);
    CoUninitialize();
    ExitProcess(42);
}
