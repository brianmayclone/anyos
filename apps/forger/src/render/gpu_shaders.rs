//! Shaders for graphics cards. The scene is drawn in linear light into a
//! half-float texture, then the passes below turn it into a picture.
//! The compiler of libgl inlines only main() and knows no loops, hence the
//! macros. Rendered textures start with their top row.

/// How a bough at `place` gives way to the wind, in the picture and in its
/// shadow. `less` tells how far it moves, see foliage::sway.
macro_rules! bough {
    () => {
        "        // Gusts run over the land with the wind, and a bough swings in them.
        float gust = 0.6 + 0.4 * sin(uWind.x - place.x * 0.16 - place.z * 0.07);
        float swing = sin(uWind.y - place.x * 0.41 + place.z * 0.33) * gust;
        float give = less * (0.30 * gust + 0.12 * swing);
        place += vec3(uGale.x * give, less * length(uGale.xy) * (0.10 * swing - 0.08 * gust), uGale.y * give);
"
    };
}

/// How much a place where somebody has trodden lays a blade down, and where to.
macro_rules! tread {
    ($name:literal) => {
        concat!("            foot = place - ", $name, ".xyz;
            near = ", $name, ".w > 0.02 ? clamp(1.6 - 1.6 * length(foot.xz) / ", $name, ".w, 0.0, 1.0) * clamp(1.5 - abs(foot.y), 0.0, 1.0) * min(", $name, ".w * 2.0, 1.0) : 0.0;
            lay += foot.xz / max(length(foot.xz), 0.05) * near;
            down = max(down, near);
")
    };
}

pub const VS_TERRAIN: &str = concat!("attribute vec3 aPosition;
attribute vec2 aTexCoord;
attribute float aLight;
attribute vec3 aNormal;
attribute float aTranslucency;
uniform mat4 uMVP;
uniform mat4 uLightMVP;
uniform vec4 uTread0;
uniform vec4 uTread1;
uniform vec4 uTread2;
uniform vec4 uTread3;
uniform vec4 uTread4;
uniform vec4 uTread5;
uniform vec4 uTread6;
uniform vec4 uTread7;
uniform vec3 uWind;
uniform vec3 uEye;
uniform vec3 uMorph;
uniform vec3 uTurf;
uniform vec3 uSunDir;
uniform float uSunHeight;
uniform vec2 uGround;
uniform vec3 uGale;
varying vec2 vTexCoord;
varying vec3 vWorld;
varying vec3 vNormal;
varying vec4 vSurface;
varying vec4 vShadow;
void main() {
    vec3 place = aPosition;
    // Above the light value stands how high the horizon is in the north and in
    // the south, see mesh::sunlight.
    float code = max(floor(aLight * 0.125), 0.0);
    float light = aLight - code * 8.0;
    float south = floor(code * 0.03125);
    float ridge = (uSunDir.z > 0.0 ? south : code - south * 32.0) * 0.0241935;
    float sunny = clamp((uSunDir.y - ridge) * 14.0 + 1.0, 0.0, 1.0);
    // Towards the next level of detail its shapes are taken on step by step,
    // see mesh::distant. The ground sinks or rises by what stands behind the
    // point of its tile. Trees go with it, their normals tell how far.
    vec3 normal = aNormal;
    if (aTexCoord.x < 0.0 && uMorph.z > 0.5) {
        float turned = clamp((length(place.xz - uEye.xz) - uMorph.x) * uMorph.y, 0.0, 1.0);
        float ground = aTranslucency > 0.005 && aTranslucency < 0.085 ? 1.0 : 0.0;
        place.y += (fract(aTexCoord.y * 8.0) - 0.5) * 64.0 * ground * turned;
        float number = abs(normal.x) + abs(normal.y) + abs(normal.z);
        if (ground < 0.5 && number > 1.9) {
            normal /= number;
            number = floor(number - 1.5);
            float third = floor(number * 0.00048828125);
            number -= third * 2048.0;
            float second = floor(number * 0.03125);
            vec3 off = vec3((number - second * 32.0) * 0.25 - 4.0, second * 0.25 - 8.0, third * 0.5 - 16.0);
            place.y += uMorph.z < 1.5 ? mix(off.x, off.y, turned) : uMorph.z < 2.5 ? mix(off.y, off.z, turned) : off.z;
        }
    }
    // Boughs and points of the land in the shade have shorter normals, see
    // foliage::sway and mesh::sunny. Steep land has longer ones.
    float size = length(aNormal);
    float land = aTexCoord.x < 0.0 && aTranslucency > 0.005 && aTranslucency < 0.085 ? 1.0 : 0.0;
    float less = clamp(5.0 - size / (size > 6.0 ? 8.0 : size > 3.0 ? 4.0 : 1.0) * 5.0, 0.0, 1.0);
    if (aTexCoord.x < 0.0 && land < 0.5 && less > 0.004) {
", bough!(), "    }
    // Plants have their own texture coordinates, marked by a negative U.
    // Blades bend at the tip, where the light is highest. Crowns sway a bit.
    if (aTexCoord.x < 0.0 && aTranslucency > 0.1) {
        // The head of a sunflower moves as one, see mesh::sunflower.
        float tip = abs(aTranslucency - 0.22) < 0.005 ? 0.88 : light;
        float bend = aTranslucency < 0.5 ? (tip - 0.44) * 0.16 : 0.035;
        float slow = sin(uWind.x + place.x * 0.35 + place.z * 0.22);
        float fast = sin(uWind.y + place.x * 1.7 - place.z * 1.3 + place.y * 0.9);
        place += vec3(0.8 * slow + 0.35 * fast, 0.0, 0.5 * slow - 0.4 * fast) * bend * uWind.z;
        // Whoever goes there bends them aside, see `tread.rs`.
        if (aTranslucency < 0.5) {
            float give = clamp((tip - 0.3) * 1.5, 0.0, 1.0);
            vec3 foot;
            float near;
            vec2 lay = vec2(0.0);
            float down = 0.0;
", tread!("uTread0"), tread!("uTread1"), tread!("uTread2"), tread!("uTread3"), tread!("uTread4"), tread!("uTread5"), tread!("uTread6"), tread!("uTread7"), "            lay /= max(length(lay), 1.0);
            place.xz += lay * give * 0.42;
            place.y -= down * give * 0.13;
            // Grass that lies throws the light back another way, so a track
            // is seen from afar.
            normal = normalize(normal + vec3(lay.x, 0.0, lay.y) * 0.8);
            light *= 1.0 - 0.25 * down;
        }
        // Blades sink into the ground with the distance, each at its own, see
        // mesh/turf.rs.
        if (uTurf.x > 0.0) {
            float ends = uTurf.x - uTurf.y * sqrt(clamp((aTranslucency - 0.3) * 8.3333333, 0.0, 1.0));
            place.y -= uTurf.z + 0.4 * clamp((length(aPosition - uEye) - ends) * 0.25 + 1.0, 0.0, 1.0);
        }
    }
    vec4 world = vec4(place, 1.0);
    gl_Position = uMVP * world;
    vTexCoord = aTexCoord;
    vWorld = aPosition;
    vNormal = normal;
    // Beyond the shadow map trees and houses still make the land dark.
    float away = clamp((length(place.xz - uEye.xz) - 50.0) * 0.03, 0.0, 1.0);
    float substance = aTranslucency;
    vec4 surface = vec4(light, substance, gl_Position.w, (ridge > 0.0 ? sunny : 1.0) * (1.0 - 0.8 * land * less * away));
    // A lit window in a street facade, see mesh/facade.rs. Rooms are
    // occupied at different times around sunset, without another upload.
    // At night uSunDir is the way to the moon, so the height is its own.
    if (aTranslucency <= -4.0 && aTranslucency > -5.0 && light > 2.4) {
        float key = -4.0 - aTranslucency;
        float on = clamp((0.18 - key * 0.30 - uSunHeight) * 18.0, 0.0, 1.0);
        surface.x = mix(0.25, 2.16 + 0.32 * fract(key * 13.0), on);
        surface.y = -0.09 - 0.38 * fract(key * 7.0);
    }
    vSurface = surface;
    // Little light gets to the heart of a shoot or through it, see
    // mesh::foliage::heart. Leaves stay above 0.5 and keep their season.
    if (aTexCoord.x < 0.0 && (abs(aTranslucency - 0.47) < 0.005 || abs(aTranslucency - 0.67) < 0.005)) {
        vSurface.yw = vec2(aTranslucency > 0.5 ? 0.51 : 0.1, vSurface.w * 0.4);
    }
    vec4 shadow = uLightMVP * world;
    // In the thaw snow goes first where the sun comes, for less time below
    // trees and between mountains, and lasts in the shade.
    float ridges = (south + code - south * 32.0) * 0.0241935;
    float sun = (1.0 - 0.9 * land * less) * clamp(1.0 - ridges * 0.9, 0.0, 1.0) * (0.6 + 0.4 * abs(normal.y) / max(length(normal), 0.001));
    float cover = min(uGround.x * 1.5 + uGale.z * (0.55 * clamp(uGround.x * 10.0, 0.0, 1.0) - 0.9 * sun), max(uGround.x * 1.5, 0.675));
    vShadow = vec4(shadow.x * 0.5 + 0.5, 0.5 - shadow.y * 0.5, shadow.z * 0.5 + 0.5, cover);
}
");

/// The shadows of boughs move with them.
pub const VS_SHADOW: &str = concat!("attribute vec3 aPosition;
attribute vec2 aTexCoord;
attribute vec3 aNormal;
attribute float aTranslucency;
uniform mat4 uLightMVP;
uniform vec3 uWind;
uniform vec3 uGale;
void main() {
    vec3 place = aPosition;
    float size = length(aNormal);
    float land = aTranslucency > 0.005 && aTranslucency < 0.085 ? 1.0 : 0.0;
    float less = clamp(5.0 - size / (size > 6.0 ? 8.0 : size > 3.0 ? 4.0 : 1.0) * 5.0, 0.0, 1.0);
    if (aTexCoord.x < 0.0 && land < 0.5 && less > 0.004) {
", bough!(), "    }
    gl_Position = uLightMVP * vec4(place, 1.0);
}
");

macro_rules! shadow_tap {
    ($x:literal, $y:literal) => {
        concat!(
            "            tap = vShadow.xy + turn * ", $x, " + across * ", $y, ";
            lit += depth <= texture2D(uShadowMap, tap).r ? 0.0833333 : 0.0;
"
        )
    };
}

macro_rules! lamp {
    ($name:literal) => {
        concat!(
            "    beam = ", $name, ".xyz - vWorld;
    far = dot(beam, beam);
    warm += ", $name, ".w * max(dot(bumped, beam) * inversesqrt(far + 0.01) * 0.8 + 0.2, 0.0) * clamp(1.0 - far * 0.0045, 0.0, 1.0) / (0.6 + far * 0.32);
"
        )
    };
}
pub(crate) use lamp;

/// Way of the light from the nearest flame to `spot`, and how much of the
/// lamps' light can have come this way. Outside the volume all of it.
macro_rules! flood {
    () => {
        "    vec3 cell = spot - uFloodFrom;
    vec3 rest = min(cell, vec3(64.0, 32.0, 64.0) - cell);
    float inside = clamp((min(rest.x, min(rest.y, rest.z)) - 1.0) * 0.2, 0.0, 1.0);
    float height = clamp(cell.y - 0.5, 0.0, 30.99);
    float slice = floor(height);
    vec2 place = clamp(cell.xz, 0.5, 63.5) * vec2(0.001953125, 0.00390625);
    vec4 below = texture2D(uFlood, place + vec2(fract(slice * 0.125), floor(slice * 0.125) * 0.25));
    slice += 1.0;
    vec4 above = texture2D(uFlood, place + vec2(fract(slice * 0.125), floor(slice * 0.125) * 0.25));
    vec4 reached = mix(below, above, height - slice + 1.0);
    float nearness = reached.r / max(reached.a, 0.01);
    float way = max(15.0 - nearness * 15.0 - 1.2, 0.0);
    float limit = clamp(nearness * 5.0, 0.0, 1.0) * 1.6 / (0.6 + way * way * 0.26);
    limit = reached.a < 0.02 ? 9.0 : limit;
    warm = mix(warm, min(warm, limit), inside);
"
    };
}

/// A separate pass keeps alpha rejection out of the opaque terrain shader.
/// VS_TERRAIN already moves the branches with the wind and the land.
pub const FS_SPRAYS: &str = concat!(
    "varying vec2 vTexCoord;
varying vec3 vWorld;
varying vec3 vNormal;
varying vec4 vSurface;
varying vec4 vShadow;
uniform sampler2D uSprays;
uniform float uThinning;
uniform sampler2D uShadowMap;
uniform float uShadowStrength;
uniform vec3 uEye;
uniform vec3 uSunDir;
uniform vec3 uSunLight;
uniform vec3 uSkyLight;
uniform vec3 uBounce;
uniform vec3 uFogColor;
uniform vec3 uGlow;
uniform vec2 uFog;
uniform vec4 uMeadow;
uniform vec4 uFoliage;
uniform vec2 uGround;
uniform vec4 uLamp0;
uniform vec4 uLamp1;
void main() {
    vec3 n = normalize(vNormal);
    vec4 twig = texture2D(uSprays, vec2(-vTexCoord.x - 2.0, vTexCoord.y));
    float cut = mix(0.52, 0.21, smoothstep(5.0, 68.0, vSurface.z));
    float grain = fract(52.982 * fract(dot(floor(vTexCoord * 1024.0), vec2(0.06711, 0.00584))));
    if (twig.a < cut + (grain - 0.5) * 0.16 || grain < uThinning) discard;
    vec3 pigment = twig.rgb * twig.rgb;
    float leaf = clamp((twig.g - twig.r) * 6.0, 0.0, 1.0);
    float tint = (vSurface.y - (vSurface.y > 0.5 ? 0.65 : 0.44)) * 3.8;
    pigment *= vec3(1.0 + tint, 1.0, 1.0 - tint);
    float luma = dot(pigment, vec3(0.3, 0.6, 0.1));
    pigment = mix(pigment, vec3(luma), 0.22);
    vec4 tone = vSurface.y > 0.5 ? uFoliage : uMeadow;
    if (vSurface.y > 0.5) pigment *= vec3(0.90, 0.87, 0.90);
    pigment = mix(pigment, tone.rgb * luma, leaf * tone.a);
    float open = clamp(vSurface.x * 6.0 - 3.6, 0.0, 1.0);
    float snow = clamp((vShadow.w - 0.4) * 3.0, 0.0, 1.0) * max(n.y, 0.0) * open;
    pigment = mix(pigment * (1.0 - 0.34 * uGround.y * open), vec3(0.49, 0.53, 0.60), snow);
    float skyward = 0.5 + n.y * 0.5;
    float sunlit = vSurface.w;
    if (uShadowStrength > 0.001 && vShadow.x > 0.0 && vShadow.x < 1.0 &&
        vShadow.y > 0.0 && vShadow.y < 1.0 && vShadow.z < 1.0) {
        vec2 rim = abs(vShadow.xy - 0.5) * 2.0;
        float fade = 1.0 - smoothstep(0.85, 1.0, max(rim.x, rim.y));
        float lit = step(vShadow.z - 0.0015, texture2D(uShadowMap, vShadow.xy).r);
        sunlit *= 1.0 - 0.74 * fade * uShadowStrength * (1.0 - lit);
    }
    vec3 look = vWorld - uEye;
    float range = length(look);
    float back = max(dot(look / max(range, 0.001), uSunDir), 0.0);
    float glow = back * back * back * back;
    float light = 0.12 + max(dot(n,uSunDir), 0.0) * 0.86 + glow * leaf * 0.43;
    vec3 rgb = pigment * vSurface.x * (mix(uBounce, uSkyLight, skyward) +
        uSunLight * sunlit * light * vec3(1.0, 0.95, 0.84));
    vec3 bumped = n;
    vec3 beam;
    float far;
    float warm = 0.0;
", lamp!("uLamp0"), lamp!("uLamp1"), "
    rgb += pigment * warm * vec3(1.0, 0.46, 0.15);
    float mist = 1.0 - pow(0.36788, range * range * uFog.x * clamp((82.0 - vWorld.y) * 0.03, 0.35, 1.0));
    mist = max(mist, clamp((range / uFog.y - 0.8) * 5.0, 0.0, 1.0));
    gl_FragColor = vec4(mix(rgb, uFogColor + uGlow * glow, mist), 1.0);
}
"
);

pub const FS_TERRAIN: &str = concat!(
    "varying vec2 vTexCoord;
varying vec3 vWorld;
varying vec3 vNormal;
varying vec4 vSurface;
varying vec4 vShadow;
uniform sampler2D uTexture;
uniform sampler2D uNormalMap;
uniform sampler2D uVariation;
uniform sampler2D uShadowMap;
uniform sampler2D uTint;
uniform vec2 uShadowTexelSize;
uniform float uShadowStrength;
uniform vec3 uEye;
uniform vec3 uSunDir;
uniform vec3 uSunLight;
uniform vec3 uSkyLight;
uniform vec3 uBounce;
uniform vec3 uFogColor;
uniform vec3 uGlow;
uniform vec4 uFront;
uniform vec3 uFrontAir;
uniform vec2 uFog;
uniform vec4 uMeadow;
uniform vec4 uFoliage;
uniform vec2 uGround;
uniform vec4 uLamp0;
uniform vec4 uLamp1;
uniform vec4 uLamp2;
uniform vec4 uLamp3;
uniform vec4 uLamp4;
uniform vec4 uLamp5;
uniform vec4 uLamp6;
uniform vec4 uLamp7;
uniform sampler2D uFlood;
uniform vec3 uFloodFrom;
uniform float uStill;
uniform float uBelowTurf;
void main() {
    vec3 n = normalize(vNormal);
    vec3 side = abs(n);
    vec2 inner = vec2(abs(vTexCoord.x), vTexCoord.y) * vec2(16.0, 8.0);
    vec2 face = floor(inner);
    vec2 flat = vec2(mix(vWorld.x, vWorld.z, side.x), mix(-vWorld.y, vWorld.z, side.y));
    // Each tile has a border of a tenth of its cell, see fine_tiles.
    vec2 uv = (face + fract(flat) * 0.8 + 0.1) * vec2(0.0625, 0.16666667);
    vec3 right = vec3(1.0 - side.x, 0.0, side.x);
    vec3 down = vec3(0.0, side.y - 1.0, side.y);
    float rock = 0.0;
    vec2 beside = uv;
    vec2 ledge = uv;
    vec2 grit = uv;
    float sandy = 0.0;
    float share = 0.0;
    float bare = 0.0;
    float polish = 1.0;
    if (vTexCoord.x < 0.0) {
        uv = (face + fract(inner) * 0.8 + 0.1) * vec2(0.0625, 0.16666667);
        right = vec3(n.z, 0.0, -n.x);
        if (vSurface.y > 0.01 && vSurface.y < 0.085) {
            // Sloping land takes the tile from above, or from the side where it
            // is steep, see leaning in mesh/ground.rs.
            float lean = dot(vNormal, vNormal);
            side = lean < 3.0 ? vec3(0.0, 1.0, 0.0) : lean < 30.0 ? vec3(1.0, 0.0, 0.0) : vec3(0.0, 0.0, 1.0);
            flat = vec2(mix(vWorld.x, vWorld.z, side.x), mix(-vWorld.y, vWorld.z, side.y));
            // Two materials run into each other in patches with soft rims. Both
            // sides of the border have to agree, so the lower number has the
            // noise reversed. It is coarser than the rim is wide, or it would
            // tear the rim into hard crumbs on steep slopes.
            float code = (vSurface.y - 0.01) * 1428.5714;
            float other = floor(code + 0.02);
            float bent = (texture2D(uVariation, fract(vWorld.xz * 0.27)).r - 0.43) * 1.1 + (texture2D(uVariation, fract(vWorld.xz * 1.9)).r - 0.43) * 0.22;
            // It lies on the slope, or a steep one would draw it into stripes.
            float edge = (texture2D(uVariation, fract(flat * 0.09)).r - 0.43) * 1.1 + (texture2D(uVariation, fract(flat * 0.53)).r - 0.43) * 0.9 + bent * 0.22;
            float own = face.x + face.y * 16.0;
            edge *= other > own ? 1.0 : -1.0;
            share = clamp(((code - other) * 1.1111 - 0.5 - edge * 0.75) * 2.4 + 0.5, 0.0, 1.0);
            vec2 next = vec2(fract(other * 0.0625) * 16.0, floor(other * 0.0625));
            // Soil and snow slip off where it is too steep, below lies rock.
            // These patterns leave out the height, it would cancel the way
            // down a slope and draw streaks.
            bare = 0.57 - n.y + (texture2D(uVariation, fract(vWorld.xz * 0.11)).r - 0.43) * 0.4;
            bare = clamp(bare * 4.5 + 0.5, 0.0, 1.0);
            // Sandstone below sand, both kinds run into each other as well.
            sandy = mix(abs(own - 7.0) < 0.5 ? 1.0 : 0.0, abs(other - 7.0) < 0.5 ? 1.0 : 0.0, share);
            // Large stones, small ones show their pattern. Bent, no stone is
            // like the next.
            // Gravel and the basalt of a volcano, tiles 8 and 93, stay on
            // every slope, and are always dull.
            float black = abs(own - 93.0) < 0.5 ? 1.0 : 0.0;
            float dark = abs(other - 93.0) < 0.5 ? 1.0 : 0.0;
            polish = 1.0 - mix(abs(own - 8.0) < 0.5 ? 1.0 : black, abs(other - 8.0) < 0.5 ? 1.0 : dark, share);
            bare *= polish;
            rock = abs(own - 1.0) < 0.5 ? 1.0 : black;
            vec2 large = flat * 0.29 + bent;
            uv = (face + fract(mix(flat, large, rock)) * 0.8 + 0.1) * vec2(0.0625, 0.16666667);
            float stone = abs(other - 1.0) < 0.5 ? 1.0 : dark;
            beside = (next + fract(mix(flat, large, stone)) * 0.8 + 0.1) * vec2(0.0625, 0.16666667);
            ledge = (vec2(1.0, 0.0) + fract(large) * 0.8 + 0.1) * vec2(0.0625, 0.16666667);
            // Sandstone lies in level layers, whichever way a slope looks.
            vec2 strata = vec2((vWorld.x + vWorld.z) * 0.7, bent * 0.16 - vWorld.y);
            grit = (vec2(15.0, 1.0) + fract(strata) * 0.8 + 0.1) * vec2(0.0625, 0.16666667);
            rock = mix(mix(rock, stone, share), 1.0 - sandy, bare);
            right = vec3(1.0 - side.x, 0.0, side.x);
            down = vec3(0.0, side.y - 1.0, side.y);
        }
    }
    vec4 tex = mix(texture2D(uTexture, uv), texture2D(uTexture, beside), share);
    vec4 bedrock = mix(texture2D(uTexture, ledge), texture2D(uTexture, grit), sandy);
    // Stones come through one by one, the dark joints between them stay green.
    bare = clamp(bare * 3.0 - 1.0 + (bedrock.g - 0.5) * 3.0 * bare, 0.0, 1.0);
    tex = mix(tex, bedrock, bare);
    vec4 material = texture2D(uNormalMap, bare > 0.5 ? (sandy > 0.5 ? grit : ledge) : share > 0.5 ? beside : uv);
    // A blade of grass has one colour, not the pattern of the whole meadow.
    if (vTexCoord.x < 0.0 && vSurface.y > 0.25 && vSurface.y < 0.43) {
        tex.rgb = mix(vec3(0.33, 0.53, 0.17), tex.rgb, 0.35);
        material.rg = vec2(0.5, 0.5);
    }
    vec3 relief = material.rgb * 2.0 - 1.0;
    float near = clamp(1.3 - vSurface.z * 0.03, 0.0, 1.0);
    vec3 bumped = normalize(right * relief.x * 1.5 * near + down * relief.y * 1.5 * near + n);
    float wide = texture2D(uVariation, fract(vWorld.xz * 0.047 + vWorld.y * vec2(0.012, 0.017))).r;
    float patch = (wide - 0.43) * material.a;
    vec3 albedo = tex.rgb * tex.rgb * (vec3(1.0) + vec3(0.9, 0.35, -0.35) * patch);

    // Layers of rock, some paler than others.
    albedo *= 1.0 + rock * (texture2D(uVariation, fract(vec2((vWorld.x + vWorld.z) * 0.009, vWorld.y * 0.055 + wide * 0.12))).r - 0.45) * 1.35;

    // Squaring makes the painted colours stronger than real ground.
    albedo = mix(albedo, vec3(dot(albedo, vec3(0.3, 0.6, 0.1))), 0.2);

    // Green takes the tone of the season, leaves turn more than grass.
    float green = clamp((tex.g - max(tex.r, tex.b)) * 7.0, 0.0, 1.0);
    vec4 tone = vSurface.y > 0.5 ? uFoliage : uMeadow;
    vec3 dyed = dot(albedo, vec3(0.3, 0.6, 0.1)) * tone.rgb * (vec3(1.0) + vec3(0.7, -0.5, 0.2) * (wide - 0.43));
    albedo = mix(albedo, dyed, green * tone.a);
    // Between the blades of grass it is darker, see mesh/turf.rs.
    float deep = n.y > 0.5 && vSurface.y > -0.01 && vSurface.y < 0.09 && uBelowTurf > 0.0 ? clamp(1.0 - vSurface.z * uBelowTurf, 0.0, 1.0) : 0.0;
    albedo *= 1.0 - 0.45 * green * deep;
    // Rain and snow reach only what lies open, and nothing stays on what glows.
    float open = clamp(vSurface.x * 6.0 - 3.6, 0.0, 1.0) * clamp(4.0 - vSurface.x * 2.0, 0.0, 1.0);
    float level = clamp(n.y * 4.0 - 2.0, 0.0, 1.0);
    float snow = open * level * clamp((vShadow.w - wide) * 4.0, 0.0, 1.0);
    float wet = open * uGround.y * (1.0 - snow);
    float soak = vSurface.y < -0.05 ? 0.0 : 0.9;
    // Waves keep the shore wet and dark, but no dry pit.
    float shore = min(open, 1.0 + vSurface.y * 250.0) * clamp(65.65 - vWorld.y, 0.0, 0.45);
    // Water in the pores makes a colour deeper, a dark one most of all.
    albedo = mix(albedo * (1.0 - max((0.58 - 0.5 * albedo) * wet * soak, shore)), vec3(0.49, 0.53, 0.60), snow);
    bumped = normalize(mix(bumped, n, snow));

    float facing = dot(n, uSunDir);
    float direct = max(dot(bumped, uSunDir), 0.0) * clamp(facing * 6.0, 0.0, 1.0);
    // Leaves and grass let light through from behind.
    float through = max(vSurface.y, 0.0) * (0.22 + 0.4 * max(-facing, 0.0));
    float lit = vSurface.w;
    vec3 sun = uSunLight;
    if (uShadowStrength > 0.001 && vShadow.x > 0.0 && vShadow.x < 1.0 &&
        vShadow.y > 0.0 && vShadow.y < 1.0 && vShadow.z < 1.0) {
        float depth = vShadow.z - uShadowTexelSize.x * 1.1 / max(abs(facing), 0.24);
        // Turn the pattern per point. Noise hides better than steps.
        float angle = fract(sin(dot(floor(vWorld.xz * 48.0) + floor(vWorld.y * 48.0), vec2(12.9898, 78.233))) * 43758.5) * 6.2831853;
        vec2 turn = vec2(cos(angle), sin(angle)) * uShadowTexelSize;
        vec2 across = vec2(-turn.y, turn.x);
        vec2 tap;
        lit = 0.0;
",
    shadow_tap!("0.32", "0.10"), shadow_tap!("-0.21", "0.46"),
    shadow_tap!("-0.55", "-0.17"), shadow_tap!("0.12", "-0.62"),
    shadow_tap!("0.86", "-0.24"), shadow_tap!("0.63", "0.75"),
    shadow_tap!("-0.32", "1.10"), shadow_tap!("-1.12", "0.42"),
    shadow_tap!("-0.98", "-0.86"), shadow_tap!("-0.14", "-1.42"),
    shadow_tap!("1.02", "-1.08"), shadow_tap!("1.52", "0.30"),
    "        // Coloured glass between here and the sun.
        vec4 pane = texture2D(uTint, mix(vShadow.xy, tap, 0.5));
        sun *= vShadow.z > pane.a + 0.0015 ? pane.rgb : vec3(1.0);
        vec2 rim = abs(vShadow.xy - 0.5);
        lit = mix(lit, vSurface.w, clamp((max(rim.x, rim.y) - 0.425) * 13.4, 0.0, 1.0));
    }
    vec3 beam;
    float far;
    float warm = 0.0;
",
    lamp!("uLamp0"), lamp!("uLamp1"), lamp!("uLamp2"), lamp!("uLamp3"),
    lamp!("uLamp4"), lamp!("uLamp5"), lamp!("uLamp6"), lamp!("uLamp7"),
    "    vec3 spot = vWorld + n * 0.5;
", flood!(), "    vec3 eye = vWorld - uEye;
    float distance = length(eye);
    vec3 ray = eye / max(distance, 0.001);
    // Where no sky is left the sun never comes, whatever the map has seen.
    lit *= clamp(vSurface.x * 24.0, 0.0, 1.0);
    vec3 halfway = normalize(uSunDir - ray);
    float gloss = pow(max(dot(bumped, halfway), 0.001), 28.0) * (1.0 - material.a * 0.75) * 0.35 * polish;
    vec3 sky = mix(uBounce, uSkyLight, bumped.y * 0.5 + 0.5) * min(vSurface.x, 1.25);
    vec3 light = sky + sun * lit * (direct + through) + vec3(1.0, 0.46, 0.15) * warm * 1.5;
    // A cool lamp behind polished glass, warm fire elsewhere.
    light += mix(vec3(6.0, 3.4, 1.4), vec3(2.6, 4.0, 6.0), step(vSurface.y, -0.36)) * clamp(vSurface.x - 2.0, 0.0, 1.0);
    vec3 color = albedo * light + sun * lit * gloss * direct;

    // Polished things have a negative value here: lacquer up to a half, then
    // bare metal. They mirror sky, horizon and ground.
    if (vSurface.y < -0.05) {
        float metal = clamp(-vSurface.y * 4.0 - 2.2, 0.0, 1.0);
        float edge = 1.0 - max(-dot(ray, bumped), 0.0);
        float rim = edge * edge * edge * edge;
        vec3 mirror = ray - bumped * (2.0 * dot(ray, bumped));
        float up = clamp(mirror.y * 5.0 + 0.5, 0.0, 1.0);
        float line = 1.0 - clamp(abs(mirror.y - 0.12) * 4.0, 0.0, 1.0);
        vec3 seen = mix(uBounce * 0.7, uSkyLight * (1.0 + line * 0.9), up) * min(vSurface.x, 1.0);
        float glint = pow(max(dot(mirror, uSunDir), 0.001), mix(220.0, 60.0, metal)) * lit;
        vec3 tone = mix(vec3(0.05 + rim * 0.75), albedo * 1.5 + rim * 0.3, metal);
        color = color * (1.0 - metal * 0.72) + tone * (seen * 1.35 + uSunLight * glint * 5.0 + vec3(1.0, 0.46, 0.15) * warm * 1.2);
    }

    // Haze gathers in low places and glows around the sun.
    float low = clamp((82.0 - vWorld.y) * 0.03, 0.35, 1.0);
    float haze = 1.0 - pow(0.36788, distance * distance * uFog.x * low);
    haze = max(haze, clamp((distance - uFog.y * 0.8) / (uFog.y * 0.2), 0.0, 1.0));
    float toward = max(dot(ray, uSunDir), 0.0);
    vec3 air = uFogColor + uGlow * toward * toward * toward * toward;
    // Before a storm front the distance is as dark as the front.
    float along = dot(ray.xz, uFront.xy);
    float aside = ray.x * uFront.y - ray.z * uFront.x;
    along *= inversesqrt(along * along + 0.3 * aside * aside + 0.001);
    air = mix(air, uFrontAir, clamp((along - uFront.z) * 9.0, 0.0, 1.0) * clamp((uFront.w - along) * 3.0, 0.0, 1.0));
    // Zero for what moves by itself, FS_GATHER asks for it.
    gl_FragColor = vec4(mix(color, air, haze), uStill);
}
"
);

/// The land with a layer per material instead of tiles in one picture: no
/// borders, sharp up close and calm far away.
pub fn layered() -> [alloc::string::String; 2] {
    const CELL: &str = " * vec2(0.0625, 0.16666667);";
    let vs = VS_TERRAIN
        .replace("uniform vec3 uWind;", "uniform vec3 uWind;\nuniform vec3 uNear;\nuniform float uHide;")
        // See mesh::foliage::SHADE.
        .replace("    vec4 shadow = uLightMVP * world;", "    if (uHide > 0.5 && aTexCoord.x < 0.0 && (abs(aTranslucency - 0.48) < 0.004 || abs(aTranslucency - 0.68) < 0.004)) gl_Position = vec4(2.0, 2.0, 2.0, 1.0);\n    vec4 shadow = uLightMVP * world;")
        .replace("varying vec4 vShadow;", "varying vec4 vShadow;\nvarying vec3 vLocal;")
        .replace("    vWorld = aPosition;", "    vWorld = aPosition;\n    vLocal = aPosition - uNear;");
    let fs = FS_TERRAIN
        .replace("uniform sampler2D uTexture;", "uniform sampler2DArray uTexture;\nuniform float uFine;")
        .replace("varying vec4 vShadow;", "varying vec4 vShadow;\nvarying vec3 vLocal;")
        .replace("uniform sampler2D uNormalMap;", "uniform sampler2DArray uNormalMap;")
        .replace("vec2(mix(vWorld.x, vWorld.z, side.x), mix(-vWorld.y, vWorld.z, side.y))", "vec2(mix(vLocal.x, vLocal.z, side.x), mix(-vLocal.y, vLocal.z, side.y))")
        .replace(&alloc::format!("uv = (face + fract(flat) * 0.8 + 0.1){CELL}"), "uv = flat;")
        .replace(&alloc::format!("uv = (face + fract(inner) * 0.8 + 0.1){CELL}"), "uv = fract(inner);")
        .replace(&alloc::format!("uv = (face + fract(mix(flat, large, rock)) * 0.8 + 0.1){CELL}"), "uv = mix(flat, large, rock);")
        .replace(&alloc::format!("beside = (next + fract(mix(flat, large, stone)) * 0.8 + 0.1){CELL}"), "beside = mix(flat, large, stone);\n            layers.y = next.x + next.y * 16.0;")
        .replace("    vec2 beside = uv;\n", "    vec2 beside = uv;\n    vec2 layers = vec2(0.0);\n")
        .replace(&alloc::format!("ledge = (vec2(1.0, 0.0) + fract(large) * 0.8 + 0.1){CELL}"), "ledge = large;")
        .replace("vec2((vWorld.x + vWorld.z) * 0.7, bent * 0.16 - vWorld.y)", "vec2((vLocal.x + vLocal.z) * 0.7, bent * 0.16 - vLocal.y)")
        .replace(&alloc::format!("grit = (vec2(15.0, 1.0) + fract(strata) * 0.8 + 0.1){CELL}"), "grit = strata;")
        .replace("vec4 tex = mix(texture2D(uTexture, uv), texture2D(uTexture, beside), share);", "layers.x = face.x + face.y * 16.0;\n    vec4 tex = mix(texture2DArray(uTexture, vec3(uv, layers.x), uFine), texture2DArray(uTexture, vec3(beside, layers.y), uFine), share);")
        .replace("mix(texture2D(uTexture, ledge), texture2D(uTexture, grit), sandy)", "mix(texture2DArray(uTexture, vec3(ledge, 1.0), uFine), texture2DArray(uTexture, vec3(grit, 31.0), uFine), sandy)")
        .replace("vec4 material = texture2D(uNormalMap, bare > 0.5 ? (sandy > 0.5 ? grit : ledge) : share > 0.5 ? beside : uv);", "vec4 material = vec4(texture2DArray(uNormalMap, bare > 0.5 ? (sandy > 0.5 ? vec3(grit, 31.0) : vec3(ledge, 1.0)) : share > 0.5 ? vec3(beside, layers.y) : vec3(uv, layers.x), uFine).rg, 0.0, tex.a);");
    [vs, fs]
}

/// The land with what only a hall needs: old cloth, and armour that mirrors
/// its walls, windows and lamps. A driver that takes each program in one piece
/// of 64 KiB has no room for it and shows both as ordinary cloth and metal.
pub fn furnished(fs: &str) -> alloc::string::String {
    fs.replace(CLOTH_BEFORE, &alloc::format!("{CLOTH}{CLOTH_BEFORE}")).replace(ARMOUR_BEFORE, &alloc::format!("{ARMOUR}{ARMOUR_BEFORE}"))
}

pub const CLOTH_BEFORE: &str = "    // Between the blades of grass it is darker";
pub const ARMOUR_BEFORE: &str = "        color = color * (1.0 - metal * 0.72)";
/// See mesh/vault.rs.
pub const CLOTH: &str = "    // Old cloth has lost much of its colour.
    float faded = vSurface.y < -0.02 && vSurface.y > -0.045 ? 1.0 : 0.0;
    albedo = mix(albedo, mix(albedo, vec3(dot(albedo, vec3(0.3, 0.6, 0.1))), 0.38) * 0.55, faded);
";
pub const ARMOUR: &str = "        // Armour in a hall mirrors dark walls, high windows and lamps.
        if (vSurface.y < -1.0) {
            float scratch = texture2D(uVariation, fract(vec2(vWorld.x * 7.0 + vWorld.z * 5.0, vWorld.y * 0.9))).r + texture2D(uVariation, fract(vec2(vWorld.y * 6.0, vWorld.x * 1.1 - vWorld.z))).r;
            float worn = texture2D(uVariation, fract(vWorld.xy * 1.7 + vWorld.z * 1.3)).r;
            float around = fract(mirror.x * 1.4 + 0.5 + (scratch - 0.86) * 0.05);
            float high = mirror.y * 2.2 - 0.25;
            float window = clamp(2.2 - abs(around - 0.5) * 11.0, 0.0, 1.0) * clamp(2.4 - abs(high - 0.35) * 5.0, 0.0, 1.0) * clamp(abs(fract(high * 2.5) - 0.5) * 14.0 - 0.6, 0.25, 1.0);
            float below = clamp(0.5 - mirror.y * 1.6, 0.0, 1.0);
            seen = uSkyLight * min(vSurface.x, 1.0) * (0.2 + 0.2 * below + window * 2.6 + clamp(1.6 - abs(around - 0.5) * 6.0, 0.0, 1.0) * below * 0.7);
            float flame = pow(max(dot(mirror, vec3(0.0, 0.45, 0.893)), 0.001), 24.0);
            tone = (albedo * vec3(0.86, 0.97, 1.1) + rim * 0.22) * (0.72 + 0.3 * worn + 0.22 * (scratch - 0.86));
            color *= 0.4;
            warm *= 0.35 + flame * 4.0;
        }
";

/// Coloured glass as the sun sees it, for the light behind it.
pub const VS_TINT: &str = "attribute vec3 aPosition;
attribute vec3 aNormal;
uniform mat4 uLightMVP;
uniform vec3 uShift;
varying vec4 vPane;
void main() {
    vec4 place = uLightMVP * vec4(aPosition, 1.0);
    vPane = vec4(aNormal, place.z * 0.5 + 0.5);
    gl_Position = place + vec4(uShift, 0.0);
}
";

/// The kind of glass is the length of the normal, as in the glass pass.
/// Clear glass leaves the light as it is.
pub const FS_TINT: &str = "varying vec4 vPane;
void main() {
    float kind = length(vPane.xyz);
    vec3 dye = mix(vec3(0.92, 0.045, 0.04), vec3(0.06, 0.52, 0.11), clamp((kind - 2.4) * 5.0, 0.0, 1.0));
    dye = mix(dye, vec3(0.98, 0.40, 0.035), clamp((kind - 3.4) * 5.0, 0.0, 1.0));
    gl_FragColor = vec4(mix(vec3(1.0), dye, clamp((kind - 1.4) * 5.0, 0.0, 1.0)), vPane.w);
}
";

/// Turn the last line of the sky and water shaders into linear light.
pub const SKY_END: &str = "gl_FragColor = vec4(sky, 1.0);";
/// One height of the veil of light: a folded curtain, seen from below.
macro_rules! veil {
    ($high:literal, $color:literal) => {
        concat!("        at = ray.xz / (ray.y + 0.12) * ", $high, ";
        fold = at.y - 0.9 + sin(at.x * 0.9 + uCurtain.y * 3.0) * 0.55 + sin(at.x * 2.3 - uCurtain.y * 5.0) * 0.20;
        other = at.y + 1.5 + sin(at.x * 0.7 - uCurtain.y * 2.0 + 1.7) * 0.7 + sin(at.x * 1.9 + uCurtain.y * 4.0) * 0.18;
        rays = 0.62 + 0.38 * sin(at.x * 11.0 + sin(at.x * 4.3 + uCurtain.y * 7.0) * 2.0 + uCurtain.y * 9.0);
        veil += ", $color, " * rays * (1.0 / (1.0 + fold * fold * thin) + 0.6 / (1.0 + other * other * thin * 0.75));
")
    };
}

pub const SKY_LINEAR: &str = concat!(
    "float night = clamp(1.0 - dot(uSkyHorizon, vec3(1.2)), 0.0, 1.0);
    vec3 field = ray * 85.0;
    vec3 spot = floor(field);
    float seed = fract(sin(dot(spot, vec3(12.9898, 78.233, 37.719))) * 43758.5);
    // A star in every fortieth cell, of different brightness.
    float star = clamp(1.0 - length(field - spot - 0.5) * 3.2, 0.0, 1.0) * clamp((seed - 0.975) * 40.0, 0.0, 1.0);
    float toward = -dot(ray, uSunDir);
    float moon = clamp((toward - 0.9986) * 4000.0, 0.0, 1.0);
    vec3 spots = floor(ray * 160.0);
    moon *= 0.8 + 0.2 * fract(sin(dot(spots, vec3(39.35, 11.13, 83.15))) * 4375.85);
    float halo = pow(max(toward, 0.001), 60.0) * 0.05;
    vec3 dark = vec3(0.008, 0.013, 0.03) + vec3(0.7, 0.8, 1.0) * (star * 1.6 * clamp(ray.y * 5.0, 0.0, 1.0) + halo);
    // A shooting star: its head has come to uFall.x of the way.
    vec3 path = uFallTo - uFallFrom;
    float passed = dot(ray - uFallFrom, path) / max(dot(path, path), 0.0001);
    // Its way is an arc on the sky.
    float beside = abs(dot(ray, normalize(cross(uFallFrom, uFallTo) + vec3(0.0, 0.0, 0.00001))));
    float trail = clamp(1.0 - (uFall.x - passed) * 1.7, 0.0, 1.0);
    float glint = trail * trail * clamp(1.0 - beside * (300.0 + 500.0 * (uFall.x - passed)), 0.0, 1.0) * step(passed, uFall.x) * step(0.0, passed) * step(0.001, uFall.y);
    dark += vec3(0.85, 0.93, 1.0) * (uFall.y * glint);
    if (uCurtain.x > 0.0 && ray.y > 0.0) {
        vec3 veil = vec3(0.0);
        vec2 at;
        float fold;
        float other;
        float rays;
        // Far away the heights lie apart, there they have to flow together.
        float thin = mix(3.0, 60.0, clamp(ray.y * 2.6 - 0.15, 0.0, 1.0));
", veil!("1.00", "vec3(0.05, 0.60, 0.26)"), veil!("1.07", "vec3(0.05, 0.50, 0.28)"), veil!("1.15", "vec3(0.05, 0.36, 0.30)"), veil!("1.24", "vec3(0.10, 0.22, 0.34)"), veil!("1.34", "vec3(0.18, 0.11, 0.34)"), veil!("1.45", "vec3(0.20, 0.05, 0.26)"), "        dark += veil * (0.34 * uCurtain.x * clamp(ray.y * 5.0, 0.0, 1.0));
    }
    cover *= edge;
    dark = dark * (1.0 - cover * 0.7) + vec3(2.6, 2.7, 2.5) * moon * (1.0 - cover * 0.6);
    gl_FragColor = vec4(sky * sky * 1.25 + uSunColor * disc * uSunOpacity * 9.0 + dark * night, 1.0 - clamp(glint * 4.0, 0.0, 1.0));");
pub const WATER_END: &str = "gl_FragColor = vec4(mix(color, uSkyHorizon, haze), alpha);";
/// The haze of the land, or a far lake would stand out of it.
pub const WATER_HAZE: &str = "clamp((vDist - uFog.x) / (uFog.y - uFog.x), 0.0, 1.0);";
pub const WATER_AIR: &str = "length(vSurface - uEye);
    haze = max(1.0 - pow(0.36788, haze * haze * uFog.x), clamp(haze / uFog.y * 5.0 - 4.0, 0.0, 1.0));";
pub const WATER_LINEAR: &str = "color = color * color * clamp(uBrightness * 2.4, 0.0, 1.25);
    // A wide soft path below the moon that glitters close by. A narrow bright
    // one would turn every wave into a white stripe.
    float moon = clamp(-13.0 - 14.0 * toward, 0.0, 1.0) * (1.0 - uSunOpacity);
    color += sparkle * 3.0 + moon * moon * (0.045 + moon * 0.08);
    gl_FragColor = vec4(mix(color, uSkyHorizon * uSkyHorizon * 1.25, haze), alpha);";

/// Close by the path of the moon glitters.
const MOON: &str = "moon * 0.08";
const MOON_GLITTER: &str = "moon * mix(0.08, glitter * glitter * 0.14, clamp(1.4 - vDist * 0.02, 0.0, 1.0))";
const GLITTER: &str = "float glitter = max(sin(dot(vSurface, vec3(9.7, 0.0, 3.1)) + a * 2.0) + sin(dot(vSurface, vec3(-4.1, 0.0, 12.3)) + b * 2.0) + c - 0.7, 0.0);
    color += sparkle";

/// Long waves push short ones about. Both faces at an edge sample the
/// same gust even when one edge is divided and the other is a single span.
const RIPPLES: &str = "    vec2 ripple = vWave.xy;
    float strength = vTilt.z;";
const GUSTS: &str = "    float bend = 2.1 * sin(vWave.x * 0.11 - vWave.y * 0.05);
    vec2 push = vec2(sin(vWave.y * 0.3 + vWave.x * 0.15), sin(vWave.x * 0.25 - vWave.y * 0.15)) * 2.4;
    vec2 ripple = vWave.xy + push + vec2(bend, -bend * 1.3);
    float strength = vTilt.z * (1.0 + (0.28 / 0.72) * sin(vWave.x * 0.05 + vWave.y * 0.1));";

/// Water for the picture in linear light. The one that follows rays through
/// the blocks has no room left for the glitter.
pub fn linear_water(fragment: &str) -> alloc::string::String {
    let linear = fragment.replace(WATER_HAZE, WATER_AIR).replace(WATER_END, WATER_LINEAR);
    if fragment.contains("vec4 voxel;") {
        return linear;
    }
    linear.replace(RIPPLES, GUSTS).replace(MOON, MOON_GLITTER).replace("color += sparkle", GLITTER)
}

pub const VS_SCREEN: &str = "attribute vec2 aPosition;
varying vec2 vUv;
void main() {
    vUv = vec2(aPosition.x * 0.5 + 0.5, 0.5 - aPosition.y * 0.5);
    gl_Position = vec4(aPosition, 0.0, 1.0);
}
";

macro_rules! occlusion_tap {
    ($x:literal, $y:literal) => {
        concat!(
            "    tap = vec2(", $x, ", ", $y, ");
    tap = at + vec2(tap.x * turn.x - tap.y * turn.y, tap.x * turn.y + tap.y * turn.x) * reach;
    tap = (floor(tap / uPoint) + 0.5) * uPoint;
    other = uLens.z / (uLens.w - texture2D(uDepth, tap).r);
    delta = vec3((tap - 0.5) * uLens.xy, 1.0) * other - here;
    far = dot(delta, delta);
    hidden += max(dot(delta, normal) - 0.0015 * z - 0.02, 0.0) * inversesqrt(far + 0.02) * clamp(1.6 - far * 0.45, 0.0, 1.0);
"
        )
    };
}

/// The scene as it is, for glass that shows what is behind it.
pub const FS_COPY: &str = "varying vec2 vUv;
uniform sampler2D uScene;
void main() {
    gl_FragColor = texture2D(uScene, vUv);
}
";

/// How much nearby geometry covers each point, from the depth alone.
pub const FS_OCCLUSION: &str = concat!(
    "varying vec2 vUv;
uniform sampler2D uDepth;
uniform vec4 uLens;
uniform vec2 uTexel;
uniform vec2 uPoint;
void main() {
    // This has half the size, so its points lie on the borders between those
    // of the depth. Without choosing one, lines stand on slanted walls.
    vec2 at = (floor(vUv / uPoint + 0.25) + 0.5) * uPoint;
    float raw = texture2D(uDepth, at).r;
    float z = uLens.z / (uLens.w - raw);
    vec3 here = vec3((at - 0.5) * uLens.xy, 1.0) * z;
    vec2 dx = vec2(uPoint.x * 2.0, 0.0);
    vec2 dy = vec2(0.0, uPoint.y * 2.0);
    // Take the neighbour on the same surface on both axes.
    float za = uLens.z / (uLens.w - texture2D(uDepth, at - dx).r);
    float zb = uLens.z / (uLens.w - texture2D(uDepth, at + dx).r);
    float zc = uLens.z / (uLens.w - texture2D(uDepth, at - dy).r);
    float zd = uLens.z / (uLens.w - texture2D(uDepth, at + dy).r);
    vec3 a = here - vec3((at - dx - 0.5) * uLens.xy, 1.0) * za;
    vec3 b = vec3((at + dx - 0.5) * uLens.xy, 1.0) * zb - here;
    vec3 c = here - vec3((at - dy - 0.5) * uLens.xy, 1.0) * zc;
    vec3 d = vec3((at + dy - 0.5) * uLens.xy, 1.0) * zd - here;
    vec3 along = abs(a.z) < abs(b.z) ? a : b;
    vec3 below = abs(c.z) < abs(d.z) ? c : d;
    vec3 normal = normalize(cross(below, along));
    // Sixteen directions in squares of four by four. Any four that lie two
    // apart are a quarter turn from each other, so the mean of a square is
    // smooth wherever it begins.
    vec2 dot4 = floor(vUv / uTexel) * 0.25;
    vec2 pair = floor(fract(dot4) * 2.0);
    vec2 one = floor(fract(dot4 * 2.0) * 2.0);
    float angle = (pair.x * 0.25 + pair.y * 0.5 + one.x * 0.0625 + one.y * 0.125) * 6.2831853;
    vec2 turn = vec2(cos(angle), sin(angle));
    vec2 reach = vec2(1.1) / (uLens.xy * max(z, 0.8));
    float hidden = 0.0;
    vec2 tap;
    float other;
    vec3 delta;
    float far;
",
    occlusion_tap!("0.10", "0.03"), occlusion_tap!("-0.11", "0.16"),
    occlusion_tap!("-0.17", "-0.23"), occlusion_tap!("0.24", "-0.28"),
    occlusion_tap!("0.45", "0.12"), occlusion_tap!("0.18", "0.55"),
    occlusion_tap!("-0.47", "0.47"), occlusion_tap!("-0.74", "-0.12"),
    occlusion_tap!("-0.38", "-0.75"), occlusion_tap!("0.40", "-0.84"),
    occlusion_tap!("0.95", "-0.25"), occlusion_tap!("0.72", "0.68"),
    "    // Each point counts by its height above the surface alone, however near it
    // is. A gentle fold in the land keeps most of its light that way.
    float open = clamp(1.0 - hidden * 0.14, 0.0, 1.0);
    open = mix(open, 1.0, clamp(z * 0.03 - 0.3, 0.0, 1.0));
    gl_FragColor = vec4(raw > 0.99999 ? 1.0 : open, 0.0, 0.0, 1.0);
}
"
);

/// Keep what is brighter than the picture can show, at a quarter of the size.
pub const FS_BRIGHT: &str = "varying vec2 vUv;
uniform sampler2D uScene;
uniform vec2 uTexel;
void main() {
    vec3 a = min(texture2D(uScene, vUv + vec2(-1.0, -1.0) * uTexel).rgb, 12.0);
    vec3 b = min(texture2D(uScene, vUv + vec2(1.0, -1.0) * uTexel).rgb, 12.0);
    vec3 c = min(texture2D(uScene, vUv + vec2(-1.0, 1.0) * uTexel).rgb, 12.0);
    vec3 d = min(texture2D(uScene, vUv + vec2(1.0, 1.0) * uTexel).rgb, 12.0);
    vec3 color = (a + b + c + d) * 0.25;
    float light = max(color.r, max(color.g, color.b));
    gl_FragColor = vec4(color * max(light - 1.70, 0.0) / max(light, 0.001), 1.0);
}
";

pub const FS_BLUR: &str = "varying vec2 vUv;
uniform sampler2D uScene;
uniform vec2 uStep;
void main() {
    vec3 sum = texture2D(uScene, vUv).rgb * 0.227027;
    sum += (texture2D(uScene, vUv + uStep * 1.384615).rgb + texture2D(uScene, vUv - uStep * 1.384615).rgb) * 0.316216;
    sum += (texture2D(uScene, vUv + uStep * 3.230769).rgb + texture2D(uScene, vUv - uStep * 3.230769).rgb) * 0.070270;
    gl_FragColor = vec4(sum, 1.0);
}
";

macro_rules! ray_tap {
    ($t:literal, $w:literal) => {
        concat!(
            "    seen += (texture2D(uDepth, mix(start, uSun.xy, ", $t, ")).r > 0.99999 ? ", $w, " : 0.0);
"
        )
    };
}

/// Shafts of light: how much open sky lies between a point and the sun.
pub const FS_RAYS: &str = concat!(
    "varying vec2 vUv;
uniform sampler2D uDepth;
uniform vec3 uSun;
uniform vec2 uTexel;
void main() {
    float jitter = fract(sin(dot(floor(vUv / uTexel), vec2(39.3468, 11.1351))) * 43758.5) * 0.07;
    vec2 start = mix(vUv, uSun.xy, jitter);
    float seen = 0.0;
",
    ray_tap!("0.00", "0.10"), ray_tap!("0.07", "0.10"), ray_tap!("0.14", "0.10"),
    ray_tap!("0.21", "0.09"), ray_tap!("0.28", "0.09"), ray_tap!("0.35", "0.08"),
    ray_tap!("0.42", "0.08"), ray_tap!("0.49", "0.08"), ray_tap!("0.56", "0.07"),
    ray_tap!("0.63", "0.07"), ray_tap!("0.70", "0.05"), ray_tap!("0.77", "0.05"),
    ray_tap!("0.84", "0.02"), ray_tap!("0.91", "0.02"),
    "    vec2 off = (vUv - uSun.xy) * vec2(uTexel.y / uTexel.x, 1.0);
    float near = clamp(1.0 - length(off) * 0.75, 0.0, 1.0);
    gl_FragColor = vec4(vec3(seen * near * near * uSun.z), 1.0);
}
"
);

macro_rules! mist_tap {
    ($t:literal) => {
        concat!(
            "    t = (", $t, " + jitter) * stride;
    spot = uEye + ray * t;
    cloud = texture2D(uVariation, fract(spot.xz * 0.0078125 + vec2(uTime, uTime * 0.5))).r;
    cloud += texture2D(uVariation, fract(spot.zx * 0.03125 + spot.y * 0.011 - vec2(uTime * 2.0, uTime))).r * 0.6;
    thick = clamp((uMist.y - spot.y + cloud * 5.0) * 0.16, 0.0, 1.0) * clamp(cloud * 2.0 - 0.65, 0.2, 1.2);
    left = left * (1.0 - min(thick * stride * uMist.x, 0.9));
"
        )
    };
}

/// Mist over low ground, half the size. Alpha says how much it hides.
pub const FS_MIST: &str = concat!(
    "varying vec2 vUv;
uniform sampler2D uDepth;
uniform sampler2D uVariation;
uniform vec4 uLens;
uniform vec2 uTexel;
uniform vec3 uRight;
uniform vec3 uUp;
uniform vec3 uForward;
uniform vec3 uEye;
uniform vec3 uSunDir;
uniform vec3 uColor;
uniform vec3 uGlow;
uniform vec3 uMist;
uniform float uTime;
void main() {
    vec3 ray = uForward + uRight * ((vUv.x - 0.5) * uLens.x) - uUp * ((vUv.y - 0.5) * uLens.y);
    float z = uLens.z / (uLens.w - texture2D(uDepth, vUv).r);
    float stride = min(z, uMist.z) * 0.1;
    float jitter = fract(sin(dot(floor(vUv / uTexel), vec2(12.9898, 78.233))) * 43758.5);
    float left = 1.0;
    float t;
    float cloud;
    float thick;
    vec3 spot;
",
    mist_tap!("0.0"), mist_tap!("1.0"), mist_tap!("2.0"), mist_tap!("3.0"), mist_tap!("4.0"),
    mist_tap!("5.0"), mist_tap!("6.0"), mist_tap!("7.0"), mist_tap!("8.0"), mist_tap!("9.0"),
    "    float toward = max(dot(normalize(ray), uSunDir), 0.0);
    toward = toward * toward;
    float hides = (1.0 - left) * 0.94;
    gl_FragColor = vec4((uColor + uGlow * (0.12 + toward * toward)) * hides, hides);
}
"
);

macro_rules! beam_tap {
    ($t:literal) => {
        concat!(
            "    t = (", $t, " + jitter) * stride;
    spot = uEye + ray * t;
    deep = max(uMist.y - spot.y, 0.0);
    place = spot.xz + slope * deep;
    wave = texture2D(uVariation, fract(place * 0.015625 + vec2(uTime, 0.0))).r;
    wave += texture2D(uVariation, fract(place.yx * 0.0234375 - vec2(0.0, uTime))).r;
    sum += clamp(wave * 4.0 - 3.6, 0.0, 1.0) * clamp(deep * 2.0, 0.0, 1.0) * clamp(1.0 - deep * 0.05, 0.0, 1.0) * clamp(1.15 - t * 0.05, 0.0, 1.0);
"
        )
    };
}

/// Light that waves gather into shafts below the surface.
pub const FS_BEAMS: &str = concat!(
    "varying vec2 vUv;
uniform sampler2D uDepth;
uniform sampler2D uVariation;
uniform vec4 uLens;
uniform vec2 uTexel;
uniform vec3 uRight;
uniform vec3 uUp;
uniform vec3 uForward;
uniform vec3 uEye;
uniform vec3 uSunDir;
uniform vec3 uGlow;
uniform vec3 uMist;
uniform float uTime;
void main() {
    vec3 ray = uForward + uRight * ((vUv.x - 0.5) * uLens.x) - uUp * ((vUv.y - 0.5) * uLens.y);
    float z = uLens.z / (uLens.w - texture2D(uDepth, vUv).r);
    float stride = min(z, uMist.z) * 0.1;
    float jitter = fract(sin(dot(floor(vUv / uTexel), vec2(12.9898, 78.233))) * 43758.5);
    // Water bends the light towards the ground.
    vec2 slope = uSunDir.xz * 0.75 / max(uSunDir.y, 0.35);
    float sum = 0.0;
    float t;
    float deep;
    float wave;
    vec2 place;
    vec3 spot;
",
    beam_tap!("0.0"), beam_tap!("1.0"), beam_tap!("2.0"), beam_tap!("3.0"), beam_tap!("4.0"),
    beam_tap!("5.0"), beam_tap!("6.0"), beam_tap!("7.0"), beam_tap!("8.0"), beam_tap!("9.0"),
    "    float toward = max(dot(normalize(ray), uSunDir), 0.0);
    // A net of light wanders over the ground.
    spot = uEye + ray * z;
    deep = max(uMist.y - spot.y, 0.0);
    place = spot.xz + slope * deep;
    wave = texture2D(uVariation, fract(place * 0.0625 + vec2(uTime * 4.0, uTime * 3.0))).r;
    wave = abs(wave - texture2D(uVariation, fract(place.yx * 0.09375 - vec2(uTime * 3.0, uTime * 5.0))).r);
    wave = clamp(1.0 - wave * 11.0, 0.0, 1.0);
    // It is drawn thin and faint where the light only grazes a wall.
    vec3 right = (ray + uRight * uTexel.x * uLens.x) * uLens.z / (uLens.w - texture2D(uDepth, vUv + vec2(uTexel.x, 0.0)).r) - ray * z;
    vec3 down = (ray - uUp * uTexel.y * uLens.y) * uLens.z / (uLens.w - texture2D(uDepth, vUv + vec2(0.0, uTexel.y)).r) - ray * z;
    vec3 out_of = cross(right, down);
    float faces = abs(dot(out_of, normalize(vec3(slope.x, 1.0, slope.y)))) / max(length(out_of), 0.0000001);
    wave *= clamp(faces * 1.6 - 0.5, 0.0, 1.0);
    float net = wave * wave * clamp(deep * 0.7, 0.0, 1.0) * clamp(1.1 - z * 0.045, 0.0, 1.0);
    // Where the eye looks along a beam it must not turn into a white cloud.
    float shine = sum * stride * uMist.x * (0.55 + toward);
    shine = shine * 0.75 / (1.0 + shine * 3.0);
    gl_FragColor = vec4(uGlow * (shine + net * 0.38), 0.0);
}
"
);

macro_rules! heat {
    ($name:literal) => {
        concat!(
            "    off = (vUv - ", $name, ".xy) / max(", $name, ".z, 0.0001) * vec2(uTexel.y / uTexel.x, 1.0);
    rise = clamp(1.0 - abs(off.x) * (1.0 + max(off.y, 0.0)), 0.0, 1.0) * clamp(1.4 - abs(off.y + 1.2) * 0.62, 0.0, 1.0);
    bend += rise * ", $name, ".z * clamp((behind - ", $name, ".w) * 4000.0, 0.0, 1.0);
"
        )
    };
}

/// How blurred something in the distance $z is, see focus.rs.
macro_rules! blurred {
    ($z:literal) => {
        concat!("max(clamp((", $z, " - uFar.x) * uFar.y, 0.0, 1.0) * uFar.z, clamp((", $z, " - uClose.x) * uClose.y, 0.0, 1.0) * uClose.z)")
    };
}

macro_rules! focus_tap {
    ($x:literal, $y:literal) => {
        concat!(
            "    tap = vUv + vec2(", $x, ", ", $y, ") * reach;
    z = uLens.z / (uLens.w - texture2D(uDepth, tap).r);
    weight = ", blurred!("z"), ";
    sum += vec4(min(texture2D(uScene, tap).rgb, vec3(12.0)), 1.0) * weight;
"
        )
    };
}

/// The scene as an eye sees it that looks at something else. Only what is
/// blurred itself spreads, so nothing close gets a glow around it.
pub const FS_FOCUS: &str = concat!(
    "varying vec2 vUv;
uniform sampler2D uScene;
uniform sampler2D uDepth;
uniform vec4 uLens;
uniform vec3 uFar;
uniform vec3 uClose;
uniform vec2 uReach;
void main() {
    float z = uLens.z / (uLens.w - texture2D(uDepth, vUv).r);
    float weight = ", blurred!("z"), ";
    // Something sharp gives its place to what is around it, the picture takes
    // the sharp one there.
    vec2 reach = uReach * (weight > 0.02 ? weight : 0.6);
    vec4 sum = vec4(texture2D(uScene, vUv).rgb, 1.0) * (weight + 0.0001);
    vec2 tap;
",
    focus_tap!("0.0", "0.35"),
    focus_tap!("-0.45", "-0.05"),
    focus_tap!("0.38", "-0.38"),
    focus_tap!("0.1", "0.7"),
    focus_tap!("-0.6", "0.45"),
    focus_tap!("-0.45", "-0.6"),
    focus_tap!("0.3", "-0.8"),
    focus_tap!("0.85", "-0.15"),
    focus_tap!("0.72", "0.6"),
    focus_tap!("-0.25", "0.96"),
    focus_tap!("-0.97", "0.1"),
    focus_tap!("-0.05", "-0.62"),
    "    gl_FragColor = vec4(sum.rgb / sum.a, 1.0);
}
"
);

/// Bring everything together and fit it into the range of the screen.
pub const FS_PICTURE: &str = concat!(
    "varying vec2 vUv;
uniform sampler2D uScene;
uniform sampler2D uOcclusion;
uniform sampler2D uBloom;
uniform sampler2D uWide;
uniform sampler2D uRays;
uniform vec2 uTexel;
uniform vec3 uRayColor;
uniform float uExposure;
uniform sampler2D uAir;
uniform sampler2D uDepth;
uniform vec4 uHeat0;
uniform vec4 uHeat1;
uniform vec4 uHeat2;
uniform vec4 uHeat3;
uniform float uClock;
uniform float uSway;
uniform float uHazy;
uniform vec2 uSenses;
uniform sampler2D uSoft;
uniform vec2 uLens;
uniform vec3 uFar;
uniform vec3 uClose;
uniform float uBlur;
void main() {
    float behind = texture2D(uDepth, vUv).r;
    float bend = 0.0;
    float rise;
    vec2 off;
",
    heat!("uHeat0"), heat!("uHeat1"), heat!("uHeat2"), heat!("uHeat3"),
    "    vec2 swing = vec2(sin(vUv.y * 95.0 + uClock * 9.0) + sin(vUv.y * 173.0 + vUv.x * 60.0 + uClock * 14.0), 0.5 * sin(vUv.x * 120.0 + vUv.y * 80.0 + uClock * 11.0));
    vec2 look = vUv + swing * min(bend, 0.25) * 0.022;
    look += vec2(sin(vUv.y * 13.0 + uClock * 1.0), sin(vUv.x * 11.0 + uClock * 2.0)) * uSway;
    // From a corner between points, so each tap is the mean of four of them.
    vec2 crossing = floor(vUv / uTexel + 0.5) * uTexel;
    float open = texture2D(uOcclusion, crossing + vec2(-1.0, -1.0) * uTexel).r;
    open += texture2D(uOcclusion, crossing + vec2(1.0, -1.0) * uTexel).r;
    open += texture2D(uOcclusion, crossing + vec2(1.0, 1.0) * uTexel).r;
    open += texture2D(uOcclusion, crossing + vec2(-1.0, 1.0) * uTexel).r;
    float distance = uLens.x / (uLens.y - behind);
    float soft = clamp(", blurred!("distance"), " * uBlur, 0.0, 1.0);
    vec3 color = mix(texture2D(uScene, look).rgb, texture2D(uSoft, look).rgb, soft) * open * 0.25;
    // Sixteen neighbours hide the pattern of the samples.
    vec4 air = texture2D(uAir, look + vec2(-1.0, -1.0) * uTexel) + texture2D(uAir, look + vec2(1.0, -1.0) * uTexel);
    air += texture2D(uAir, look + vec2(-1.0, 1.0) * uTexel) + texture2D(uAir, look + vec2(1.0, 1.0) * uTexel);
    air = air * 0.25;
    color = color * (1.0 - air.a * uHazy) + air.rgb * uHazy;
    color += texture2D(uBloom, vUv).rgb * 0.35 + texture2D(uWide, vUv).rgb * 0.45;
    color += uRayColor * texture2D(uRays, vUv).r;
    color = color * uExposure;
    // Filmic curve by Narkowicz, a fit of the ACES reference.
    color = clamp(color * (color * 2.51 + 0.03) / (color * (color * 2.43 + 0.59) + 0.14), 0.0, 1.0);
    color = sqrt(color);
    float grey = dot(color, vec3(0.299, 0.587, 0.114));
    color = mix(vec3(grey), color, 1.08);
    vec2 edge = vUv - 0.5;
    color = color * (1.0 - dot(edge, edge) * 0.32);
    // Who runs out of air sees less and less, with the beat of the heart.
    float fade = uSenses.y * clamp(dot(edge, edge) * 3.2 + uSenses.y * 0.35 + 0.12 * sin(uClock * 7.0), 0.0, 0.92);
    color = mix(color, vec3(grey * 0.12), fade);
    // The rubber of a mask around the view.
    vec2 rim = edge * vec2(1.92, 1.98);
    rim = rim * rim * rim * rim;
    float rubber = clamp((rim.x + rim.y - 0.80) * 9.0, 0.0, 1.0) * uSenses.x;
    color = mix(color, vec3(0.012, 0.016, 0.018), rubber);
    gl_FragColor = vec4(color, dot(color, vec3(0.299, 0.587, 0.114)));
}
"
);

macro_rules! gather_tap {
    ($way:literal) => {
        concat!(
            "    spot = vUv + uTexel * ", $way, ";
    far = texture2D(uDepth, spot).r;
    motion = texture2D(uMotion, spot);
    alive = max(alive, (1.0 - texture2D(uMoves, spot).a) * (1.0 - motion.a));
    if (far < raw) {
        raw = far;
        way = motion;
    }
"
        )
    };
}

/// Mix the picture with the ones before, each taken a part of a point aside.
/// What was hidden is cut to the colours around it.
pub const FS_GATHER: &str = concat!("varying vec2 vUv;
uniform sampler2D uScene;
uniform sampler2D uBefore;
uniform sampler2D uDepth;
uniform vec2 uTexel;
uniform vec4 uLens;
uniform vec3 uRight;
uniform vec3 uUp;
uniform vec3 uForward;
uniform vec3 uWay;
uniform vec3 uOldRight;
uniform vec3 uOldUp;
uniform vec3 uOldForward;
uniform float uFresh;
uniform sampler2D uMoves;
uniform sampler2D uMotion;
uniform vec2 uAside;
void main() {
    vec2 dx = vec2(uTexel.x, 0.0);
    vec2 dy = vec2(0.0, uTexel.y);
    vec4 middle = texture2D(uScene, vUv);
    vec4 a = texture2D(uScene, vUv - dx);
    vec4 b = texture2D(uScene, vUv + dx);
    vec4 c = texture2D(uScene, vUv - dy);
    vec4 d = texture2D(uScene, vUv + dy);
    vec4 low = min(middle, min(min(a, b), min(c, d)));
    vec4 high = max(middle, max(max(a, b), max(c, d)));
    // Edges move with what is in front.
    float raw = 2.0;
    float alive = 0.0;
    vec4 way = vec4(0.0);
    vec2 spot = vUv;
    float far = 1.0;
    vec4 motion = vec4(0.0);
", gather_tap!("vec2(0.0, 0.0)"), gather_tap!("vec2(-1.0, -1.0)"), gather_tap!("vec2(1.0, 1.0)"), gather_tap!("vec2(1.0, -1.0)"), gather_tap!("vec2(-1.0, 1.0)"),
"    float z = uLens.z / (uLens.w - raw);
    vec3 place = (uForward + uRight * ((vUv.x - 0.5) * uLens.x) - uUp * ((vUv.y - 0.5) * uLens.y)) * z + uWay;
    float deep = max(dot(place, uOldForward), 0.01);
    vec2 was = vec2(0.5 + dot(place, uOldRight) / (deep * uLens.x), 0.5 - dot(place, uOldUp) / (deep * uLens.y));
    was = way.a > 0.5 ? vUv + way.xy : was;
    // A smooth curve through four by four points keeps the old picture sharp,
    // the corners add nearly nothing.
    vec2 at = was / uTexel;
    vec2 cell = floor(at - 0.5) + 0.5;
    vec2 f = at - cell;
    vec2 w0 = f * (f * (1.0 - 0.5 * f) - 0.5);
    vec2 w1 = f * f * (1.5 * f - 2.5) + 1.0;
    vec2 w2 = f * (f * (2.0 - 1.5 * f) + 0.5);
    vec2 w3 = f * f * (0.5 * f - 0.5);
    vec2 w12 = w1 + w2;
    vec2 t0 = (cell - 1.0) * uTexel;
    vec2 t3 = (cell + 2.0) * uTexel;
    vec2 t12 = (cell + w2 / w12) * uTexel;
    vec4 sum = texture2D(uBefore, t12) * (w12.x * w12.y);
    sum += texture2D(uBefore, vec2(t12.x, t0.y)) * (w12.x * w0.y);
    sum += texture2D(uBefore, vec2(t0.x, t12.y)) * (w0.x * w12.y);
    sum += texture2D(uBefore, vec2(t3.x, t12.y)) * (w3.x * w12.y);
    sum += texture2D(uBefore, vec2(t12.x, t3.y)) * (w12.x * w3.y);
    sum = sum / (w12.x * w12.y + w12.x * w0.y + w0.x * w12.y + w3.x * w12.y + w12.x * w3.y);
    vec4 old = clamp(sum, low, high);
    vec2 rim = abs(was - 0.5);
    float part = max(rim.x, rim.y) > 0.5 ? 1.0 : 0.1;
    // A few things have no place in the last picture. They have only this one,
    // read where it would be if the camera had not gone aside.
    float moves = clamp(alive * 3.0, 0.0, 1.0);
    middle = mix(middle, texture2D(uScene, vUv + uAside), moves);
    gl_FragColor = mix(old, middle, max(max(part, moves), uFresh));
}
");

/// What the graphics card has to know to make a picture larger: where each
/// point was in the last one, in points to the right and down, how near it
/// is, and whether it moves on its own.
pub const FS_MOVES: &str = "varying vec2 vUv;
uniform sampler2D uDepth;
uniform sampler2D uMoves;
uniform sampler2D uMotion;
uniform vec2 uTexel;
uniform vec4 uLens;
uniform vec3 uRight;
uniform vec3 uUp;
uniform vec3 uForward;
uniform vec3 uWay;
uniform vec3 uOldRight;
uniform vec3 uOldUp;
uniform vec3 uOldForward;
uniform float uNear;
void main() {
    float z = uLens.z / (uLens.w - texture2D(uDepth, vUv).r);
    vec3 place = (uForward + uRight * ((vUv.x - 0.5) * uLens.x) - uUp * ((vUv.y - 0.5) * uLens.y)) * z + uWay;
    float deep = max(dot(place, uOldForward), 0.01);
    vec2 was = vec2(0.5 + dot(place, uOldRight) / (deep * uLens.x), 0.5 - dot(place, uOldUp) / (deep * uLens.y));
    vec4 motion = texture2D(uMotion, vUv);
    was = motion.a > 0.5 ? vUv + motion.xy : was;
    float alive = clamp((1.0 - texture2D(uMoves, vUv).a) * (1.0 - motion.a) * 3.0, 0.0, 1.0);
    gl_FragColor = vec4((was - vUv) / uTexel, clamp(uNear / z, 0.0, 1.0), alive);
}
";

/// The finished picture, sharpened as much as mixing has softened it.
pub const FS_SHARP: &str = "varying vec2 vUv;
uniform sampler2D uScene;
uniform vec2 uTexel;
uniform float uSharp;
void main() {
    vec3 middle = texture2D(uScene, vUv).rgb;
    vec3 a = texture2D(uScene, vUv - vec2(uTexel.x, 0.0)).rgb;
    vec3 b = texture2D(uScene, vUv + vec2(uTexel.x, 0.0)).rgb;
    vec3 c = texture2D(uScene, vUv - vec2(0.0, uTexel.y)).rgb;
    vec3 d = texture2D(uScene, vUv + vec2(0.0, uTexel.y)).rgb;
    vec3 color = middle + (middle - (a + b + c + d) * 0.25) * uSharp;
    color = clamp(color, min(middle, min(min(a, b), min(c, d))), max(middle, max(max(a, b), max(c, d))));
    gl_FragColor = vec4(color, 1.0);
}
";

/// Smooth jagged edges along their direction. Alpha carries the brightness.
pub const FS_SMOOTH: &str = "varying vec2 vUv;
uniform sampler2D uScene;
uniform vec2 uTexel;
void main() {
    vec4 middle = texture2D(uScene, vUv);
    float nw = texture2D(uScene, vUv + vec2(-1.0, -1.0) * uTexel).a;
    float ne = texture2D(uScene, vUv + vec2(1.0, -1.0) * uTexel).a;
    float sw = texture2D(uScene, vUv + vec2(-1.0, 1.0) * uTexel).a;
    float se = texture2D(uScene, vUv + vec2(1.0, 1.0) * uTexel).a;
    float low = min(middle.a, min(min(nw, ne), min(sw, se)));
    float high = max(middle.a, max(max(nw, ne), max(sw, se)));
    vec3 color = middle.rgb;
    if (high - low > max(0.05, high * 0.11)) {
        vec2 dir = vec2(sw + se - nw - ne, nw + sw - ne - se);
        float weak = max((nw + ne + sw + se) * 0.03125, 0.0078125);
        float scale = 1.0 / (min(abs(dir.x), abs(dir.y)) + weak);
        dir = clamp(dir * scale, -8.0, 8.0) * uTexel;
        vec4 inner = (texture2D(uScene, vUv - dir * 0.1666667) + texture2D(uScene, vUv + dir * 0.1666667)) * 0.5;
        vec4 outer = inner * 0.5 + (texture2D(uScene, vUv - dir * 0.5) + texture2D(uScene, vUv + dir * 0.5)) * 0.25;
        color = outer.a < low || outer.a > high ? inner.rgb : outer.rgb;
    }
    gl_FragColor = vec4(color, 1.0);
}
";

/// Over the finished water, see `shore.rs`. The attributes in the order of
/// the block pass, the position computed exactly as in the water pass.
#[path = "swell.rs"]
mod swell;
use swell::swell;

pub const VS_SHORE: &str = concat!("attribute vec3 aPosition;
attribute vec2 aTexCoord;
attribute float aLight;
uniform mat4 uMVP;
uniform float uRise;
uniform vec3 uEye;
uniform vec4 uSwell;
uniform float uSwellEnd;
varying vec3 vWorld;
varying float vShore;
varying vec2 vCrest;
void main() {
    vec3 place = vec3(aPosition.x, aPosition.y + uRise * (1.0 - clamp(aTexCoord.y, 0.0, 1.0)), aPosition.z);
", swell!(), "    gl_Position = uMVP * vec4(place.x, place.y + swell, place.z, 1.0);
    vWorld = vec3(place.x, place.y + swell, place.z);
    // Height on the wave and how rough the sea is.
    vCrest = vec2(swell + tilt.x * 0.35, uSwell.w * open);
    // High water takes the foam along to where it meets the ground. Corners
    // with land beside them know its height above the usual level: 1 and more
    // on the river, -1 and less on the land, see mesh::flood. 0 is open water.
    float over = clamp((uRise - 0.05) * 20.0, 0.0, 1.0);
    float ground = floor(aPosition.y + 0.5) + abs(aTexCoord.x) - 1.0;
    // Only the last bit is foam, however thin the water still is. Otherwise
    // whole blocks would be white while it begins to rise.
    float line = 1.0 - (place.y - ground) * clamp(1.4 / max(uRise, 0.05), 5.0, 28.0);
    // Not below 0: foam has to thin out across a block, not end at its edge.
    // The line goes down with a low level, as in VS_WATER.
    float moved = min(uRise, 0.0) * (1.0 - clamp(aTexCoord.y, 0.0, 1.0));
    float own = aLight + moved * 2.7;
    if (moved < 0.0 && aLight >= 0.0) own = min(aLight, (max(aLight * 8.0 - 0.3, 0.0) + moved) * 2.7);
    vShore = mix(own < 0.0 && aTexCoord.y < 1.5 ? clamp(own * -1.25, 0.0, 1.5) : clamp(aTexCoord.x, 0.0, 1.0), max(line, 0.0), over);
}
");

pub const VS_ICE: &str = concat!("attribute vec3 aPosition;
attribute vec2 aTexCoord;
attribute float aLight;
attribute vec3 aNormal;
uniform mat4 uMVP;
uniform float uRise;
uniform vec3 uEye;
uniform vec4 uSwell;
uniform float uSwellEnd;
varying vec3 vWorld;
varying float vDeep;
varying float vFlat;
void main() {
    vec3 place = vec3(aPosition.x, aPosition.y + uRise * (1.0 - clamp(aTexCoord.y, 0.0, 1.0)), aPosition.z);
", swell!(), "    gl_Position = uMVP * vec4(place.x, place.y + swell, place.z, 1.0);
    vWorld = place;
    vDeep = aLight;
    // Not on the sides of falls, not where high water runs over land.
    vFlat = clamp(aNormal.y, 0.0, 1.0) * (1.0 - clamp(aTexCoord.y, 0.0, 1.0));
}
");

pub const FS_ICE: &str = "varying vec3 vWorld;
varying float vDeep;
varying float vFlat;
uniform sampler2D uVariation;
uniform sampler2D uHoles;
uniform vec3 uEye;
uniform vec3 uLight;
uniform vec3 uSky;
uniform vec3 uSun;
uniform vec2 uFog;
uniform vec3 uGround;
uniform vec4 uMap;
uniform float uRise;
void main() {
    vec3 eye = vWorld - uEye;
    float distance = length(eye);
    float wide = texture2D(uVariation, fract(vWorld.xz * 0.021)).r;
    float fine = texture2D(uVariation, fract(vWorld.zx * 0.13 + wide * 0.35)).r;
    float grain = texture2D(uVariation, fract(vWorld.xz * 0.71)).r;
    float cm = uGround.x - max(vDeep, 0.0) * uGround.z + (wide - 0.45) * 2.5 + (fine - 0.45) * 1.6;
    // Holes and cracks are only known around the eye.
    vec3 known = texture2D(uHoles, fract(vWorld.xz * uMap.x)).rgb;
    float near = clamp(uMap.y - max(abs(eye.x), abs(eye.z)), 0.0, 1.0);
    float torn = mix(1.0, known.r, near) + (grain - 0.45) * 0.22;
    float broken = known.g * near;
    cm = min(cm, torn > 0.93 ? 90.0 : torn * uMap.z);
    // High water shows the edge that the bank hides else, there it frays out.
    float edge = mix((vDeep + 0.86) * 9.0, (vDeep + 0.72 + (fine - 0.45) * 0.9 + (wide - 0.45) * 0.5) * 3.5, clamp(uRise * 5.0, 0.0, 1.0));
    float cover = clamp(cm * 0.9, 0.0, 1.0) * vFlat * clamp(edge, 0.0, 1.0);
    float thick = clamp(cm * 0.07, 0.0, 1.0);
    // Long cracks run through thick ice, bubbles hang in it.
    float far = clamp(1.0 - distance * 0.018, 0.0, 1.0);
    float seam = clamp(1.0 - abs(wide - 0.47) * 85.0, 0.0, 1.0) * clamp(1.4 - abs(fine - 0.5) * 3.0, 0.0, 1.0);
    seam = max(seam, clamp(1.0 - abs(fine - 0.44) * 30.0, 0.0, 1.0) * 0.45) * clamp(thick * 2.0 - 0.3, 0.0, 1.0) * far;
    float star = clamp(1.0 - abs(grain - 0.46) * 14.0, 0.0, 1.0) + clamp(1.0 - abs(fine - 0.5) * 22.0, 0.0, 1.0);
    float white = clamp(max(seam, clamp(star * broken * 1.6, 0.0, 1.0)), 0.0, 1.0);
    vec3 body = mix(vec3(0.020, 0.062, 0.075), vec3(0.30, 0.43, 0.49), thick * (0.45 + 0.75 * fine));
    body = mix(body, vec3(0.72, 0.80, 0.84), white);
    // The wind leaves the snow in drifts, thin ice is swept bare.
    float snow = clamp((uGround.y * 1.25 - wide * 1.1 - fine * 0.35 + 0.12) * 5.0, 0.0, 1.0) * clamp(thick * 3.0 - 0.7, 0.0, 1.0);
    body = mix(body, vec3(0.78, 0.82, 0.88), snow);
    vec3 n = normalize(vec3((fine - 0.45) * 0.09, 1.0, (grain - 0.45) * 0.05 * far));
    vec3 to = eye / max(distance, 0.001);
    float grazing = 1.0 - abs(dot(to, n));
    float mirrors = (0.04 + 0.62 * grazing * grazing * grazing * grazing) * (1.0 - snow * 0.92) * (1.0 - white * 0.6);
    float glint = pow(max(dot(reflect(to, n), uSun), 0.001), 220.0) * (1.0 - snow);
    vec3 color = body * uLight * (1.0 - mirrors) + uSky * mirrors + uLight * glint * 2.2;
    float alpha = max(mix(0.42, 0.95, clamp(thick * 1.8, 0.0, 1.0)), max(white * 0.85, snow)) * cover;
    float haze = 1.0 - pow(0.36788, distance * distance * uFog.x);
    haze = max(haze, clamp((distance - uFog.y * 0.8) / (uFog.y * 0.2), 0.0, 1.0));
    // Without the light of a graphics card colours are finished here.
    color = mix(color, sqrt(max(color, vec3(0.0001))), uMap.w);
    gl_FragColor = vec4(color, clamp(alpha * (1.0 - haze), 0.0, 1.0));
}
";

macro_rules! mirrored_lamp {
    ($name:literal) => {
        concat!(
            "    beam = ", $name, ".xyz - vWorld;
    far = dot(beam, beam);
    beam = beam * inversesqrt(far + 0.01);
    shine += ", $name, ".w * pow(max(dot(ray, beam), 0.001), 90.0) * clamp(1.0 - far * 0.0016, 0.0, 1.0);
    warm += ", $name, ".w * max(beam.y, 0.0) * clamp(1.0 - far * 0.0045, 0.0, 1.0) / (0.6 + far * 0.32);
"
        )
    };
}

pub const FS_SHORE: &str = concat!(
    "varying vec3 vWorld;
varying float vShore;
varying vec2 vCrest;
uniform sampler2D uVariation;
uniform sampler2D uFlood;
uniform vec3 uFloodFrom;
uniform vec3 uEye;
uniform vec3 uLight;
uniform vec2 uFog;
uniform float uTime;
uniform vec4 uLamp0;
uniform vec4 uLamp1;
uniform vec4 uLamp2;
uniform vec4 uLamp3;
void main() {
    vec3 eye = vWorld - uEye;
    float distance = length(eye);
    float a = sin(vWorld.x * 2.2 + vWorld.z * 1.4 + uTime * 11.0);
    float b = cos(vWorld.z * 3.3 - vWorld.x * 1.2 - uTime * 15.0);
    float c = cos(vWorld.x * 5.6 + vWorld.z * 4.8 + uTime * 23.0);
    vec3 n = normalize(vec3(0.058 * a + 0.03 * c, 1.0, 0.046 * b - 0.03 * c));
    vec3 ray = reflect(eye / max(distance, 0.001), n);
    // Waves run ashore, their edge is torn.
    float torn = texture2D(uVariation, fract(vWorld.xz * 0.19 + vec2(a, b) * 0.012)).r;
    float bubbles = texture2D(uVariation, fract(vWorld.zx * 0.83 + uTime * 0.25)).r;
    float beach = vShore + (torn - 0.45) * 0.55 + 0.10 * sin(uTime * 9.0 + torn * 7.0);
    float fine = texture2D(uVariation, fract(vWorld.xz * 3.1 - uTime * 0.31831)).r;
    float lace = clamp((bubbles * 0.45 + fine * 0.55 - 0.4) * 5.0, 0.0, 1.0);
    // A narrow rim at the land, and the last wave that rolls towards it.
    float line = clamp((beach - 0.86) * 6.0, 0.0, 1.0);
    float roll = fract(uTime * 1.4323945 + torn * 0.7);
    float wave = clamp(1.0 - abs(vShore + (torn - 0.45) * 0.4 - 0.15 - roll * 0.8) * 11.0, 0.0, 1.0) * roll * (1.0 - roll) * 3.0;
    float foam = max(line * (0.3 + 0.6 * lace), wave * lace) * clamp(vShore * 8.0, 0.0, 1.0);
    // The line is at 1, behind it lies land, which may be level with it.
    foam *= clamp((1.3 - vShore) * 5.0, 0.0, 1.0);
    // In a strong wind the crests break and leave streaks behind.
    float broken = texture2D(uVariation, fract(vWorld.xz * vec2(0.031, 0.083) + vec2(uTime * 0.12, 0.0))).r;
    float cap = clamp((vCrest.x - 0.16 + (broken - 0.45) * 0.9 + (bubbles - 0.45) * 0.45) * 3.2, 0.0, 1.0);
    // Far away many of them share a point, and only their mean is left.
    cap = mix(cap, 0.22, clamp(distance * 0.016 - 0.5, 0.0, 1.0));
    foam = max(foam, cap * clamp(vCrest.y * 2.5 - 1.0, 0.0, 1.0) * (0.35 + 0.8 * mix(bubbles, 0.45, clamp(distance * 0.025 - 0.4, 0.0, 1.0))));
    vec3 beam;
    float far;
    float warm = 0.0;
    float shine = 0.0;
",
    mirrored_lamp!("uLamp0"), mirrored_lamp!("uLamp1"), mirrored_lamp!("uLamp2"), mirrored_lamp!("uLamp3"),
    "    vec3 spot = vWorld + vec3(0.0, 0.5, 0.0);
", flood!(), "    shine *= clamp(nearness * 4.0, 0.0, 1.0) * inside;
    float haze = 1.0 - pow(0.36788, distance * distance * uFog.x);
    haze = max(haze, clamp((distance - uFog.y * 0.8) / (uFog.y * 0.2), 0.0, 1.0));
    foam = clamp(foam, 0.0, 0.85) * (1.0 - haze);
    float glow = clamp(shine * 0.9 + warm * 0.22, 0.0, 0.9) * (1.0 - haze);
    float alpha = clamp(foam + glow, 0.0, 1.0);
    vec3 flame = vec3(1.0, 0.46, 0.15);
    vec3 color = (uLight + flame * warm * 1.5) * 0.8 * foam + flame * (shine * 2.4 + warm * 0.35) * (1.0 - haze);
    gl_FragColor = vec4(color / max(alpha, 0.01), alpha);
}
"
);
