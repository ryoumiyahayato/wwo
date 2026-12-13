struct ForestView {
    clip_from_relative_ecef: mat4x4f,
    fade: f32,
}

@group(0) @binding(0) var<uniform> forest_view: ForestView;

struct ForestVertex {
    @builtin(position) clip: vec4f,
    @location(0) color: vec3f,
    @location(1) edge: f32,
}

@vertex
fn forest_card_vertex(
    @location(0) position: vec3f,
    @location(1) light_edge: vec2f,
    @location(2) centre_height: vec4f,
    @location(3) east_width: vec4f,
    @location(4) north: vec3f,
    @location(5) tint: vec3f,
) -> ForestVertex {
    let up = normalize(cross(east_width.xyz, north));
    let p = centre_height.xyz
        + (east_width.xyz * position.x + north * position.y) * east_width.w
        + up * position.z * centre_height.w;
    return ForestVertex(forest_view.clip_from_relative_ecef * vec4f(p, 1.0),
        tint * light_edge.x, light_edge.y);
}

@fragment
fn forest_card_fragment(input: ForestVertex) -> @location(0) vec4f {
    let rim = smoothstep(0.0, clamp(fwidth(input.edge) * 0.8, 0.04, 0.7), input.edge);
    return vec4f(input.color, rim * forest_view.fade);
}
