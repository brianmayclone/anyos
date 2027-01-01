// SPDX-License-Identifier: Zlib
// anyOS diagnostic extension for DXVK. Compiled only in the private provider.
#pragma once

#include <memory>
#include <mutex>
#include <cstring>
#include "d3d11_video.h"

extern "C" int anyos_dxva_import(uint32_t, uint32_t, uint32_t, const uint8_t*,
  const uint8_t*, const uint8_t*, uint32_t, const uint8_t*, uint32_t);

namespace dxvk {

class D3D11AvcDecoder final : public D3D11DeviceChild<ID3D11VideoDecoder> {
  struct Buffer {
    UINT capacity;
    std::unique_ptr<uint8_t[]> storage;
    bool mapped = false;
    bool written = false;
  };

  D3D11_VIDEO_DECODER_DESC m_desc;
  Com<ID3D11VideoDecoderOutputView> m_output;
  UINT m_layer = 0;
  Buffer m_buffers[4] = {{1040}, {224}, {4096 * 10}, {16 * 1024 * 1024}};
  std::mutex m_lock;

  static unsigned index(D3D11_VIDEO_DECODER_BUFFER_TYPE type) {
    switch (type) {
      case D3D11_VIDEO_DECODER_BUFFER_PICTURE_PARAMETERS: return 0;
      case D3D11_VIDEO_DECODER_BUFFER_INVERSE_QUANTIZATION_MATRIX: return 1;
      case D3D11_VIDEO_DECODER_BUFFER_SLICE_CONTROL: return 2;
      case D3D11_VIDEO_DECODER_BUFFER_BITSTREAM: return 3;
      default: return 4;
    }
  }

public:
  static bool supports(const D3D11_VIDEO_DECODER_DESC* desc) {
    static constexpr GUID h264 = { 0x1b81be68, 0xa0c7, 0x11d3,
      { 0xb9, 0x84, 0x00, 0xc0, 0x4f, 0x2e, 0x73, 0xc5 } };
    return desc && desc->Guid == h264 && desc->OutputFormat == DXGI_FORMAT_NV12
        && desc->SampleWidth && desc->SampleWidth <= 4096
        && desc->SampleHeight && desc->SampleHeight <= 4096
        && !((desc->SampleWidth | desc->SampleHeight) & 1);
  }

  static D3D11_VIDEO_DECODER_CONFIG config() {
    static constexpr GUID clear = { 0x1b81bed0, 0xa0c7, 0x11d3,
      { 0xb9, 0x84, 0x00, 0xc0, 0x4f, 0x2e, 0x73, 0xc5 } };
    D3D11_VIDEO_DECODER_CONFIG c = {};
    c.guidConfigBitstreamEncryption = clear;
    c.guidConfigMBcontrolEncryption = clear;
    c.guidConfigResidDiffEncryption = clear;
    c.ConfigBitstreamRaw = 2;
    c.ConfigMinRenderTargetBuffCount = 1;
    return c;
  }

  D3D11AvcDecoder(D3D11Device* device, const D3D11_VIDEO_DECODER_DESC& desc)
  : D3D11DeviceChild<ID3D11VideoDecoder>(device), m_desc(desc) { }

  HRESULT STDMETHODCALLTYPE QueryInterface(REFIID iid, void** object) final {
    if (!object) return E_POINTER;
    *object = nullptr;
    if (iid != __uuidof(IUnknown) && iid != __uuidof(ID3D11DeviceChild)
     && iid != __uuidof(ID3D11VideoDecoder))
      return E_NOINTERFACE;
    *object = ref(this);
    return S_OK;
  }

  HRESULT STDMETHODCALLTYPE GetCreationParameters(D3D11_VIDEO_DECODER_DESC* desc,
      D3D11_VIDEO_DECODER_CONFIG* params) final {
    if (!desc || !params) return E_INVALIDARG;
    *desc = m_desc;
    *params = config();
    return S_OK;
  }

  HRESULT STDMETHODCALLTYPE GetDriverHandle(HANDLE* handle) final {
    if (!handle) return E_POINTER;
    *handle = nullptr;
    return E_NOTIMPL;
  }

  static D3D11AvcDecoder* lookup(ID3D11VideoDecoder* decoder, ID3D11VideoContext* context) {
    if (!decoder) return nullptr;
    Com<ID3D11Device> owner, device;
    decoder->GetDevice(&owner);
    context->GetDevice(&device);
    if (owner.ptr() != device.ptr()) return nullptr;
    return dynamic_cast<D3D11AvcDecoder*>(decoder);
  }

  HRESULT begin(ID3D11VideoDecoderOutputView* view) {
    if (!view) return E_INVALIDARG;
    Com<ID3D11Device> owner;
    view->GetDevice(&owner);
    if (owner.ptr() != GetParentInterface()) return E_INVALIDARG;
    D3D11_VIDEO_DECODER_OUTPUT_VIEW_DESC output = {};
    view->GetDesc(&output);
    Com<ID3D11Resource> resource;
    view->GetResource(&resource);
    Com<ID3D11Texture2D> texture;
    if (output.DecodeProfile != m_desc.Guid || output.ViewDimension != D3D11_VDOV_DIMENSION_TEXTURE2D
     || resource == nullptr || FAILED(resource->QueryInterface(__uuidof(ID3D11Texture2D),
            reinterpret_cast<void**>(&texture))) || texture == nullptr)
      return E_INVALIDARG;
    D3D11_TEXTURE2D_DESC desc = {};
    texture->GetDesc(&desc);
    if (desc.Format != m_desc.OutputFormat || !(desc.BindFlags & D3D11_BIND_DECODER)
     || output.Texture2D.ArraySlice >= desc.ArraySize || output.Texture2D.ArraySlice >= 127
     || desc.Width != ((m_desc.SampleWidth + 15) & ~15u)
     || desc.Height != ((m_desc.SampleHeight + 15) & ~15u))
      return E_INVALIDARG;
    std::lock_guard lock(m_lock);
    if (m_output != nullptr) return E_INVALIDARG;
    m_layer = output.Texture2D.ArraySlice;
    m_output = view;
    return S_OK;
  }

  HRESULT get(D3D11_VIDEO_DECODER_BUFFER_TYPE type, UINT* size, void** address) {
    unsigned i = index(type);
    std::lock_guard lock(m_lock);
    if (m_output == nullptr || i == 4 || m_buffers[i].mapped || m_buffers[i].written)
      return E_INVALIDARG;
    auto& b = m_buffers[i];
    b.storage.reset(new (std::nothrow) uint8_t[b.capacity]());
    if (!b.storage) return E_OUTOFMEMORY;
    b.mapped = true;
    *address = b.storage.get();
    *size = b.capacity;
    return S_OK;
  }

  HRESULT release(D3D11_VIDEO_DECODER_BUFFER_TYPE type) {
    unsigned i = index(type);
    std::lock_guard lock(m_lock);
    if (i == 4 || !m_buffers[i].mapped) return E_INVALIDARG;
    m_buffers[i].mapped = false;
    m_buffers[i].written = true;
    return S_OK;
  }

  HRESULT submit(UINT count, const D3D11_VIDEO_DECODER_BUFFER_DESC* desc) {
    std::lock_guard lock(m_lock);
    if (m_output == nullptr || count != 4 || !desc) return E_INVALIDARG;
    UINT size[4] = {};
    for (unsigned n = 0; n < count; ++n) {
      const auto& d = desc[n];
      unsigned i = index(d.BufferType);
      if (i == 4 || size[i] || !m_buffers[i].written || d.BufferIndex || d.DataOffset
       || !d.DataSize || d.DataSize > m_buffers[i].capacity || d.pIV || d.IVSize
       || d.PartialEncryption || d.ReservedBits)
        return E_INVALIDARG;
      size[i] = d.DataSize;
    }
    if (size[0] != 1040 || size[1] != 224 || size[2] % 10) return E_INVALIDARG;

    // The Rust importer sees only complete, released buffers, in DXVA order.
    int valid = anyos_dxva_import(m_desc.SampleWidth, m_desc.SampleHeight, m_layer,
      m_buffers[0].storage.get(), m_buffers[1].storage.get(),
      m_buffers[2].storage.get(), size[2], m_buffers[3].storage.get(), size[3]);
    // No service request yet. Never signal that an output image was written.
    return valid ? E_NOTIMPL : E_INVALIDARG;
  }

  HRESULT end() {
    Com<ID3D11VideoDecoderOutputView> output;
    std::lock_guard lock(m_lock);
    if (m_output == nullptr) return E_INVALIDARG;
    for (auto& b : m_buffers)
      if (b.mapped) return E_INVALIDARG;
    output = std::move(m_output);
    for (auto& b : m_buffers) {
      b.storage.reset();
      b.written = false;
    }
    return S_OK;
  }
};

}
