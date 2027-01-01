// SPDX-License-Identifier: Zlib
// anyOS private DXVK video provider. Upload one complete coded NV12 surface.
// S_OK means the immediate context accepted the call. Only readback can
// confirm the contents, and the caller remains responsible for decode status.
#define COBJMACROS
#include <windows.h>
#include <d3d11.h>

HRESULT upload_nv12(ID3D11DeviceContext *context, ID3D11VideoDecoderOutputView *view,
                    const unsigned char *data, UINT pitch, size_t size) {
    if (!context || !view || !data || !pitch ||
        ID3D11DeviceContext_GetType(context) != D3D11_DEVICE_CONTEXT_IMMEDIATE)
        return E_INVALIDARG;

    D3D11_VIDEO_DECODER_OUTPUT_VIEW_DESC output = {0};
    ID3D11VideoDecoderOutputView_GetDesc(view, &output);
    if (output.ViewDimension != D3D11_VDOV_DIMENSION_TEXTURE2D)
        return E_INVALIDARG;

    ID3D11Resource *resource = NULL;
    ID3D11VideoDecoderOutputView_GetResource(view, &resource);
    if (!resource) return E_INVALIDARG;
    ID3D11Texture2D *texture = NULL;
    ID3D11Device *owner = NULL, *device = NULL;
    HRESULT result = E_INVALIDARG;
    if (FAILED(ID3D11Resource_QueryInterface(resource, &IID_ID3D11Texture2D,
                                             (void **)&texture)) || !texture)
        goto done;
    ID3D11Texture2D_GetDevice(texture, &owner);
    ID3D11DeviceContext_GetDevice(context, &device);
    if (!device || owner != device) goto done;

    D3D11_TEXTURE2D_DESC desc = {0};
    ID3D11Texture2D_GetDesc(texture, &desc);
    UINT layer = output.Texture2D.ArraySlice;
    if (desc.Format != DXGI_FORMAT_NV12 || !(desc.BindFlags & D3D11_BIND_DECODER) ||
        desc.Usage != D3D11_USAGE_DEFAULT || desc.MipLevels != 1 ||
        desc.SampleDesc.Count != 1 || layer >= desc.ArraySize ||
        !desc.Width || !desc.Height || ((desc.Width | desc.Height) & 1) ||
        pitch < desc.Width || size / pitch < (ULONGLONG)desc.Height * 3 / 2)
        goto done;

    // One mip per slice. The interleaved UV plane follows Height pitched Y rows.
    ID3D11DeviceContext_UpdateSubresource(context, resource, layer, NULL, data, pitch, 0);
    result = ID3D11Device_GetDeviceRemovedReason(device);
done:
    if (device) ID3D11Device_Release(device);
    if (owner) ID3D11Device_Release(owner);
    if (texture) ID3D11Texture2D_Release(texture);
    ID3D11Resource_Release(resource);
    return result;
}
