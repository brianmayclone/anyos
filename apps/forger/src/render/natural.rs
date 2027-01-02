//! Depth as it is out of doors, for strong cards: ridges behind one another
//! that get bluer and paler, crowns that are dark inside, and water that is
//! clear close by and a mirror further away. Only changes the text of shaders.

use alloc::string::String;

/// Blocks around a place with a look of its own, where this begins and where
/// it has its full strength.
const QUIET: [f32; 2] = [110.0, 220.0];

/// How strong all of this is so many blocks away from such a place.
pub fn strength(away: Option<f32>) -> f32 {
    let Some(away) = away else { return 1.0 };
    let t = ((away - QUIET[0]) / (QUIET[1] - QUIET[0])).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Air takes the red out of what lies behind it first and shines blue itself.
/// It is thickest in the valleys, so each ridge stands dark on a pale foot.
/// `uLayers` has how much of it there is for each block, the height of the
/// valleys and how far the land reaches, `uSlant` how high a point lies.
pub fn layers(picture: &str) -> String {
    picture
        .replace("uniform float uClock;", "uniform float uClock;\nuniform vec3 uLayers;\nuniform vec3 uSlant;\nuniform vec3 uBlue;")
        .replace(
            "    // Sixteen neighbours hide the pattern of the samples.",
            "    if (uLayers.x > 0.0) {
        float high = uSlant.x + distance * (uSlant.y - uSlant.z * (vUv.y - 0.5));
        float valley = clamp(1.0 - (high - uLayers.y) * 0.022, 0.0, 1.0);
        // The last of the land is gone in the haze of the horizon already.
        float land = clamp(3.0 - 3.2 * distance / uLayers.z, 0.0, 1.0);
        float through = max(distance - 40.0, 0.0) * uLayers.x * land;
        // The haze of the land has made it pale before, so this mostly takes
        // light away. Only the valleys get some of it back.
        color *= exp(vec3(-0.85, -0.52, -0.22) * through);
        color = mix(color, uBlue, 0.28 * valley * (1.0 - exp(-through)));
    }
    // Sixteen neighbours hide the pattern of the samples.",
        )
}

/// What lies in the shade of its own crown gets less of the sky as well, and
/// so do the undersides.
pub fn crowns(sprays: &str) -> String {
    sprays.replace("uniform vec2 uGround;", "uniform vec2 uGround;\nuniform float uCrown;").replace(
        "    vec3 rgb = pigment * vSurface.x * (mix(uBounce, uSkyLight, skyward) +",
        "    float inside = clamp(1.35 - 1.35 * sunlit / max(vSurface.w, 0.05), 0.0, 1.0);
    inside = uCrown * step(0.5, vSurface.y) * (0.62 * inside + 0.38 * max(-n.y, 0.0));
    vec3 rgb = pigment * vSurface.x * (mix(uBounce, uSkyLight, skyward) * max(1.0 - inside, 0.2) +",
    )
}

/// No meadow has one green: in hollows of moist soil it is deep and cool,
/// elsewhere the sun has made it dry and yellow. Wide patches run into each
/// other, the blades have the colour of the ground they stand on.
pub fn meadows(land: &str) -> String {
    let before = "    // Between the blades of grass it is darker";
    land.replace("uniform vec4 uMeadow;", "uniform vec4 uMeadow;\nuniform float uField;").replace(
        before,
        &alloc::format!(
            "    float moist = texture2D(uVariation, fract(vWorld.xz * 0.016)).r + 0.5 * texture2D(uVariation, fract(vWorld.zx * 0.051)).r;
    float straw = dot(albedo, vec3(0.3, 0.6, 0.1));
    vec3 herb = mix(mix(albedo, straw * vec3(1.12, 0.98, 0.56), 0.42) * 0.92, albedo * vec3(0.58, 0.72, 0.74), clamp((moist - 0.62) * 3.4 + 0.55, 0.0, 1.0));
    albedo = mix(albedo, herb, green * uField * (1.0 - step(0.5, vSurface.y)));
{before}"
        ),
    )
}

/// Water is no paint: it takes the colour of the ground and of the depth, and
/// the flatter one looks at it the more it mirrors.
pub fn clear_water(water: &str) -> String {
    water
        .replace("uniform float uBrightness;", "uniform float uBrightness;\nuniform float uClear;")
        .replace("vec3 shallow = vec3(0.11, 0.69, 0.68);", "vec3 shallow = mix(vec3(0.11, 0.69, 0.68), vec3(0.16, 0.47, 0.45), uClear);")
        .replace("vec3 deep = vec3(0.04, 0.25, 0.47);", "vec3 deep = mix(vec3(0.04, 0.25, 0.47), vec3(0.03, 0.19, 0.29), uClear);")
        .replace(
            "float fresnel = 0.07 + 0.86 * grazing * grazing * grazing;",
            "float fresnel = mix(0.07 + 0.86 * grazing * grazing * grazing, 0.05 + 0.92 * grazing * grazing * sqrt(grazing), uClear);",
        )
}

#[test]
fn quiet_places_keep_their_look() {
    assert_eq!(strength(None), 1.0);
    assert_eq!([0.0, 110.0].map(|n| strength(Some(n))), [0.0; 2]);
    assert!((0.4..0.6).contains(&strength(Some(165.0))));
    assert_eq!(strength(Some(900.0)), 1.0);
}
