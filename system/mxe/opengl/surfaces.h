// Textures that share their picture with an IOSurface.
#pragma once
#include "cgl.h"
// The functions of the host, which this framework has under the same names.
uint64_t _mxe_gl_many(const char *name, const uint64_t *values);
// Before a context stops being the current one: what was drawn goes to the surfaces.
void MXEGLSurfaces(void);
// The contexts with these textures are gone.
void MXEGLForgetGroup(void *group);
