// SPDX-License-Identifier: MIT
// IDCompositionDevice, IDCompositionDesktopDevice and IDCompositionDevice3.
#pragma once
#include "../d3d11/object.h"

enum { DC_INVALID = 0x80070057, DC_DENIED = 0x80070005, DC_COMPOSED = 0x88980800 };
typedef struct Visual Visual;
typedef struct Target Target;
typedef struct CompSurface CompSurface;
typedef struct CompDevice CompDevice;
struct CompDevice {
    Object base;  // IDCompositionDevice or IDCompositionDesktopDevice
    Object third; // IDCompositionDevice3, whose methods differ from slot 24 on
    Visual *visuals;
    Target *targets;
    CompSurface *surfaces;
    Object *real; // the ID3D11Device that draws the surfaces
};

CompDevice *comp_of(Object *o);
unsigned comp_release(CompDevice *d);
Hr simple_query(Object *o, const Guid *iid, const Guid *own, void **out);
