// Plants that bend in the wind (src/wind/plants.rs): grass, reeds, bushes scattered by the
// thousand.
//
// One material per plant mesh, shared by all its copies, so they still draw in batches. Each
// copy reads the wind at its own origin: the level's wind with its gusts, turbulence that
// wanders over the field (the same formula as `turbulence` in src/wind/mod.rs) and waves that
// run across the field with the wind. The foot stays put, the lean grows with the height above
// it. Used for the main pass and the prepass, so shadows move along. Normals stay as modelled.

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

// The wind of the moment, one buffer for all plant materials (`PlantWind` in plants.rs).
struct PlantWind {
    // xyz: the level's wind with the random gust (m/s, world), w: time (s).
    wind: vec4<f32>,
    // xyz: gameplay gusts (m/s, world), w: turbulence (0 = steady).
    gust: vec4<f32>,
    // x: lean per m/s of wind (share of the height), y: most lean (share of the height),
    // z: seconds since the last frame.
    bend: vec4<f32>,
    // x: wave length (m), y: wave speed per m/s of wind, z: wave strength (share of the lean),
    // w: flutter (share of the lean).
    motion: vec4<f32>,
};

// The fixed values of one plant mesh.
struct WindPlant {
    // xyz: unit axis in mesh space from the foot to the tip, w: the foot's coordinate along it.
    up: vec4<f32>,
    // x: height from foot to tip (m, mesh space), y: `wind_strength`.
    shape: vec4<f32>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> wind_plant: WindPlant;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var<storage, read> plant_wind: PlantWind;

// The level's turbulence at `place`, as in src/wind/mod.rs.
fn turbulence(amount: f32, time: f32, place: vec3<f32>) -> f32 {
    let phase = place.x * 0.13 + place.z * 0.11;
    let wander = sin(time * 0.71 + phase) * 0.6 + sin(time * 1.93 + phase * 2.3) * 0.4;
    return max(1.0 + amount * 0.4 * wander, 0.0);
}

// Offset in world space of a vertex at `local` (mesh space) at `time`.
fn plant_offset(local: vec3<f32>, world_from_local: mat4x4<f32>, time: f32) -> vec3<f32> {
    let p = wind_plant;
    let w = plant_wind;
    // The copy's origin: the whole plant leans as one.
    let place = world_from_local[3].xyz;
    let wind = w.wind.xyz * turbulence(w.gust.w, time, place) + w.gust.xyz;
    let across_ground = vec3<f32>(wind.x, 0.0, wind.z);
    let speed = length(across_ground);
    if speed < 1e-4 {
        return vec3<f32>(0.0);
    }
    let dir = across_ground / speed;
    let height = max(p.shape.x, 1e-4);
    // 0 at the foot, 1 at the tip.
    let along = clamp((dot(local, p.up.xyz) - p.up.w) / height, 0.0, 1.0);
    // Waves that run across the field with the wind.
    let wave_length = max(w.motion.x, 0.1);
    let wave = sin(TAU * (dot(place.xz, dir.xz) - time * w.motion.y * speed) / wave_length);
    let seed = dot(place, vec3<f32>(12.9898, 4.1414, 78.233));
    let flutter = sin(time * 5.3 + seed) * w.motion.w;
    let raw = w.bend.x * p.shape.y * speed * (1.0 + 0.5 * w.motion.z * wave + flutter);
    // Leans softly towards the most, never past it.
    let most = max(w.bend.y, 1e-3);
    let lean = most * tanh(max(raw, 0.0) / most);
    // The plant's height in the world (copies are scaled).
    let world_height = length((world_from_local * vec4<f32>(p.up.xyz * height, 0.0)).xyz);
    let bend = along * along;
    return (dir * lean * bend - vec3<f32>(0.0, 0.5 * lean * lean * along, 0.0)) * world_height;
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

    let time = plant_wind.wind.w;
    var world_position = mesh_functions::mesh_position_local_to_world(world_from_local, vec4<f32>(vertex.position, 1.0));
    world_position = vec4<f32>(
        world_position.xyz + plant_offset(vertex.position, world_from_local, time),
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
    let previous_time = time - plant_wind.bend.z;
    out.previous_world_position = vec4<f32>(
        previous.xyz + plant_offset(vertex.position, previous_model, previous_time),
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
