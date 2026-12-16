// Film grain after tonemapping (src/atmosphere/post_process.rs).
//
// Monochrome grain in blocks of `block_size` screen pixels, a new pattern `fps` times per
// second. Stronger in the shadows, but fading out towards pure black so black stays black.
import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;

@group(0) @binding(0) var screen_texture: texture_2d<f32>;
@group(0) @binding(1) var texture_sampler: sampler;

struct FilmGrain {
    intensity: f32,
    block_size: f32,
    seed: f32,
    shadow_boost: f32,
};
@group(0) @binding(2) var<uniform> grain: FilmGrain;

// PCG hash (Jarzynski & Olano 2020).
fn pcg(n: u32) -> u32 {
    let state = n * 747796405u + 2891336453u;
    let word = ((state >> ((state >> 28u) + 4u)) ^ state) * 277803737u;
    return (word >> 22u) ^ word;
}

fn random(cell: vec2<u32>, seed: u32) -> f32 {
    let h = pcg(cell.x + pcg(cell.y + pcg(seed)));
    return f32(h) / 4294967295.0;
}

@fragment
fn fragment(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let color = textureSample(screen_texture, texture_sampler, in.uv);

    let cell = vec2<u32>(floor(in.position.xy / grain.block_size));
    let seed = u32(grain.seed);
    // Two samples give a triangular distribution: softer, fewer extreme specks.
    let noise = random(cell, seed * 2u) + random(cell, seed * 2u + 1u) - 1.0;

    // Work in a roughly perceptual space so the grain looks even across brightness.
    let perceptual = sqrt(max(color.rgb, vec3(0.0)));
    let luma = dot(perceptual, vec3(0.2126, 0.7152, 0.0722));
    let weight = smoothstep(0.0, 0.08, luma) * mix(1.0 + grain.shadow_boost, 1.0, luma);
    let grained = max(perceptual + noise * grain.intensity * weight, vec3(0.0));

    return vec4(grained * grained, color.a);
}
