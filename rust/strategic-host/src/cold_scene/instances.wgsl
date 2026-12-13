struct InstanceOut {
    @builtin(position) position: vec4<f32>,
    @location(0) rgba: vec4<f32>,
    @location(1) light: f32,
}

@vertex
fn vs(@location(0) p: vec3<f32>, @location(1) n: vec3<f32>, @location(2) color: vec4<f32>,
      @location(3) x: vec4<f32>, @location(4) y: vec4<f32>,
      @location(5) z: vec4<f32>, @location(6) origin: vec4<f32>) -> InstanceOut {
    var out: InstanceOut;
    out.position = mat4x4<f32>(x,y,z,origin) * vec4<f32>(p,1.0);
    // A high, soft key with modest side fill; colors are already linear.
    let normal = normalize(n);
    out.light = 0.56 + 0.44 * max(dot(normal, normalize(vec3<f32>(0.43,0.84,-0.32))),0.0);
    out.rgba = color;
    return out;
}

@fragment
fn solid(input: InstanceOut) -> @location(0) vec4<f32> {
    return vec4<f32>(input.rgba.rgb * input.light,1.0);
}

@fragment
fn wake(input: InstanceOut) -> @location(0) vec4<f32> {
    return input.rgba;
}
