struct InstanceOut {
    @builtin(position) position: vec4<f32>,
    @location(0) rgba: vec4<f32>,
    @location(1) @interpolate(flat) tint: f32,
    @location(2) height: f32,
}

// Chart ground satisfies z-.5 = k*y. Both horizontal columns share k,
// even when the map is rotated. Projecting the origin onto the vertical
// axis recovers the per-lot datum independently of pan, zoom and culling.
fn lot_datum(x: vec4f, y: vec4f, z: vec4f, origin: vec4f) -> f32 {
    if origin.w != 0. || x.w != 5. || z.w != 5. {return 0.;}
    let horizontal = select(x.yz,z.yz,abs(z.y)>abs(x.y));
    let k = horizontal.y/horizontal.x;
    return clamp(round(256.*(origin.z-.5-k*origin.y)/(y.z-k*y.y)),0.,256.)/256.;
}

@vertex
fn vs(@location(0) p: vec3f, @location(1) n: vec3f, @location(2) color: vec4f,
      @location(3) x: vec4f, @location(4) y: vec4f,
      @location(5) z: vec4f, @location(6) origin: vec4f) -> InstanceOut {
    let datum = lot_datum(x,y,z,origin);
    var rise = p.y;
    var variation = vec3f(1.);
    if datum > 0. {
        let code = u32(datum*256.)-1u;
        let v = vec3f(f32(code&15u)/15.,f32((code>>4u)&15u)/15.,f32((code*73u)&255u)/255.);
        rise += max(p.y,0.)*mix(-.10,.12,v.x);
        variation += vec3f(mix(-.08,.08,v.y)) + vec3f(.02,0.,-.02)*(2.*v.z-1.);
    }
    let position = origin.xyz + x.xyz * p.x + y.xyz * (rise-datum) + z.xyz * p.z;
    // Project a single key light onto the rotated axes of every district.
    let east = normalize(vec2f(x.x,z.x));
    let normal = normalize(n);
    let sun = dot(normal,vec3f(-.54*east.x-.42*east.y,.73,-.54*east.y+.42*east.x));
    // The forest matrix marks its buried plinth with a negative tint.
    let grove = origin.w < 0.;
    let architecture = origin.w == 0.;
    let height = rise - select(0.,.055,grove);
    let ambient = mix(vec3f(.49,.54,.63),vec3f(.68,.70,.73),smoothstep(0.,6.,height));
    let light = ambient + vec3f(.65,.58,.46)*max(0.,sun);
    let ao = mix(.58,1.,smoothstep(-.035,.72,height));
    let lit = color.rgb*light;
    // Soft shoulder in linear space keeps pale masonry below clipping.
    let masonry = lit*ao*vec3f(.94,.93,.89)/(1.+.58*max(0.,max(lit.r,max(lit.g,lit.b))-.24));
    let shaded = select(lit,masonry*variation,architecture);
    // Linear baseColorFactor * COLOR_0 was packed per primitive at cold upload.
    return InstanceOut(vec4f(position,1.),vec4f(shaded,color.a*y.w),select(origin.w,1.,architecture),height);
}

// Interpolate in linear space before encoding for the UNORM map surface.
fn encode(input: InstanceOut) -> vec4f {
    let linear = input.rgba.rgb;
    let rgb = select(1.055*pow(linear,vec3f(1./2.4))-.055,12.92*linear,linear<=vec3f(.0031308));
    return vec4f(rgb*abs(input.tint),input.rgba.a);
}

@fragment
fn solid(input: InstanceOut) -> @location(0) vec4f {
    if input.tint<0. && input.height<0. {discard;}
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
    return InstanceOut(vec4f(origin.xyz-y.xyz*lot_datum(x,y,z,origin)+offset,1.),vec4f(uv,0.,y.w),1.,0.);
}

@fragment
fn shadow(input: InstanceOut) -> @location(0) vec4f {
    let d = abs(input.rgba.xy);
    let radius = mix(max(d.x,d.y),length(d),.45);
    return vec4f(.048,.035,.027,.56*(1.-smoothstep(.35,1.,radius))*input.rgba.w);
}
