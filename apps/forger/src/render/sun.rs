//! Sun and sky for a time of day and a kind of weather: direction, colours and
//! brightness. Only numbers, no OpenGL calls.

use libgl_client as gl;
use crate::clock::day_phase;
use crate::weather::Weather;

pub(super) const SUN_VISIBLE_SIZE: f32 = 0.9985;

pub(super) const SUN_HIDDEN_SIZE: f32 = 2.0;

pub(super) struct SunState {
    pub(super) dir: [f32; 3],
    pub(super) elevation: f32,
    pub(super) color: [f32; 3],
    pub(super) brightness: f32,
    pub(super) sky_top: [f32; 3],
    pub(super) sky_horizon: [f32; 3],
    pub(super) sky_bottom: [f32; 3],
    pub(super) visible_size: f32,
    pub(super) visible_opacity: f32,
    /// Density of the sky from which on it counts as a cloud.
    pub(super) veil: f32,
    /// Direct light that comes through the clouds.
    pub(super) direct: f32,
    /// Where a storm front comes from, where it begins and ends.
    pub(super) front: [f32; 4],
    pub(super) front_color: [f32; 3],
}

pub struct SunDebugInfo {
    pub day_progress: f32,
    pub hour: u32,
    pub minute: u32,
    pub elevation_deg: f32,
    pub dir: [f32; 3],
}

/// Linearly interpolate two RGB colors.
pub(super) fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

pub(super) fn lerp1(a: f32, b: f32, t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    a + (b - a) * t
}

pub(super) fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    if edge0 == edge1 {
        return if x < edge0 { 0.0 } else { 1.0 };
    }
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub(super) fn compute_sun_state(day_progress: f32) -> SunState {
    // Follow a clean 180 degree arc in the vertical Y/Z plane:
    // 0.0 = sunrise at the forward horizon, 0.25 = noon overhead,
    // 0.5 = sunset at the rear horizon, 0.75 = midnight below the world.
    let sun_angle = day_progress * 2.0 * gl::PI;
    let elevation = gl::sin(sun_angle);
    let sun_x = 0.0;
    let sun_y = elevation;
    let sun_z = -gl::cos(sun_angle);
    let dir = [sun_x, sun_y, sun_z];
    let (sky_top, sky_horizon, sky_bottom, color, brightness) = compute_sky_colors(elevation);
    let sun_visibility = smoothstep(-0.16, 0.05, elevation);
    let visible_size = lerp1(0.9965, SUN_VISIBLE_SIZE, sun_visibility);
    SunState {
        dir,
        elevation,
        color,
        brightness,
        sky_top,
        sky_horizon,
        sky_bottom,
        visible_size,
        visible_opacity: sun_visibility,
        veil: 0.49,
        direct: 1.0,
        front: [1.0, 0.0, 9.0, 9.0],
        front_color: [0.0; 3],
    }
}

/// Where thick fog begins to hide things, and where nothing is left.
pub(super) const MIST: [f32; 2] = [5.0, 74.0];

/// How far one sees under water, in blocks.
pub(super) const DIM: f32 = 26.0;

/// Light below the surface: water swallows red first, and what is far away
/// ends in green and blue instead of the sky.
pub(super) fn dive(sun: &mut SunState) {
    let day = 0.12 + 0.88 * sun.brightness;
    sun.sky_horizon = [0.09 * day, 0.33 * day, 0.39 * day];
    sun.sky_top = [0.30 * day, 0.62 * day, 0.66 * day];
    sun.sky_bottom = [0.03 * day, 0.16 * day, 0.21 * day];
    sun.color = [sun.color[0] * 0.55, sun.color[1] * 0.85, sun.color[2] * 0.95];
    sun.visible_opacity = 0.0;
}

/// In thick fog the whole sky has the colour of the air, a sallow grey.
pub(super) fn shroud(sun: &mut SunState, mist: f32) {
    let k = smoothstep(0.1, 0.8, mist);
    let air = [0.90, 0.90, 0.80];
    for (c, tone) in sun.sky_horizon.iter_mut().zip(air) {
        *c *= 1.0 - (1.0 - tone) * k;
    }
    sun.sky_top = lerp3(sun.sky_top, sun.sky_horizon, k);
    sun.sky_bottom = lerp3(sun.sky_bottom, sun.sky_horizon, k);
    sun.visible_opacity *= 1.0 - k;
    sun.direct *= 1.0 - 0.7 * k;
}

/// Clouds take colour and light from the day, lightning gives some back.
pub(super) fn overcast(sun: &mut SunState, weather: &Weather) {
    let cloud = weather.cloud.clamp(0.0, 1.0);
    let shut = smoothstep(0.3, 0.95, cloud);
    sun.veil = 0.53 - 0.36 * cloud;
    let (hidden, gloom) = (weather.hides(sun.dir), weather.gloom());
    let ([x, z], [lead, trail]) = (weather.from, weather.edges());
    sun.front = [x, z, lead, trail];
    sun.direct = (1.0 - 0.9 * shut) * (1.0 - 0.94 * hidden);
    sun.visible_opacity *= (1.0 - shut) * (1.0 - hidden);
    let flash = [weather.flash * 0.45, weather.flash * 0.47, weather.flash * 0.55];
    for (color, dark) in [(&mut sun.sky_top, 0.56), (&mut sun.sky_horizon, 0.70), (&mut sun.sky_bottom, 0.62)] {
        let grey = color[0] * 0.3 + color[1] * 0.55 + color[2] * 0.15;
        let dull = [grey * 0.94, grey, grey * 1.06].map(|v| v * (dark + (1.0 - weather.fall) * 0.2));
        *color = lerp3(*color, dull, shut * 0.92).map(|v| v * (1.0 - 0.36 * gloom));
        for (c, f) in color.iter_mut().zip(flash) {
            *c = (*c + f * (1.0 - *c * 0.5)).min(1.2);
        }
    }
    sun.color = lerp3(sun.color, sun.sky_horizon, shut * 0.8);
    // From afar much darker than the open sky, overhead about like it.
    let grey = sun.sky_horizon[0] * 0.3 + sun.sky_horizon[1] * 0.55 + sun.sky_horizon[2] * 0.15;
    let k = 0.50 + 0.30 * gloom;
    sun.front_color = [grey * 0.88 * k, grey * 0.97 * k, grey * 1.14 * k];
    // Below it all air is as dark as the clouds, also what water mirrors.
    sun.sky_horizon = lerp3(sun.sky_horizon, sun.front_color, gloom);
    sun.brightness = (sun.brightness * (1.0 - 0.3 * shut) * (1.0 - 0.30 * gloom) + weather.flash * 0.3).min(1.0);
}

pub fn compute_sun_debug(now_ms: u32) -> SunDebugInfo {
    let day_progress = day_phase(now_ms);
    let sun = compute_sun_state(day_progress);

    // Map the cycle to a civil clock where sunrise starts at 06:00.
    let clock_hours = (day_progress * 24.0 + 6.0) % 24.0;
    let total_minutes = (clock_hours * 60.0) as u32;
    let hour = (total_minutes / 60) % 24;
    let minute = total_minutes % 60;
    let sun_angle_deg = day_progress * 360.0;
    let elevation_deg = if sun_angle_deg <= 90.0 {
        sun_angle_deg
    } else if sun_angle_deg <= 270.0 {
        180.0 - sun_angle_deg
    } else {
        sun_angle_deg - 360.0
    };

    SunDebugInfo {
        day_progress,
        hour,
        minute,
        elevation_deg,
        dir: sun.dir,
    }
}

/// Compute sky colors, sun color, and block brightness from sun elevation (-1..1).
pub(super) fn compute_sky_colors(sun_elev: f32) -> ([f32; 3], [f32; 3], [f32; 3], [f32; 3], f32) {
    // Sky palettes for different times of day
    //                 top              horizon          bottom (ground haze)
    let day_top = [0.16, 0.48, 0.82];
    let day_horiz = [0.77, 0.89, 0.96];
    let day_bottom = [0.48, 0.72, 0.82];

    let sunset_top = [0.28, 0.31, 0.59];
    let sunset_horiz = [1.0, 0.60, 0.36];
    let sunset_bottom = [0.58, 0.33, 0.29];

    let night_top = [0.01, 0.01, 0.05];
    let night_horiz = [0.02, 0.02, 0.08];
    let night_bottom = [0.01, 0.01, 0.03];

    let sun_color_day = [1.0, 0.95, 0.8];
    let sun_color_sunset = [1.0, 0.5, 0.1];
    let twilight = smoothstep(-0.28, 0.12, sun_elev);
    let daylight = smoothstep(-0.02, 0.35, sun_elev);
    let zenith = smoothstep(0.18, 0.92, sun_elev.max(0.0));

    let mut top = lerp3(night_top, sunset_top, twilight);
    let mut horiz = lerp3(night_horiz, sunset_horiz, twilight);
    let mut bottom = lerp3(night_bottom, sunset_bottom, twilight);
    top = lerp3(top, day_top, daylight);
    horiz = lerp3(horiz, day_horiz, daylight);
    bottom = lerp3(bottom, day_bottom, daylight);

    let mut sun_col = lerp3([0.3, 0.1, 0.05], sun_color_sunset, twilight);
    sun_col = lerp3(sun_col, sun_color_day, daylight);

    let brightness = (0.10 + 0.22 * twilight + 0.40 * daylight + 0.28 * zenith).clamp(0.10, 1.0);
    (top, horiz, bottom, sun_col, brightness)
}
