// Fixed, driver-owned evaluator for anyOS Grid v1. All register indices
// are checked in the kernel. The evaluator has no arbitrary memory op.
// The workgroup is always a physical wave32. Logical global IDs continue
// across chunks, including a partial wave at the end of the buffer.
// A fixed register file also avoids indirect VGPR addressing.
static inline uint read_reg(uint16 r, uint index) {
    uint result = r.s0;
    #pragma unroll
    for (uint j = 1; j < 16; ++j)
        if (index == j) result = r[j];
    return result;
}

__attribute__((reqd_work_group_size(32, 1, 1)))
kernel void grid_u32(global const uint *program, global const uint *input,
                     global uint *output, uint base, uint count) {
    uint i = __builtin_amdgcn_workgroup_id_x() * 32 + __builtin_amdgcn_workitem_id_x();
    if (i >= count) return;
    uint16 r = (uint16)(0);
    r.s0 = base + i;
    r.s1 = input[i];
    // Internal layout: output register, instruction count, then pairs.
    uint n = program[1];
    for (uint j = 0; j < n && j < 14; ++j) {
        uint op = program[2 + 2 * j];
        uint a = read_reg(r, (op >> 8) & 15), b = read_reg(r, (op >> 16) & 15);
        uint value = program[3 + 2 * j];
        op &= 255;
        if (op == 1) value = a + b;
        if (op == 2) value = a - b;
        if (op == 3) value = a * b;
        if (op == 4) value = a ^ b;
        if (op == 5) value = a & b;
        if (op == 6) value = a | b;
        if (op == 7) value = a << (b & 31);
        if (op == 8) value = a >> (b & 31);
        #pragma unroll
        for (uint dst = 2; dst < 16; ++dst)
            if (j + 2 == dst) r[dst] = value;
    }
    output[i] = read_reg(r, program[0] & 15);
}
