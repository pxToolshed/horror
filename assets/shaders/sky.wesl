// Procedural pixel sky with an optional painted sky map over it (src/atmosphere/sky.rs).
//
// Drawn on a sphere around the camera at the far plane. Colours are on-screen linear values
// (no exposure, like the distance fog), so the horizon can match the fog exactly.
import bevy_pbr::render::mesh_view_bindings::view;

struct Sky {
    zenith: vec4<f32>,
    horizon: vec4<f32>,
    ground: vec4<f32>,
    // xyz: direction towards the sun or moon, w: cos of the disc radius.
    sun_direction: vec4<f32>,
    // rgb: disc colour, a: glow strength.
    sun_color: vec4<f32>,
    // rgb: cloud colour, a: coverage 0..1.
    cloud_color: vec4<f32>,
    // x: cloud scale, y/z: accumulated wind offset, w: unused.
    cloud: vec4<f32>,
    // x: star density 0..1, y: star brightness, z: time (s), w: pixels per full turn.
    stars: vec4<f32>,
    // x: sky map loaded, y: brightness, z: fog density for map distances, w: distances loaded.
    map: vec4<f32>,
    // rgb: fog colour the sky map fades into.
    map_fog: vec4<f32>,
};
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> sky: Sky;
// Painted sky map from upstruct (KTX2 / Vulkan cube convention in world coordinates).
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var sky_map: texture_cube<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var sky_map_sampler: sampler;
// Distance per sky map pixel in metres, 0 where nothing opaque was hit.
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var sky_depth: texture_cube<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var sky_depth_sampler: sampler;

struct Vertex {
    @location(0) position: vec3<f32>,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) direction: vec3<f32>,
};

const PI: f32 = 3.14159265;

@vertex
fn vertex(vertex: Vertex) -> VertexOutput {
    var out: VertexOutput;
    // A direction (w = 0) ignores the camera position; with Bevy's infinite reverse-z
    // projection that would land exactly on the far plane (depth 0), which the depth test
    // rejects against the cleared buffer. Nudge it just in front of it.
    var clip = view.clip_from_world * vec4(vertex.position, 0.0);
    clip.z = clip.w * 1e-7;
    out.clip_position = clip;
    out.direction = vertex.position;
    return out;
}

fn hash2(p: vec2<f32>) -> f32 {
    let q = fract(p * vec2(123.34, 456.21));
    let r = q + dot(q, q + 45.32);
    return fract(r.x * r.y);
}

fn value_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash2(i);
    let b = hash2(i + vec2(1.0, 0.0));
    let c = hash2(i + vec2(0.0, 1.0));
    let d = hash2(i + vec2(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn fbm(p: vec2<f32>) -> f32 {
    return (value_noise(p) * 4.0 + value_noise(p * 2.03) * 2.0 + value_noise(p * 4.01)) / 7.0;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let dir = normalize(in.direction);

    // Snap the view direction to a grid of `pixels per turn`, so the sky has texels like the
    // level textures instead of smooth screen pixels.
    let step = 2.0 * PI / max(sky.stars.w, 8.0);
    let azimuth = atan2(dir.x, -dir.z);
    let elevation = asin(clamp(dir.y, -1.0, 1.0));
    let cell = vec2(floor(azimuth / step), floor(elevation / step));
    let az = (cell.x + 0.5) * step;
    let el = (cell.y + 0.5) * step;
    let d = vec3(sin(az) * cos(el), sin(el), -cos(az) * cos(el));

    // Gradient: horizon to zenith above, horizon to ground below.
    var color: vec3<f32>;
    if (d.y >= 0.0) {
        color = mix(sky.horizon.rgb, sky.zenith.rgb, pow(d.y, 0.5));
    } else {
        color = mix(sky.horizon.rgb, sky.ground.rgb, clamp(-d.y * 4.0, 0.0, 1.0));
    }

    // Sun or moon: glow around it and a hard disc.
    let sun = dot(d, sky.sun_direction.xyz);
    let glow = pow(max(sun, 0.0), 24.0) * sky.sun_color.a;
    color += sky.sun_color.rgb * glow;

    // Clouds: noise on a plane above the camera, fading out towards the horizon.
    let coverage = sky.cloud_color.a;
    var clouds = 0.0;
    if (d.y > 0.0 && coverage > 0.0) {
        let plane = d.xz / max(d.y, 0.05) * sky.cloud.x + sky.cloud.yz;
        let n = fbm(plane);
        clouds = smoothstep(1.0 - coverage - 0.1, 1.0 - coverage + 0.1, n);
        clouds *= smoothstep(0.0, 0.15, d.y);
    }

    // Stars behind the clouds, one per sky texel at most.
    if (d.y > 0.05 && sky.stars.x > 0.0) {
        let h = hash2(cell + vec2(17.0, 31.0));
        if (h > 1.0 - sky.stars.x * 0.03) {
            let twinkle = 0.6 + 0.4 * sin(sky.stars.z * 3.0 + h * 1000.0);
            color += vec3(sky.stars.y * twinkle) * (1.0 - clouds);
        }
    }

    if (sun > sky.sun_direction.w) {
        color = mix(sky.sun_color.rgb, color, clouds * 0.8);
    }

    // Clouds catch a bit of the sun glow (bright rims towards the sun).
    let cloud_lit = sky.cloud_color.rgb + sky.sun_color.rgb * glow * 0.5;
    color = mix(color, cloud_lit, clouds);

    // Sky map over the procedural sky, sampled with the unsnapped direction: its own texels
    // (nearest filter for pixel skies) would flicker against a second grid.
    if (sky.map.x > 0.5) {
        let painted = textureSample(sky_map, sky_map_sampler, dir);
        var map_color = painted.rgb * sky.map.y;
        if (sky.map.w > 0.5 && sky.map.z > 0.0) {
            let distance = textureSample(sky_depth, sky_depth_sampler, dir).r;
            let fog_distance = sky.map.z * max(distance, 0.0);
            var fog = 1.0 - exp(-fog_distance);
            if (sky.map_fog.w > 0.5) {
                fog = 1.0 - exp(-fog_distance * fog_distance);
            }
            map_color = mix(map_color, sky.map_fog.rgb, fog);
        }
        color = mix(color, map_color, painted.a);
    }

    return vec4(color, 1.0);
}
