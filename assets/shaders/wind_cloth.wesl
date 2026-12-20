// Cloth and flags that move in the wind (src/wind/cloth.rs).
//
// A vertex shader over the StandardMaterial: the mesh stays as modelled at its pinned edge and
// moves more the farther a vertex is from it. Used for the main pass and the prepass (depth,
// normals, shadows), so shadows and SSAO move along. Normals are left as modelled.
//
// `cloth` billows along its surface normal (the mesh's thinnest axis) as far as the wind blows
// against it, sways slowly and flutters a little. `flag` flaps in waves that run from the pinned
// edge to the free one and streams along the wind.

@if(PREPASS_PIPELINE)
import bevy_pbr::prepass::io::{Vertex, VertexOutput, decompress_vertex};
@if(!PREPASS_PIPELINE)
import bevy_pbr::render::forward_io::{Vertex, VertexOutput, decompress_vertex};

import bevy_pbr::render::{
    mesh_functions,
    skinning,
    view_transformations::position_world_to_clip,
};

const TAU: f32 = 6.2831853;

struct WindCloth {
    // xyz: wind at the object (m/s, world), w: time (s).
    wind: vec4<f32>,
    // xyz: unit axis in mesh space pointing at the pinned edge, w: the pinned edge's coordinate
    // along it.
    pin: vec4<f32>,
    // xyz: unit axis in mesh space across the surface (the mesh's thinnest axis), w: unused.
    across: vec4<f32>,
    // x: distance from the pinned edge to the free edge (m), y: 0 cloth, 1 flag,
    // z: metres of movement at the free edge per m/s of wind, w: phase seed.
    shape: vec4<f32>,
    // x: flag wave length (m), y: flag wave speed (m/s), z: cloth sway frequency (Hz),
    // w: cloth flutter (share of the billow).
    motion: vec4<f32>,
    // x: seconds since the last frame (for the previous position of motion vectors).
    extra: vec4<f32>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> wind_cloth: WindCloth;

// Offset in world space of a vertex at `local` (mesh space) at `time`.
fn wind_offset(local: vec3<f32>, world_from_local: mat4x4<f32>, time: f32) -> vec3<f32> {
    let p = wind_cloth;
    let speed = length(p.wind.xyz);
    if speed < 1e-4 {
        return vec3<f32>(0.0);
    }
    let extent = max(p.shape.x, 1e-4);
    // 0 at the pinned edge, 1 at the free edge.
    let along = clamp((p.pin.w - dot(local, p.pin.xyz)) / extent, 0.0, 1.0);
    let dir = p.wind.xyz / speed;
    let amplitude = p.shape.z * speed;
    let seed = p.shape.w;
    let across = normalize((world_from_local * vec4<f32>(p.across.xyz, 0.0)).xyz);
    // Phases depend on the place on the surface, not across it, so the front and back of a
    // thin box move together.
    let flat_local = local - p.across.xyz * dot(local, p.across.xyz);
    let place = world_from_local[3].xyz + flat_local;
    // Slow swell, different per place so neighbours don't move in step.
    let swell = 0.7 + 0.3 * sin(time * 0.9 + seed + dot(place.xz, vec2<f32>(0.21, 0.17)));

    if p.shape.y < 0.5 {
        // Cloth: billows as far as the wind blows against it, sways and flutters.
        let facing = dot(dir, across);
        let sway = sin(time * p.motion.z * TAU + seed + along * 1.7);
        let billow = across * facing * (swell + 0.3 * sway) + dir * 0.25 * swell;
        let flutter = sin(time * 7.3 + seed + dot(place, vec3<f32>(3.1, 2.3, 2.7)));
        return (billow + across * p.motion.w * flutter) * amplitude * along * along;
    }

    // Flag: waves from the pinned edge to the free edge, out of the flag's plane.
    let wave_length = max(p.motion.x, 0.05);
    let phase = TAU * (along * extent - time * p.motion.y) / wave_length + seed;
    let flap = across * sin(phase) * along * 0.6;
    let stream = dir * along * along * swell * 0.3;
    return (flap + stream) * amplitude;
}

@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let vertex = decompress_vertex(vertex_in, vertex_in.instance_index);

@if(SKINNED)
    let world_from_local = skinning::skin_model(
        vertex.joint_indices,
        vertex.joint_weights,
        vertex_in.instance_index
    );
@else
    let world_from_local = mesh_functions::get_world_from_local(vertex_in.instance_index);

    let time = wind_cloth.wind.w;
    var world_position = mesh_functions::mesh_position_local_to_world(world_from_local, vec4<f32>(vertex.position, 1.0));
    world_position = vec4<f32>(
        world_position.xyz + wind_offset(vertex.position, world_from_local, time),
        world_position.w
    );
    out.world_position = world_position;
    out.position = position_world_to_clip(world_position.xyz);

@if(PREPASS_PIPELINE && UNCLIPPED_DEPTH_ORTHO_EMULATION) {
    out.unclipped_depth = out.position.z;
    out.position.z = min(out.position.z, 1.0);
}

@if(VERTEX_UVS_A)
    out.uv = vertex.uv;
@if(VERTEX_UVS_B)
    out.uv_b = vertex.uv_b;

@if(!PREPASS_PIPELINE && VERTEX_NORMALS && SKINNED)
    out.world_normal = skinning::skin_normals(world_from_local, vertex.normal);
@if(!PREPASS_PIPELINE && VERTEX_NORMALS && !SKINNED)
    out.world_normal = mesh_functions::mesh_normal_local_to_world(vertex.normal, vertex_in.instance_index);
@if(!PREPASS_PIPELINE && VERTEX_TANGENTS)
    out.world_tangent = mesh_functions::mesh_tangent_local_to_world(world_from_local, vertex.tangent, vertex_in.instance_index);

@if(PREPASS_PIPELINE && NORMAL_PREPASS_OR_DEFERRED_PREPASS) {
@if(VERTEX_NORMALS && SKINNED)
    out.world_normal = skinning::skin_normals(world_from_local, vertex.normal);
@elif(VERTEX_NORMALS)
    out.world_normal = mesh_functions::mesh_normal_local_to_world(vertex.normal, vertex_in.instance_index);
@if(VERTEX_TANGENTS)
    out.world_tangent = mesh_functions::mesh_tangent_local_to_world(world_from_local, vertex.tangent, vertex_in.instance_index);
}

@if(VERTEX_COLORS)
    out.color = vertex.color;

@if(PREPASS_PIPELINE && MOTION_VECTOR_PREPASS) {
    let previous_model = mesh_functions::get_previous_world_from_local(vertex_in.instance_index);
    let previous = mesh_functions::mesh_position_local_to_world(previous_model, vec4<f32>(vertex.position, 1.0));
    let previous_time = time - wind_cloth.extra.x;
    out.previous_world_position = vec4<f32>(
        previous.xyz + wind_offset(vertex.position, previous_model, previous_time),
        previous.w
    );
}

@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vertex_in.instance_index;

@if(VISIBILITY_RANGE_DITHER)
    out.visibility_range_dither = mesh_functions::get_visibility_range_dither_level(
        vertex_in.instance_index, mesh_functions::get_world_from_local(vertex_in.instance_index)[3]);

    return out;
}
