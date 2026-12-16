// Exercise USER32 on the desktop with both encodings and different results.
__declspec(dllimport) int MessageBoxA(void *, const char *, const char *,
                                      unsigned);
__declspec(dllimport) int MessageBoxW(void *, const unsigned short *,
                                      const unsigned short *, unsigned);
__declspec(dllimport) void ExitProcess(unsigned);
void mainCRTStartup(void) {
  if (MessageBoxW(0, L"Open the next window?  \u00b7  Press Enter",
                  L"Windows \u2014 WXE", 4) != 6)
    ExitProcess(90);
  if (MessageBoxA(0, "Cancel this operation with Escape.", "Windows - WXE",
                  1) != 2)
    ExitProcess(91);
  ExitProcess(42);
}
