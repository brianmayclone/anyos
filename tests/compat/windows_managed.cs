// SPDX-License-Identifier: MIT
using System.Runtime.InteropServices;

static class ManagedProbe {
    [DllImport("kernel32.dll")]
    static extern uint GetCurrentProcessId();

    static int Main() {
        var ids = new uint[] { GetCurrentProcessId(), GetCurrentProcessId() };
        return ids[0] != 0 && ids[0] == ids[1] ? 42 : 13;
    }
}
