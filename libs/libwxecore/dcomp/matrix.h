// SPDX-License-Identifier: MIT
// Affine 3 by 2 matrices of DirectComposition.
#pragma once
typedef struct { float m[6]; } Matrix32; // m11 m12 m21 m22 dx dy
extern const Matrix32 matrix_identity;

Matrix32 matrix_multiply(const Matrix32 *a, const Matrix32 *b);
