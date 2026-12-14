// Independent pipelines, alpha blend and depth test against the terrain pass.
// Ribbons and wakes do not write depth. Hulls use regular depth writes;
// discard zero-alpha pixels. Use chart-relative metres to preserve precision.
struct View {
    clip_from_chart_metres: mat4x4<f32>,
    // x = metres per pixel; yzw reserved.
    optics: vec4f,
}
@group(0) @binding(0) var<uniform> view: View;

struct RibbonInput {
    @location(0) position: vec3f,
    @location(1) distance_side: vec2f,
    @location(2) kind: u32,
    @location(3) opacity: f32,
};
struct RibbonOut {
    @builtin(position) position: vec4f,
    @location(0) distance_side: vec2f,
    @location(1) @interpolate(flat) kind: u32,
    @location(2) opacity: f32,
};
@vertex fn ribbon_vertex(v: RibbonInput) -> RibbonOut {
    return RibbonOut(view.clip_from_chart_metres * vec4f(v.position, 1.),
                     v.distance_side, v.kind, v.opacity);
}

@fragment fn ribbon_fragment(v: RibbonOut) -> @location(0) vec4f {
    let metres = v.distance_side.x;
    let side = abs(v.distance_side.y);
    let metre_px = max(view.optics.x, 0.01);
    let across = max(0.08, fwidth(v.distance_side.y));
    let edge = 1. - smoothstep(max(0.36, 0.96 - across * 0.36), 1., side);
    let along = max(metre_px, fwidth(metres));
    if v.kind == 0u {
        // Zoom-resolved symbolic sleepers, not fictitious real tie spacing.
        let tie_period = 94.;
        let tie_phase = abs(fract(metres / tie_period + 0.5) - 0.5);
        let tie_resolution = 1. - smoothstep(26., 58., along);
        let ties = (1. - smoothstep(0.08, 0.36, tie_phase)) * tie_resolution;
        let rail_sharp = 1. - smoothstep(60., 165., metre_px);
        let twin = (1. - smoothstep(0.10, 0.35, abs(side - 0.46))) * rail_sharp;
        let bed = mix(vec3f(0.17, 0.183, 0.185), vec3f(0.22, 0.197, 0.173), ties);
        let iron = mix(bed, vec3f(0.315, 0.33, 0.334), twin * 0.74);
        return vec4f(iron, edge * v.opacity * 0.87);
    }
    let period = select(920., 3950., v.kind == 1u);
    let phase = abs(fract(metres / period + 0.5) - 0.5);
    let resolved = 1. - smoothstep(period * 0.16, period * 0.55, along);
    let dash = mix(0.33, 1. - smoothstep(0.20, 0.44, phase), resolved);
    let tint = select(vec3f(0.34, 0.57, 0.59), vec3f(0.61, 0.71, 0.70), v.kind == 1u);
    return vec4f(tint, edge * dash * v.opacity * 0.64);
}

struct ShipInput {
    @location(0) position: vec3f,
    @location(1) normal: vec3f,
    @location(2) rgba: vec4f,
    @location(3) position_alpha: vec4f,
    @location(4) right_width: vec4f,
    @location(5) up_height: vec4f,
    @location(6) forward_length: vec4f,
};
struct ShipOut {
    @builtin(position) position: vec4f,
    @location(0) color: vec4f,
};
fn ship_point(v: ShipInput) -> vec4f {
    let p = v.position_alpha.xyz
        + v.right_width.xyz * v.position.x * v.right_width.w
        + v.up_height.xyz * v.position.y * v.up_height.w
        + v.forward_length.xyz * v.position.z * v.forward_length.w;
    return view.clip_from_chart_metres * vec4f(p, 1.);
}
@vertex fn ship_vertex(v: ShipInput) -> ShipOut {
    let dimensions = vec3f(v.right_width.w, v.up_height.w, v.forward_length.w);
    let n = normalize(v.normal / dimensions);
    let daylight = 0.65 + 0.35 * max(0., dot(n, normalize(vec3f(-0.34, 0.84, 0.36))));
    return ShipOut(ship_point(v), vec4f(v.rgba.rgb * daylight, v.rgba.a * v.position_alpha.w));
}
@vertex fn wake_vertex(v: ShipInput) -> ShipOut {
    return ShipOut(ship_point(v), vec4f(v.rgba.rgb, v.rgba.a * v.position_alpha.w));
}
@fragment fn ship_fragment(v: ShipOut) -> @location(0) vec4f {
    if v.color.a <= 0.001 { discard; }
    return v.color;
}
