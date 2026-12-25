// SPDX-License-Identifier: MIT
// Writes images. PNG is the one format the component can write.
#ifndef WXE_WIC_ENCODE_H
#define WXE_WIC_ENCODE_H
#include "wic_types.h"

extern const Guid wxe_png_encoder;
// IWICImagingFactory::CreateEncoder.
Hr wxe_wic_encoder(Object *factory, const Guid *container, const Guid *vendor, void **out);
// IWICBitmapEncoderInfo, from the unit with the information of all codecs.
Hr wxe_wic_encoder_info(void **out);
#endif
