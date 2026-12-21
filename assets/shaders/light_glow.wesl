// Soft light cones and halos in the fog (src/atmosphere/glows.rs).
//
// Drawn on the back faces of a sphere around the light. Each pixel integrates the light that
// the haze scatters towards the camera along its view ray inside that sphere: the light's
// intensity over the squared distance (with a soft core), its cone and range falloff, a little
// drifting noise and the distance fog in front. The samples are spread equiangularly as seen
// from the light, so most of them land where the light is strong and the result stays smooth.
// The output is added to the scene (premultiplied blending with alpha 0).

import bevy_pbr::render::forward_io::VertexOutput;
import bevy_pbr::render::mesh_view_bindings::{view, globals};
import bevy_pbr::render::view_transformations::{frag_coord_to_ndc, position_ndc_to_world};
import bevy_pbr::render::utils::interleaved_gradient_noise;
@if(DEPTH_PREPASS)
import bevy_pbr::prepass::utils::prepass_depth;

struct Glow {
    // rgb: light colour x intensity (cd) x scattering / 4 pi x strengths, w: core size (m).
    color: vec4<f32>,
    // xyz: light position, w: range (m).
    light: vec4<f32>,
    // xyz: spot direction, w: 1 for spot lights, 0 for point lights.
    direction: vec4<f32>,
    // x: spot scale, y: spot offset, z: noise strength, w: samples per pixel.
    params: vec4<f32>,
    // xyz: centre of the sphere the glow is drawn in, w: its radius.
    bounds: vec4<f32>,
    // x: distance fog density, y: 1 for the squared fog curve, 0 for exponential.
    fog: vec4<f32>,
};
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> glow: Glow;

// Size of the noise blobs (1/m) and how fast they drift (m/s).
const NOISE_SCALE: f32 = 0.6;
const NOISE_DRIFT: vec3<f32> = vec3<f32>(0.25, 0.05, 0.15);

fn hash3(p: vec3<f32>) -> f32 {
    var q = fract(p * 0.1031);
    q += dot(q, q.zyx + 31.32);
    return fract((q.x + q.y) * q.z);
}

fn value_noise3(p: vec3<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let x00 = mix(hash3(i), hash3(i + vec3(1.0, 0.0, 0.0)), u.x);
    let x10 = mix(hash3(i + vec3(0.0, 1.0, 0.0)), hash3(i + vec3(1.0, 1.0, 0.0)), u.x);
    let x01 = mix(hash3(i + vec3(0.0, 0.0, 1.0)), hash3(i + vec3(1.0, 0.0, 1.0)), u.x);
    let x11 = mix(hash3(i + vec3(0.0, 1.0, 1.0)), hash3(i + vec3(1.0, 1.0, 1.0)), u.x);
    return mix(mix(x00, x10, u.y), mix(x01, x11, u.y), u.z);
}

// Share of the distance fog at `t` metres from the camera.
fn fog_amount(t: f32) -> f32 {
    let d = glow.fog.x * t;
    if (glow.fog.y > 0.5) {
        return 1.0 - exp(-d * d);
    }
    return 1.0 - exp(-d);
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let origin = view.world_position;
    let to_fragment = in.world_position.xyz - origin;
    let back = length(to_fragment);
    let ray = to_fragment / back;

    // The ray ends at the far side of the sphere or at the scene, whichever comes first.
    var end = back;
    @if(DEPTH_PREPASS) {
        let depth = prepass_depth(in.position, 0u);
        if (depth > 0.0) {
            let ndc = frag_coord_to_ndc(in.position);
            let scene = position_ndc_to_world(vec3(ndc.xy, depth));
            end = min(end, length(scene - origin));
        }
    }

    // Clip the ray to the exact sphere (the drawn one is a little larger).
    let oc = origin - glow.bounds.xyz;
    let b = dot(oc, ray);
    let c = dot(oc, oc) - glow.bounds.w * glow.bounds.w;
    let disc = b * b - c;
    if (disc <= 0.0) {
        return vec4(0.0);
    }
    let root = sqrt(disc);
    let start = max(-b - root, 0.0);
    let stop = min(-b + root, end);
    if (stop <= start) {
        return vec4(0.0);
    }

    // Equiangular sampling around the light: t = closest + s * tan(angle).
    let light_position = glow.light.xyz;
    let range = glow.light.w;
    let closest = dot(light_position - origin, ray);
    let offset = origin + ray * closest - light_position;
    let core = glow.color.w;
    let s = sqrt(dot(offset, offset) + core * core);
    let angle_start = atan((start - closest) / s);
    let angle_stop = atan((stop - closest) / s);

    let samples = u32(glow.params.w);
    let jitter = interleaved_gradient_noise(in.position.xy, 0u);
    let drift = NOISE_DRIFT * globals.time;
    var sum = 0.0;
    for (var i = 0u; i < samples; i += 1u) {
        let angle = mix(angle_start, angle_stop, (f32(i) + jitter) / f32(samples));
        let t = closest + s * tan(angle);
        let to_point = origin + ray * t - light_position;
        let d2 = dot(to_point, to_point);
        // Bevy's range falloff, so the glow ends where the light ends.
        let r = d2 / (range * range);
        let range_fade = saturate(1.0 - r * r);
        var weight = range_fade * range_fade;
        if (glow.direction.w > 0.5) {
            let cos_angle = dot(glow.direction.xyz, to_point * inverseSqrt(max(d2, 1e-6)));
            let spot = saturate(cos_angle * glow.params.x + glow.params.y);
            weight *= spot * spot;
        }
        if (glow.params.z > 0.0) {
            let n = value_noise3((origin + ray * t) * NOISE_SCALE + drift);
            weight *= 1.0 + glow.params.z * (2.0 * n - 1.0);
        }
        weight *= 1.0 - fog_amount(t);
        sum += weight;
    }
    // Integral of 1 / (core^2 + distance^2) along the ray, weighted by the samples' mean.
    let scattered = (angle_stop - angle_start) / s * sum / f32(samples);
    return vec4(glow.color.rgb * scattered * view.exposure, 0.0);
}
