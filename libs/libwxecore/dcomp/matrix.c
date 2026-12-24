// SPDX-License-Identifier: MIT
#include "matrix.h"

const Matrix32 matrix_identity = {{1, 0, 0, 1, 0, 0}};
Matrix32 matrix_multiply(const Matrix32 *a, const Matrix32 *b) {
    const float *p = a->m, *q = b->m;
    return (Matrix32){{p[0] * q[0] + p[1] * q[2], p[0] * q[1] + p[1] * q[3],
                       p[2] * q[0] + p[3] * q[2], p[2] * q[1] + p[3] * q[3],
                       p[4] * q[0] + p[5] * q[2] + q[4], p[4] * q[1] + p[5] * q[3] + q[5]}};
}
