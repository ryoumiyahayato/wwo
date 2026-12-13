// East/up/south metres; instanced ModelVertex + FootprintModel attributes.
// The host supplies one clip transform per city, not one uniform per lot.
@group(0) @binding(0) var<uniform> clip_from_city: mat4x4f;

struct Surface {
    @builtin(position) clip: vec4f,
    @location(0) lit: vec3f,
};

@vertex fn cluster_vertex(
    @location(0) position: vec3f,
    @location(1) normal: vec3f,
    @location(2) color: vec4f,
    @location(3) axes: vec4f,
    @location(4) origin: vec3f,
    @location(5) scale: vec3f,
) -> Surface {
    let horizontal = mat2x2f(axes.xy, axes.zw);
    let xz = horizontal * position.xz;
    let world = origin + vec3f(xz.x, position.y * scale.y, xz.y);

    // Horizontal axes already include scale, so apply the reciprocal
    // squared scale to recover the inverse transpose for the normal.
    let nh = horizontal * (normal.xz / (scale.xz * scale.xz));
    let n = normalize(vec3f(nh.x, normal.y / scale.y, nh.y));
    let sun = normalize(vec3f(-0.38, 0.84, 0.39));
    let diffuse = 0.44 + 0.56 * max(dot(n, sun), 0.0);
    let footing = mix(0.73, 1.0, smoothstep(0.0, 4.0, position.y));
    return Surface(clip_from_city * vec4f(world, 1.0), color.rgb * diffuse * footing);
}

// Like landmark.wgsl, target the renderer's non-sRGB colour attachment.
@fragment fn cluster_fragment(input: Surface) -> @location(0) vec4f {
    let c = clamp(input.lit, vec3f(0.0), vec3f(1.0));
    let srgb = select(c * 12.92, 1.055 * pow(c, vec3f(1.0/2.4)) - 0.055, c > vec3f(0.0031308));
    return vec4f(srgb, 1.0);
}
