// SPDX-License-Identifier: MIT
// msacm32.dll answers on both architectures. Without a codec a conversion is
// refused with the documented results. Exits with 0 or a line number.
#include <windows.h>
#include <mmreg.h>
#include <msacm.h>
#include <stdio.h>
#define CHECK(x) do { if (!(x)) { printf("line %d\n", __LINE__); fflush(stdout); ExitProcess(__LINE__); } } while (0)
int main(void) {
    CHECK(acmGetVersion() >= 0x03320000);
    WAVEFORMATEX from = {.wFormatTag = 0x7777, .nChannels = 1, .nSamplesPerSec = 8000, .nAvgBytesPerSec = 8000, .nBlockAlign = 1}, to = {.wFormatTag = WAVE_FORMAT_PCM};
    CHECK(acmFormatSuggest(NULL, &from, &to, sizeof to, ACM_FORMATSUGGESTF_WFORMATTAG) != MMSYSERR_NOERROR);
    HACMSTREAM stream = (HACMSTREAM)1;
    CHECK(acmStreamOpen(&stream, NULL, &from, &to, NULL, 0, 0, 0) == ACMERR_NOTPOSSIBLE && !stream);
    DWORD bytes = 5;
    CHECK(acmStreamSize(NULL, 100, &bytes, ACM_STREAMSIZEF_SOURCE) == MMSYSERR_INVALHANDLE);
    ACMSTREAMHEADER h = {.cbStruct = sizeof h};
    CHECK(acmStreamPrepareHeader(NULL, &h, 0) == MMSYSERR_INVALHANDLE && acmStreamConvert(NULL, &h, 0) == MMSYSERR_INVALHANDLE);
    CHECK(acmStreamUnprepareHeader(NULL, &h, 0) == MMSYSERR_INVALHANDLE && acmStreamClose(NULL, 0) == MMSYSERR_INVALHANDLE);
    return 0;
}
