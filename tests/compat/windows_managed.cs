// SPDX-License-Identifier: MIT
using System.Runtime.InteropServices;

static class ManagedProbe {
    [DllImport("kernel32.dll")]
    static extern uint GetCurrentProcessId();

    static int Main(string[] args) {
        if (args.Length != 0 &&
            (args.Length != 2 || args[0] != "alpha" || args[1] != "beta"))
            return 14;
        var ids = new uint[] { GetCurrentProcessId(), GetCurrentProcessId() };
        if (ids[0] == 0 || ids[0] != ids[1]) return 13;
        return args.Length == 0 ? 42 : 43;
    }
}
