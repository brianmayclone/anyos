// SPDX-License-Identifier: MIT
// Functions of d3dcompiler_47.dll that vkd3d-utils does not have: those that
// work with files.
#include <windows.h>
#include <vkd3d_d3dcommon.h>
#include <vkd3d_d3dcompiler.h>
#include <stdint.h>

static HRESULT last_error(void) { return HRESULT_FROM_WIN32(GetLastError()); }

HRESULT WINAPI D3DReadFileToBlob(const WCHAR *name, ID3DBlob **contents) {
    if (!name || !contents)
        return E_INVALIDARG;
    *contents = NULL;
    HANDLE file = CreateFileW(name, GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
    if (file == INVALID_HANDLE_VALUE)
        return last_error();
    LARGE_INTEGER size;
    ID3DBlob *blob = NULL;
    HRESULT result = S_OK;
    if (!GetFileSizeEx(file, &size))
        result = last_error();
    else if (size.QuadPart > INT32_MAX)
        result = E_OUTOFMEMORY;
    else
        result = D3DCreateBlob((SIZE_T)size.QuadPart, &blob);
    DWORD done = 0;
    if (SUCCEEDED(result) && size.QuadPart) {
        if (!ReadFile(file, ID3D10Blob_GetBufferPointer(blob), (DWORD)size.QuadPart, &done, NULL))
            result = last_error();
        else if (done != size.QuadPart)
            result = HRESULT_FROM_WIN32(ERROR_HANDLE_EOF);
    }
    CloseHandle(file);
    if (SUCCEEDED(result))
        *contents = blob;
    else if (blob)
        ID3D10Blob_Release(blob);
    return result;
}

HRESULT WINAPI D3DWriteBlobToFile(ID3DBlob *blob, const WCHAR *name, BOOL overwrite) {
    if (!blob || !name)
        return E_INVALIDARG;
    SIZE_T size = ID3D10Blob_GetBufferSize(blob);
    if (size > INT32_MAX)
        return E_INVALIDARG;
    HANDLE file = CreateFileW(name, GENERIC_WRITE, 0, NULL, overwrite ? CREATE_ALWAYS : CREATE_NEW, 0, NULL);
    if (file == INVALID_HANDLE_VALUE)
        return last_error();
    DWORD done = 0;
    HRESULT result = S_OK;
    if (size && !WriteFile(file, ID3D10Blob_GetBufferPointer(blob), (DWORD)size, &done, NULL))
        result = last_error();
    else if (done != size)
        result = HRESULT_FROM_WIN32(ERROR_DISK_FULL);
    CloseHandle(file);
    return result;
}

// The include handler D3D_COMPILE_STANDARD_FILE_INCLUDE works with the folder
// of the source, which vkd3d takes from the name.
HRESULT WINAPI D3DCompileFromFile(const WCHAR *name, const D3D_SHADER_MACRO *macros, ID3DInclude *include,
                                  const char *entry, const char *target, UINT flags, UINT effect_flags,
                                  ID3DBlob **code, ID3DBlob **messages) {
    if (code)
        *code = NULL;
    if (messages)
        *messages = NULL;
    ID3DBlob *source;
    HRESULT result = D3DReadFileToBlob(name, &source);
    if (FAILED(result))
        return result;
    int length = WideCharToMultiByte(CP_ACP, 0, name, -1, NULL, 0, NULL, NULL);
    char *path = length > 0 ? HeapAlloc(GetProcessHeap(), 0, length) : NULL;
    if (path && WideCharToMultiByte(CP_ACP, 0, name, -1, path, length, NULL, NULL))
        result = D3DCompile(ID3D10Blob_GetBufferPointer(source), ID3D10Blob_GetBufferSize(source), path, macros,
                            include, entry, target, flags, effect_flags, code, messages);
    else
        result = E_OUTOFMEMORY;
    if (path)
        HeapFree(GetProcessHeap(), 0, path);
    ID3D10Blob_Release(source);
    return result;
}
