// Fixed anyOS GPU_COMPUTE projections. A wave has 32 lanes, one result
// per lane. Neither kernel reads outside the submitted non-padded matrix.
#pragma OPENCL EXTENSION cl_khr_fp16 : enable
#define KERNEL __attribute__((reqd_work_group_size(32, 1, 1))) kernel void

KERNEL gemv_f32(global const float *weights, global const float *input,
                global float *output, uint columns, uint rows) {
    uint row = __builtin_amdgcn_workgroup_id_x() * 32 + __builtin_amdgcn_workitem_id_x();
    if (row >= rows) return;
    float sum = 0;
    for (uint col = 0; col < columns; ++col)
        sum += weights[row * columns + col] * input[col];
    output[row] = sum;
}

KERNEL gemv_q8(global const uchar *weights, global const float *input,
               global float *output, uint columns, uint rows) {
    uint row = __builtin_amdgcn_workgroup_id_x() * 32 + __builtin_amdgcn_workitem_id_x();
    if (row >= rows) return;
    // Q8_0 holds 32 signed values and an aligned, little-endian FP16 scale.
    float sum = 0;
    for (uint b = 0; b < columns / 32; ++b) {
        global const uchar *block = weights + (row * (columns / 32) + b) * 34;
        float scale = (float)*(global const half *)block;
        #pragma unroll 4
        for (uint i = 0; i < 32; ++i)
            sum += ((char)block[2 + i] * scale) * input[b * 32 + i];
    }
    output[row] = sum;
}
