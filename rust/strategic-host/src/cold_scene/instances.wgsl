struct InstanceOut {
    @builtin(position) position: vec4<f32>,
    @location(0) rgba: vec4<f32>,
    @location(1) @interpolate(flat) tint: f32,
    @location(2) height: f32,
}

// The two 12-bit swatches fit in the exact integer range of a matrix f32.
fn swatch(code:u32) -> vec3f {
    let channels=vec3f(vec3u(code,code>>4u,code>>8u)&vec3u(15u));
    return (48.+8.*channels)/255.;
}

// At most two adjacent poses contribute. The circular distance also
// interpolates the transition from fallow to spring.
fn pose_weights(phase:f32)->vec4f {
    let d=abs(vec4f(0.,1.,2.,3.)-phase);
    return 1.-smoothstep(vec4f(.20),vec4f(.80),min(d,4.-d));
}

// Reuse the first lane group of the existing view uniform. Its time
// component already follows the game speed and stops while paused.
@group(0) @binding(0) var<uniform> wind_clock:vec4f;

@vertex
fn vs_farm(@location(0) p0:vec3f,@location(1) n0:vec3f,@location(2) c0:vec4f,
           @location(3) p1:vec3f,@location(4) n1:vec3f,@location(5) c1:vec4f,
           @location(6) p2:vec3f,@location(7) n2:vec3f,@location(8) c2:vec4f,
           @location(9) p3:vec3f,@location(10) n3:vec3f,@location(11) c3:vec4f,
           @location(12) x:vec4f,@location(13) y:vec4f,@location(14) z:vec4f,
           @location(15) origin:vec4f)->InstanceOut {
    let w=pose_weights(x.w);
    var p=mat4x3f(p0,p1,p2,p3)*w;
    let normal=mat4x3f(n0,n1,n2,n3)*w;
    let color=mat4x4f(c0,c1,c2,c3)*w;
    let crop=smoothstep(0.,6.,p.y)*(1.-smoothstep(14.,20.,p.y))*(1.-w.w);
    let breeze=crop*sin(1.32*wind_clock.w+dot(p.xz,vec2f(.032,.047))+origin.w*71.);
    p+=vec3f(1.15,.55,.32)*breeze;
    let position=origin.xyz+x.xyz*p.x+y.xyz*p.y+z.xyz*p.z;
    let light=.69+.39*max(0.,dot(normal,vec3f(-.54,.73,.42)));
    // Soften subpixel furrows and leave the terrain grain visible.
    let earth=mix(color.rgb,vec3f(.18,.145,.075),.15);
    let pigment=mix(earth,vec3f(.72,.75,.74),z.w*max(0.,normal.y)*.86);
    return InstanceOut(vec4f(position,1.),vec4f(pigment*light,.79*y.w),origin.w,p.y);
}

@vertex
fn vs(@location(0) p: vec3f, @location(1) n: vec3f, @location(2) color: vec4f,
      @location(3) x: vec4f, @location(4) y: vec4f,
      @location(5) z: vec4f, @location(6) origin: vec4f) -> InstanceOut {
    let district = origin.w > 1.;
    let rise = p.y;
    let position = origin.xyz + x.xyz * p.x + y.xyz * rise + z.xyz * p.z;
    // Project a single key light onto the rotated axes of every district.
    let east = normalize(vec2f(x.x,z.x));
    let normal = normalize(n);
    let sun = dot(normal,vec3f(-.54*east.x-.42*east.y,.73,-.54*east.y+.42*east.x));
    // The forest matrix marks its buried plinth with a negative tint.
    let grove = origin.w < 0.;
    let site = origin.w == .5;
    let architecture = origin.w == 0. || district || site;
    let height = rise - select(0.,.055,grove);
    let ambient = mix(vec3f(.49,.54,.63),vec3f(.68,.70,.73),smoothstep(0.,6.,height));
    let light = ambient + vec3f(.65,.58,.46)*max(0.,sun);
    let ao = mix(.58,1.,smoothstep(-.035,.72,height));
    let lit = color.rgb*light;
    // Soft shoulder in linear space keeps pale masonry below clipping.
    let masonry = lit*ao*vec3f(.94,.93,.89)/(1.+.58*max(0.,max(lit.r,max(lit.g,lit.b))-.24));
    var shaded = select(lit,masonry*.80,architecture);
    var opacity=color.a*y.w;
    if grove {
        // Negative phase denotes evergreen needles (-1) or tropical (-2).
        // Preserve the original brown trunk and fork geometry. Let light
        // through the crown in winter while retaining snow on upper facets.
        let canopy=smoothstep(.09,.40,height)*select(0.,1.,color.g>color.r);
        let snow=smoothstep(.13,.86,normal.y)*z.w;
        var leaves=color.rgb;
        if x.w>=0. {
            let w=pose_weights(x.w);
            let autumn=mix(vec3f(.49,.29,.041),vec3f(.29,.073,.022),smoothstep(.89,1.10,-origin.w));
            leaves=mat4x3f(vec3f(.144,.292,.055),vec3f(.034,.126,.026),autumn,vec3f(.115,.079,.045))*w;
            let variation=.73+1.65*color.g;
            leaves*=variation;
            opacity*=1.-.83*w.w*canopy*(1.-snow);
        } else if x.w== -1. {
            leaves=mix(color.rgb,vec3f(.020,.063,.039),.74);
        }
        shaded=mix(lit,mix(leaves,vec3f(.78,.80,.79),snow)*light,canopy);
    }
    if district || site {
        let weights = vec3f(.2126,.7152,.0722);
        let original = pow(max(color.rgb,vec3f(0.)),vec3f(1./2.2));
        var paint = original;
        if district {
            let code = u32(origin.w);
            let paving = swatch(code);
            let roof = swatch(code>>12u);
            let upper = smoothstep(.14,.72,normal.y)*smoothstep(.02,.58,height);
            let plaster = mix(vec3f(dot(original,weights)),original,.42);
            paint = mix(mix(plaster,roof,.28+.62*upper),paving,.20);
        }
        // Match exposure in display space. A single scalar preserves the
        // original landmark hues. Only street kits receive the paving tint.
        let value = dot(paint,weights);
        let tone = .398+.085*(value-.42)+.057*(sun-.38)+.10*(ao-1.);
        let exposure = tone*select(1.,1.15,site)/max(.04,value);
        shaded = pow(paint*exposure,vec3f(2.2));
    }
    // Linear baseColorFactor * COLOR_0 was packed per primitive at cold upload.
    return InstanceOut(vec4f(position,1.),vec4f(shaded,opacity),select(origin.w,1.,architecture),height);
}

// Interpolate in linear space before encoding for the UNORM map surface.
fn encode(input: InstanceOut) -> vec4f {
    let linear = input.rgba.rgb;
    let rgb = select(1.055*pow(linear,vec3f(1./2.4))-.055,12.92*linear,linear<=vec3f(.0031308));
    return vec4f(rgb*abs(input.tint),input.rgba.a);
}

@fragment
fn solid(input: InstanceOut) -> @location(0) vec4f {
    if input.tint<0. {
        if input.height<=0. {discard;}
        let leaf=smoothstep(.035,.58,input.height);
        let rgba=encode(input);
        return vec4f(mix(vec3f(.22,.21,.14),rgba.rgb,leaf),rgba.a*leaf);
    }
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
    let span=select(vec2f(x.w,z.w),vec2f(1.52),origin.w<0. && origin.w!= -2.);
    let offset = (uv.x*x.xyz*span.x + uv.y*z.xyz*span.y)*1.38;
    return InstanceOut(vec4f(origin.xyz+offset,1.),vec4f(uv,0.,y.w),origin.w,0.);
}

@fragment
fn shadow(input: InstanceOut) -> @location(0) vec4f {
    let d = abs(input.rgba.xy);
    if input.tint == -2. {
        return vec4f(.76,.74,.69,input.rgba.w*(1.-smoothstep(.04,1.,length(d))));
    }
    if input.tint < 0. {
        let r=length(d);
        let veil=1.-smoothstep(.04,1.,r);
        return vec4f(.115,.105,.072,.29*veil*veil*input.rgba.w);
    }
    let radius = mix(max(d.x,d.y),length(d),.45);
    return vec4f(.048,.035,.027,.56*(1.-smoothstep(.35,1.,radius))*input.rgba.w);
}
