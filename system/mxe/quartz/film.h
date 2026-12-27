// Pictures of films as contents of a layer.
#pragma once
#include <CoreGraphics/CoreGraphics.h>
#include <IOSurface/IOSurface.h>

/// The picture of a surface with planes in the colors of the screen, NULL if its format is not known.
CGImageRef MXEFilmPicture(IOSurfaceRef surface) CF_RETURNS_RETAINED;
