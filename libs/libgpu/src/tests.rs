use super::{cpu, rays::*, Capabilities};

#[test]
fn software_exposes_only_implemented_operations() {
    let c = Capabilities::software();
    assert!(c.composition && c.matmul_f32 && c.triangle_query);
    assert!(!c.compute_shaders && !c.opencl && !c.hardware_ray_tracing);
}

#[test]
fn dense_rectangle_and_bad_shapes() {
    let mut dst = [123.; 4];
    assert!(cpu::matmul_f32(
        2,
        3,
        2,
        &[1., 2., 3., 4., 5., 6.],
        &[1., 2., 3., 4., 5., 6.],
        &mut dst
    ));
    assert_eq!(dst, [22., 28., 49., 64.]);
    for (m, k, n) in [(0, 2, 2), (1, 1, 1), (usize::MAX, 2, 2)] {
        assert!(!cpu::matmul_f32(m, k, n, &[], &[], &mut dst));
        assert_eq!(dst, [22., 28., 49., 64.]);
    }
}

#[test]
fn triangle_hit_is_closest_in_requested_range() {
    let plane = |z| [[0., 0., z], [1., 0., z], [0., 1., z]];
    let a = [0.25, 0.25, 0.];
    let d = [0., 0., 2.];
    let tris = [plane(4.), plane(2.), plane(-1.), [[0.; 3]; 3]];
    let hit = cpu::trace_triangles(a, d, &tris, 0., 10.).unwrap();
    assert_eq!((hit.triangle, hit.t, hit.u, hit.v), (1, 1., 0.25, 0.25));
    assert_eq!(
        cpu::trace_triangles(a, d, &tris, 1.1, 3.).unwrap().triangle,
        0
    );
    assert_eq!(cpu::trace_triangles(a, d, &tris, 0., 1.), None);
    assert_eq!(cpu::trace_triangles([2., 2., 0.], d, &tris, 0., 3.), None);
    assert_eq!(cpu::trace_triangles(a, [0.; 3], &tris, 0., 3.), None);
}

#[test]
fn center_ray_hits_nearest_side_and_corners_miss() {
    let sphere = Sphere {
        center: [0., 0., 2.],
        radius: 1.,
    };
    let mut pixels = [7; 9];
    assert!(sphere_cpu(sphere, 3, 3, &mut pixels));
    assert_eq!(pixels, [0, 0, 0, 0, 0xff808000, 0, 0, 0, 0]);
    assert!(!sphere_cpu(sphere, 3, 4, &mut pixels));
    assert!(!sphere_cpu(
        Sphere {
            radius: 0.,
            ..sphere
        },
        3,
        3,
        &mut pixels
    ));
    assert!(!sphere_cpu(
        Sphere {
            radius: f32::NAN,
            ..sphere
        },
        3,
        3,
        &mut pixels
    ));
}

#[test]
fn transformed_sphere_uses_rotation_scale_and_half_open_ray_limits() {
    // Stretch along (0.8, 0.6, 0), compress along the perpendicular axis.
    let model = [
        1.6, 1.2, 0., 0., -0.3, 0.4, 0., 0., 0., 0., 1., 0., 2., -1., 4., 1.,
    ];
    let shape = Ellipsoid::from_model(&model).unwrap();
    let hit = shape
        .intersect([5.2, 1.4, 4.], [-1.6, -1.2, 0.], 0., 2.)
        .unwrap();
    assert!((hit.t - 1.).abs() < 1e-5);
    assert!((hit.normal[0] - 0.8).abs() < 1e-5);
    assert!((hit.normal[1] - 0.6).abs() < 1e-5);
    assert!(shape
        .intersect([2., -1., 0.], [0., 0., 1.], 0., 3.)
        .is_none());
    assert_eq!(
        shape
            .intersect([2., -1., 0.], [0., 0., 1.], 3., 4.)
            .unwrap()
            .t,
        3.
    );
    let exit = shape
        .intersect(shape.center(), [0., 0., -2.], 0., 1.)
        .unwrap();
    assert_eq!((exit.t, exit.normal), (0.5, [0., 0., -1.]));
    assert!(shape.intersect(shape.center(), [0.; 3], 0., 1.).is_none());
    assert!(Ellipsoid::from_model(&[0.; 16]).is_none());
    let mut invalid = model;
    invalid[3] = 0.1;
    assert!(Ellipsoid::from_model(&invalid).is_none());
    invalid[3] = 0.;
    invalid[1] = f32::NAN;
    assert!(Ellipsoid::from_model(&invalid).is_none());
}

#[test]
fn round_ellipsoid_matches_independent_sphere_reference() {
    let source = Sphere {
        center: [0.18, -0.23, 2.1],
        radius: 0.94,
    };
    let shape = Ellipsoid::from_sphere(source).unwrap();
    let mut a = [0; 96 * 64];
    let mut b = [0; 96 * 64];
    assert!(sphere_cpu(source, 96, 64, &mut a));
    assert!(ellipsoid_cpu(&shape, 96, 64, &mut b));
    for (x, y) in a.into_iter().zip(b) {
        assert_eq!(x >> 24, y >> 24);
        for shift in [0, 8, 16] {
            assert!(((x >> shift) & 255u32).abs_diff((y >> shift) & 255u32) <= 1);
        }
    }
    let mut untouched = [7; 9];
    assert!(!ellipsoid_cpu(&shape, 4, 3, &mut untouched));
    assert_eq!(untouched, [7; 9]);
}
