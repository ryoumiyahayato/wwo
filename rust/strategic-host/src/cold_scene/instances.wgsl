struct InstanceOut {
    @builtin(position) position: vec4<f32>,
    @location(0) rgba: vec4<f32>,
    @location(1) @interpolate(flat) tint: f32,
}

@vertex
fn vs(@location(0) p: vec3f, @location(1) n: vec3f, @location(2) color: vec4f,
      @location(3) x: vec4f, @location(4) y: vec4f,
      @location(5) z: vec4f, @location(6) origin: vec4f) -> InstanceOut {
    let position = origin.xyz + x.xyz * p.x + y.xyz * p.y + z.xyz * p.z;
    // Project a single key light onto the rotated axes of every district.
    let east = normalize(vec2f(x.x,z.x));
    let normal = normalize(n);
    let sun = dot(normal,vec3f(-.54*east.x-.42*east.y,.73,-.54*east.y+.42*east.x));
    let ambient = mix(vec3f(.49,.54,.63),vec3f(.68,.70,.73),smoothstep(0.,6.,p.y));
    let light = ambient + vec3f(.65,.58,.46)*max(0.,sun);
    // Linear baseColorFactor * COLOR_0 was packed per primitive at cold upload.
    return InstanceOut(vec4f(position,1.),vec4f(color.rgb*light,color.a*y.w),origin.w);
}

// Interpolate in linear space before encoding for the UNORM map surface.
fn encode(input: InstanceOut) -> vec4f {
    let linear = input.rgba.rgb;
    let rgb = select(1.055*pow(linear,vec3f(1./2.4))-.055,12.92*linear,linear<=vec3f(.0031308));
    return vec4f(rgb*input.tint,input.rgba.a);
}

@fragment
fn solid(input: InstanceOut) -> @location(0) vec4f {
    return encode(input);
}

@fragment
fn wake(input: InstanceOut) -> @location(0) vec4f {
    return encode(input);
}

@vertex
fn base(@builtin(vertex_index) index: u32, @location(3) x: vec4f, @location(4) y: vec4f,
        @location(5) z: vec4f, @location(6) origin: vec4f) -> InstanceOut {
    let corners = array<vec2f,6>(vec2f(-1.,-1.),vec2f(1.,-1.),vec2f(1.,1.),
        vec2f(1.,1.),vec2f(-1.,1.),vec2f(-1.,-1.));
    let uv = corners[index];
    let offset = (uv.x*x.xyz*x.w + uv.y*z.xyz*z.w)*1.38;
    return InstanceOut(vec4f(origin.xyz+offset,1.),vec4f(uv,0.,y.w),1.);
}

@fragment
fn shadow(input: InstanceOut) -> @location(0) vec4f {
    let d = abs(input.rgba.xy);
    let radius = mix(max(d.x,d.y),length(d),.45);
    return vec4f(.048,.035,.027,.56*(1.-smoothstep(.35,1.,radius))*input.rgba.w);
}
