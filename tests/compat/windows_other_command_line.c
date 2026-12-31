// SPDX-License-Identifier: MIT
// Reads the command line of another program from its process block, as setups
// do to see whether an installation is still running.
typedef unsigned U;
typedef unsigned short W;
#define API(type) __declspec(dllimport) type __stdcall
API(U) NtQueryInformationProcess(U, U, void *, U, U *);
API(int) ReadProcessMemory(U, U, void *, U, U *);
API(int) CreateProcessW(const W *, W *, void *, void *, int, U, void *, const W *, void *, U *);
API(W *) GetCommandLineW(void);
API(U) OpenProcess(U, int, U);
API(int) TerminateProcess(U, U);
API(U) WaitForSingleObject(U, U);
API(int) CloseHandle(U);
API(U) GetLastError(void);
API(void) Sleep(U);
API(void) ExitProcess(U);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
enum { QUERY = 0x400, QUERY_AND_READ = 0x410 };

void mainCRTStartup(void) {
    static const W mark[] = L" /waiting-child";
    enum { MARK = sizeof mark / sizeof *mark };
    const W *own = GetCommandLineW();
    static W line[600], seen[600];
    U n = 0;
    while (own[n] && n < 500) line[n] = own[n], ++n;
    if (n && own[n - 1] == 'd') {
        Sleep(20000);
        ExitProcess(0);
    }
    for (U i = 0; i < MARK; ++i) line[n + i] = mark[i];
    static U start[17] = {sizeof start}, child[4];
    CHECK(CreateProcessW(0, line, 0, 0, 0, 0, 0, 0, start, child));
    U other = OpenProcess(QUERY_AND_READ, 0, child[2]);
    CHECK(other && other != child[0]);
    U basic[6], done, parameters = 0;
    CHECK(!NtQueryInformationProcess(other, 0, basic, sizeof basic, &done));
    CHECK(basic[4] == child[2] && basic[1]);
    CHECK(ReadProcessMemory(other, basic[1] + 0x10, &parameters, 4, &done) && parameters);
    struct { W bytes, room; U text; } string;
    CHECK(ReadProcessMemory(other, parameters + 0x40, &string, sizeof string, &done));
    CHECK(string.bytes == 2 * (n + MARK - 1) && string.text);
    CHECK(ReadProcessMemory(other, string.text, seen, string.bytes, &done) && done == string.bytes);
    for (U i = 0; i < n + MARK - 1; ++i) CHECK(seen[i] == line[i]);
    // The right to ask for the state does not include the memory.
    U asking = OpenProcess(QUERY, 0, child[2]);
    CHECK(asking && !NtQueryInformationProcess(asking, 0, basic, sizeof basic, &done) && basic[1]);
    done = 77;
    CHECK(!ReadProcessMemory(asking, basic[1] + 0x10, &parameters, 4, &done) && GetLastError() == 5 && !done);
    CloseHandle(asking);
    CHECK(TerminateProcess(child[0], 0) && !WaitForSingleObject(child[0], 5000));
    CloseHandle(other);
    ExitProcess(0);
}
