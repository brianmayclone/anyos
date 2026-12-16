// Freestanding PE32+ test for anyOS WXE. No Windows SDK or runtime required.
// The host test checks the final marker, process ID and exit code.
typedef unsigned int DWORD;
typedef void *HANDLE;
#define IMPORT __declspec(dllimport)

IMPORT HANDLE GetStdHandle(DWORD);
IMPORT int WriteFile(HANDLE, const void *, DWORD, DWORD *, void *);
IMPORT int ReadFile(HANDLE, void *, DWORD, DWORD *, void *);
IMPORT HANDLE CreateFileA(const char *, DWORD, DWORD, void *, DWORD, DWORD,
                          HANDLE);
IMPORT int CloseHandle(HANDLE);
IMPORT DWORD GetCurrentProcessId(void);
IMPORT DWORD GetCurrentThreadId(void);
IMPORT void SetLastError(DWORD);
IMPORT DWORD GetLastError(void);
IMPORT HANDLE GetProcessHeap(void);
IMPORT void *HeapAlloc(HANDLE, DWORD, unsigned long long);
IMPORT int HeapFree(HANDLE, DWORD, void *);
IMPORT __declspec(noreturn) void ExitProcess(DWORD);

void mainCRTStartup(void) {
  const char path[] = "C:\\compat.txt";
  const char data[] = "anyOS";
  DWORD count = 0;
  DWORD pid = GetCurrentProcessId();
  if (pid <= 1 || pid != GetCurrentThreadId())
    ExitProcess(10);
  SetLastError(1234);
  if (GetLastError() != 1234)
    ExitProcess(11);

  HANDLE heap = GetProcessHeap();
  char *buf = HeapAlloc(heap, 0, 64);
  if (!buf)
    ExitProcess(12);
  HANDLE file = CreateFileA(path, 0x40000000, 0, 0, 2, 0, 0);
  if (file == (HANDLE)-1)
    ExitProcess(13);
  if (!WriteFile(file, data, sizeof(data), &count, 0) || count != sizeof(data))
    ExitProcess(14);
  if (!CloseHandle(file))
    ExitProcess(15);
  file = CreateFileA(path, 0x80000000, 0, 0, 3, 0, 0);
  if (file == (HANDLE)-1)
    ExitProcess(16);
  count = 0;
  if (!ReadFile(file, buf, 64, &count, 0) || count != sizeof(data))
    ExitProcess(17);
  for (DWORD i = 0; i < count; ++i)
    if (buf[i] != data[i])
      ExitProcess(18);
  if (!CloseHandle(file) || !HeapFree(heap, 0, buf))
    ExitProcess(19);

  char message[] = "WXE_OK pid=0000000000\r\n";
  for (int i = sizeof(message) - 4; pid; --i, pid /= 10)
    message[i] = '0' + pid % 10;
  count = 0;
  if (!WriteFile(GetStdHandle((DWORD)-11), message, sizeof(message) - 1, &count,
                 0) ||
      count != sizeof(message) - 1)
    ExitProcess(20);
  ExitProcess(37);
}
