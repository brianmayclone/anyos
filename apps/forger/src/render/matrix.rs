//! Matrices for the camera, column by column as OpenGL wants them.

use libgl_client as gl;

pub(super) type Mat4 = [f32; 16];

pub(super) fn mat4_identity() -> Mat4 {
    [
        1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
    ]
}

pub(super) fn mat4_mul(a: &Mat4, b: &Mat4) -> Mat4 {
    let mut out = [0.0f32; 16];
    for col in 0..4 {
        for row in 0..4 {
            let mut sum = 0.0f32;
            for k in 0..4 {
                sum += a[k * 4 + row] * b[col * 4 + k];
            }
            out[col * 4 + row] = sum;
        }
    }
    out
}

pub(super) fn perspective(fov_deg: f32, aspect: f32, near: f32, far: f32) -> Mat4 {
    let fov_rad = fov_deg * gl::PI / 180.0;
    let f = 1.0 / gl::tan(fov_rad * 0.5);
    let nf = 1.0 / (near - far);

    let mut m = [0.0f32; 16];
    m[0] = f / aspect;
    m[5] = f;
    m[10] = (far + near) * nf;
    m[11] = -1.0;
    m[14] = 2.0 * far * near * nf;
    m
}

pub(super) fn look_matrix(x: f32, y: f32, z: f32, yaw: f32, pitch: f32) -> Mat4 {
    let cy = gl::cos(yaw);
    let sy = gl::sin(yaw);
    let cp = gl::cos(pitch);
    let sp = gl::sin(pitch);

    // Forward vector
    let fx = sy * cp;
    let fy = -sp;
    let fz = -cy * cp;

    // Right vector (forward x world_up)
    let rx = cy;
    let ry = 0.0;
    let rz = sy;

    // Correct up: right x forward
    let ux2 = ry * fz - rz * fy;
    let uy2 = rz * fx - rx * fz;
    let uz2 = rx * fy - ry * fx;

    // Column-major view matrix: rotation then translation
    let mut m = [0.0f32; 16];
    m[0] = rx;
    m[1] = ux2;
    m[2] = -fx;
    m[3] = 0.0;

    m[4] = ry;
    m[5] = uy2;
    m[6] = -fy;
    m[7] = 0.0;

    m[8] = rz;
    m[9] = uz2;
    m[10] = -fz;
    m[11] = 0.0;

    m[12] = -(rx * x + ry * y + rz * z);
    m[13] = -(ux2 * x + uy2 * y + uz2 * z);
    m[14] = -(-fx * x + -fy * y + -fz * z);
    m[15] = 1.0;

    m
}
