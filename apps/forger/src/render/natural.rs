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

/// Water leaves its marks: dark stains below the ledges of a cliff, threads
/// that run down there while it rains, and soil that turns to slick mud. Needs
/// what `meadows` declares.
pub fn weathered(land: &str) -> String {
    let after = "    bumped = normalize(mix(bumped, n, pool * 0.97));";
    land.replace(
        after,
        &alloc::format!(
            "    if (uField > 0.0) {{
        float steep = rock * clamp(2.1 - 2.6 * abs(n.y), 0.0, 1.0) * open * (1.0 - snow) * uField;
        if (steep > 0.01) {{
            // Patterns seen from above, drawn down the cliff. So they fit
            // whichever way it looks, and waver a little on their way.
            vec2 over = vWorld.xz + 0.5 * texture2D(uVariation, fract(vec2(vWorld.y * 0.05, (vWorld.x + vWorld.z) * 0.02))).r;
            float stain = texture2D(uVariation, fract(over * 0.045 + vWorld.y * 0.003)).r;
            stain = clamp((stain - 0.38) * 4.0, 0.0, 1.0) * steep;
            albedo *= 1.0 - vec3(0.42, 0.40, 0.36) * stain;
            float thread = texture2D(uVariation, fract(over * 0.19 + vWorld.y * 0.007)).r;
            float run = texture2D(uVariation, fract(vec2((over.x + over.y) * 0.9, vWorld.y * 0.07 + uRain.x * 0.1114085))).r;
            float film = clamp((thread + 0.25 * stain - 0.56) * 8.0, 0.0, 1.0) * steep * wet;
            albedo *= 1.0 - 0.35 * film;
            rough = mix(rough, 0.10 + 0.25 * (1.0 - run) * uRain.y, film);
            bumped = normalize(mix(bumped, n, 0.7 * film) + right * (run - 0.5) * 0.35 * film * uRain.y);
        }}
        // Bare soil, tile 2, as it lies there and where somebody has dug.
        float earth = mix(abs(layers.x - 2.0) < 0.5 ? 1.0 : 0.0, abs(layers.y - 2.0) < 0.5 ? 1.0 : 0.0, share) * (1.0 - bare);
        earth *= clamp(n.y * 4.0 - 2.4, 0.0, 1.0) * wet * uField;
        float kept = texture2D(uVariation, fract(vWorld.xz * 0.19)).r + 0.4 * texture2D(uVariation, fract(vWorld.zx * 0.83)).r;
        float slick = earth * clamp((kept - 0.52) * 4.0 + (0.5 - stuff.r) * 1.6, 0.0, 1.0);
        albedo *= 1.0 - vec3(0.24, 0.27, 0.30) * earth;
        rough = mix(rough, 0.17, 0.85 * slick);
        bumped = normalize(mix(bumped, n, 0.45 * slick));
    }}
{after}"
        ),
    )
}

/// Clouds that stand in the sky instead of being painted on it: looks through
/// a layer of thirty blocks above the plane where the others lie, so their
/// shadows still fit. The side to the sun shines, the belly is grey.
pub fn towering(sky: &str) -> String {
    let flat = "    sky = mix(sky, vapor, cover * edge * 0.84 * clamp(travel, 0.0, 1.0));
";
    sky.replace("uniform vec2 uCurtain;", "uniform vec2 uCurtain;\nuniform float uPuffs;").replace(
        flat,
        "    float solid = cover * 0.84;
    if (uPuffs > 0.0 && ray.y > 0.04 && travel > 0.0) {
        float grain = fract(52.982 * fract(dot(gl_FragCoord.xy, vec2(0.06711, 0.00584))));
        float stride = min(30.0 / ray.y, 130.0) / 24.0;
        vec3 star = uSunDir.y > -0.06 ? uSunDir : -uSunDir;
        vec2 aside = star.xz / max(abs(star.y), 0.3) * vec2(0.0024, 0.0032) * 9.0;
        float clear = 1.0;
        float shine = 0.0;
        for (int i = 0; i < 24; i++) {
            vec3 spot = origin + ray * (travel + (float(i) + 0.25 + 0.5 * grain) * stride);
            float high = (spot.y - 152.0) / 30.0;
            vec2 at = spot.xz * vec2(0.0024, 0.0032) + vec2(uPhase, 0.0);
            // It changes with the height, or billows would be columns.
            float curl = (texture2D(uClouds, fract(at * 3.1 + vec2(0.37 + high * 0.19, high * 0.26))).r - 0.58) * 0.42;
            curl += (texture2D(uClouds, fract(at * 9.7 + vec2(high * 0.47, 0.71 - high * 0.39))).r - 0.58) * 0.16;
            float body = texture2D(uClouds, fract(at)).r + curl - uVeil;
            float dense = clamp((body - 0.30 * high * high) * 3.4, 0.0, 1.0);
            if (dense > 0.0) {
                // What lies between here and the sun.
                float above = high + 0.3;
                float shade = clamp((texture2D(uClouds, fract(at + aside)).r + curl - uVeil - 0.30 * above * above) * 3.4, 0.0, 1.0);
                float part = 1.0 - exp(-dense * stride * 0.13);
                shine += clear * part * exp(-1.9 * shade) * (0.35 + 0.65 * clamp(high * 1.4, 0.0, 1.0));
                clear *= 1.0 - part;
            }
        }
        float mass = 1.0 - clear;
        float sunny = clamp(shine / max(mass, 0.01) * 1.7, 0.0, 1.0);
        vec3 belly = mix(uSkyHorizon, uSkyTop, 0.40) * 0.80;
        // Thin rims before the sun glow.
        vec3 top = vapor * 1.04 + uSunColor * (glow * glow * clear * 0.35 * uSunOpacity);
        vapor = mix(vapor, mix(belly, top, sunny), uPuffs);
        cover = mix(cover, mass, uPuffs);
        solid = mix(solid, mass * 0.96, uPuffs);
    }
    sky = mix(sky, vapor, solid * edge * clamp(travel, 0.0, 1.0));
",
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
