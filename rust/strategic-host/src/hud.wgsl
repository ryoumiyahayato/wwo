struct Camera {
    view: vec2<f32>,
    center: vec2<f32>,
    zoom: f32,
    seconds: f32,
    padding_1: f32,
    padding_2: f32,
};
@group(0) @binding(0) var<uniform> camera: Camera;
@group(1) @binding(0) var atlas: texture_2d<f32>;
@group(1) @binding(1) var atlas_sampler: sampler;
struct MapView {east:vec4f,north:vec4f,forward:vec4f,viewport:vec4f};
@group(2) @binding(0) var<uniform> map_view:MapView;

struct Input {
    @location(0) pos: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) uv: vec2<f32>,
};
struct Output {
    @builtin(position) pos: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) uv: vec2<f32>,
};
fn output(p: vec2<f32>, v: Input) -> Output {
    var o: Output;
    o.pos = vec4<f32>(p * vec2<f32>(2.0, -2.0) / camera.view + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
    o.color = v.color;
    o.uv = v.uv;
    return o;
}
@vertex fn map_vertex(v: Input) -> Output {
    return output((v.pos - camera.center) * camera.zoom + camera.view * 0.5, v);
}
@vertex fn screen_vertex(v: Input) -> Output {
    return output(v.pos, v);
}
@fragment fn solid(o: Output) -> @location(0) vec4f { return solid_color(o); }

// Each band carries local coordinates, so highlights stay on the object when
// a window moves. Only skin1900::surface and skin1900::body emit these bands.
fn furniture(o: Output) -> vec4f {
    let material = floor((o.uv.x - 6.) * .5);
    let p = o.uv - vec2f(6. + 2. * material, 6.);
    let side = abs(2. * p.x - 1.);
    let rim = side * side * side * side;
    var face = o.color.rgb;
    // The first 48 pixels catch the light. Leave the reading area matte,
    // preserving the original metal and walnut inlays beneath the tint.
    if o.uv.y >= 8. {
        let depth = o.uv.y - 8.;
        let lip = 1. - smoothstep(.0, .94, depth);
        let edge = 1. - smoothstep(.0, .09, depth);
        if material < .5 {
            face = face * (.98 - .22 * rim) + vec3f(.045,.074,.066) * lip
                 + vec3f(.069,.055,.029) * edge;
        } else if material < 1.5 {
            face = face * (.90 - .24 * rim) + vec3f(.108,.046,.017) * lip;
        } else {
            let gleam = 1. - smoothstep(.0, .16, abs(depth + .27 * p.x - .34));
            face = face * (.95 - .24 * rim) + vec3f(.052,.124,.245) * lip
                 + vec3f(.026,.047,.073) * gleam;
        }
        return vec4f(face, o.color.a);
    }
    if material < .5 {
        // Brushed green steel, with a broad light along its upper lip.
        let bevel = 1. - smoothstep(.0,.09,p.y);
        face = face * (1.01 - .13 * rim) + vec3f(.087,.092,.072) * bevel;
    } else if material < 1.5 {
        // Warm, curved bands in the varnish over the original walnut grain.
        let curl = 2.3 * p.y + .30 * sin(6.2 * p.x + p.y) + .21 * p.x;
        let grain = sin(9.8 * curl) * .011 + sin(3.1 * curl) * .021;
        let shoulder = 1. - smoothstep(.0,.15,p.y);
        face = face * (1.02 - .22 * rim) + vec3f(1.,.54,.30) * (grain + .09 * shoulder);
    } else {
        // Two reflected bands across a domed, blue enamel surface.
        let across = p.y + .28 * p.x + .08 * side * side;
        let glass = 1. - smoothstep(.04,.32,abs(across-.32));
        let line = 1. - smoothstep(.0,.065,abs(across-.25));
        face = face * (.96 - .24 * rim) + vec3f(.22,.43,.72) * (.15 * glass + .11 * line);
    }
    return vec4f(face, o.color.a);
}

@fragment fn skin_solid(o: Output) -> @location(0) vec4f {
    if o.uv.x > 5.5 && o.uv.y > 5.5 { return furniture(o); }
    if o.uv.x >= 4. && o.uv.y >= 4. {
        return textureSampleLevel(atlas, atlas_sampler, o.uv - vec2f(4.), 0.) * o.color;
    }
    return solid_color(o);
}
fn solid_color(o: Output) -> vec4f {
    // Constant UV tags on clock quads; ordinary solid geometry keeps UV=(0,0).
    if o.uv.y == -2. {return clock_menu_wheel(o);}
    if o.uv.y == -3. {return clock_original_hand(o);}
    // National border strips carry arc length and signed cross-stroke distance.
    if o.uv.y < -5. {
        let d=abs(o.uv.y+8.);
        let phase=fract(o.uv.x/22.)*22.;
        let dash=1.-smoothstep(4.,5.,abs(phase-6.));
        let dot_ink=1.-smoothstep(.65,1.65,length(vec2f(phase-17.,d)));
        let gold=max(dash,dot_ink)*(1.-smoothstep(.32,1.04,d));
        let rim=smoothstep(.98,1.60,d);
        return vec4f(mix(o.color.rgb,vec3f(.95,.73,.39),max(gold,.94*rim)),o.color.a);
    }
    return o.color;
}
// The stencil pass uses only geometry whose catalogue entry replaces an older survey.
@fragment fn plan_coverage(o: Output) -> @location(0) vec4f {
    let p = vec2u(o.pos.xy) % 4u;
    let bayer = array<u32,16>(0u,8u,2u,10u,12u,4u,14u,6u,3u,11u,1u,9u,15u,7u,13u,5u);
    if o.uv.x <= (f32(bayer[p.y * 4u + p.x]) + 0.5) / 16. { discard; }
    return vec4f(0.);
}
// Country UVs are normalized to the logical 2048 x 4096 atlas. Its
// physical height grows in 256-row steps without changing any glyph.
@fragment fn country_glyph(o: Output) -> @location(0) vec4f {
    let uv=o.uv*vec2f(1.,4096./f32(textureDimensions(atlas).y));
    return vec4f(o.color.rgb,o.color.a*textureSample(atlas,atlas_sampler,uv).r);
}
@fragment fn glyph(o: Output) -> @location(0) vec4f {
    let uv=o.uv*vec2f(1.,3616./f32(textureDimensions(atlas).y));
    return vec4f(o.color.rgb, o.color.a * textureSample(atlas, atlas_sampler, uv).r);
}
@fragment fn image(o: Output) -> @location(0) vec4<f32> {
    return textureSample(atlas, atlas_sampler, o.uv) * o.color;
}
@fragment fn flag(o: Output) -> @location(0) vec4f {
    let cell=floor(o.uv*16.);
    let local=(fract(o.uv*16.)-0.005)/0.99;
    let motion=o.color.r;
    // Differentiate continuous UVs before the static-icon branch. Cell borders
    // can wrap in helper pixels, so derivatives of fract(local) are unsafe.
    let pixel=max(fwidth(o.uv)*(16./.99),vec2f(.0001));
    var p=local;
    var cloth=1.;
    var light=.94;
    if motion>0. {
        // Uniform inset preserves the aspect. Both axes share one clock and
        // a pinned hoist. No CPU strip mesh or second input-relative phase.
        let scale=1.-.10*motion;
        p=(local-.5)/scale+.5;
        let phase=p.x*7.5-camera.seconds*2.1;
        let wave=sin(phase)*motion*p.x;
        p.y-=.042*wave;
        p.x+=.065*wave*(1.-p.x);
        light+=cos(phase)*.055*motion*p.x;
        let edge=pixel*(.5/scale);
        let coverage=smoothstep(-edge,edge,min(p,1.-p));
        cloth=coverage.x*coverage.y;
    }
    let span=vec2f(textureDimensions(atlas))/16.;
    let uv=(cell+(vec2f(0.5)+clamp(p,vec2f(0.),vec2f(1.))*(span-1.))/span)/16.;
    let sample=textureSampleLevel(atlas,atlas_sampler,uv,0.);
    let neutral=dot(sample.rgb,vec3f(0.2126,0.7152,0.0722));
    let tone=mix(vec3f(neutral),sample.rgb,0.83)*light;
    return vec4f(tone,sample.a*cloth*o.color.a);
}
fn halo(r: f32) -> f32 {
    if r<.22 {return mix(1.,.68,r/.22);}
    if r<.50 {return mix(.68,.30,(r-.22)/.28);}
    if r<.76 {return mix(.30,.065,(r-.50)/.26);}
    return mix(.065,0.,clamp((r-.76)/.24,0.,1.));
}
@fragment fn history_light(o: Output) -> @location(0) vec4f {
    let p=o.uv;
    let source=p-vec2f(.5+.06/1.24,-6./116.);
    let wide=.17*halo(length(source*vec2f(2.*1.24/1.12,232./196.)));
    let shaft=.09*halo(length(source*vec2f(2.*1.24/.38,232./244.)));
    let start=.12/1.24;
    let end=1.-start;
    let t=clamp((p.x-start)/(end-start),0.,1.);
    let arc=(24.+20.*4.*t*(1.-t))/116.;
    let dist=abs(p.y-arc)*116.;
    let edge=step(start,p.x)*step(p.x,end);
    let tail=smoothstep(0.04,1.,t);
    let strand=mix(.08,.52,tail)*(1.-smoothstep(mix(.12,1.55,pow(t,1.4)),mix(.72,2.15,pow(t,1.4)),dist));
    let mist=mix(.025,.12,tail)*(1.-smoothstep(mix(.12,4.6,pow(t,1.4)),mix(.72,5.2,pow(t,1.4)),dist));
    let head=length((p-vec2f(end,24./116.))*vec2f(694.4,116.));
    let trail=.55*edge*(strand+mist)+.10*(1.-smoothstep(3.,4.,head))+.55*(1.-smoothstep(1.3,2.3,head));
    let light=(wide+shaft)*o.color.a;
    let rgb=o.color.rgb*trail+(wide*vec3f(.93,.73,.49)+shaft*vec3f(1.,.94,.78))*o.color.a;
    return vec4f(rgb/max(trail+light,.0001),clamp(trail+light,0.,1.));
}
@fragment fn instrument(o:Output)->@location(0) vec4f {
    let size=map_view.viewport.xy;
    let radius=clamp(size.x*.056,52.,78.);
    let q=(o.pos.xy-vec2f(size.x*.5,size.y))/radius;
    let r=length(q);
    if r>.985 || q.y>0. {discard;}
    let view=vec3f(q.x,-q.y,sqrt(max(0.,1.-dot(q,q))));
    let earth=normalize(map_view.east.xyz*view.x+map_view.north.xyz*view.y+map_view.forward.xyz*view.z);
    let lon=atan2(earth.x,earth.z);
    let lat=asin(clamp(earth.y,-1.,1.));
    let u=fract(lon/6.2831853+.5);
    let v=clamp(.5-lat/3.14159265,0.,1.);
    let sample=textureSampleLevel(atlas,atlas_sampler,vec2f((.5+u*1023.)/1024.,(400.5+v*511.)/1024.),0.).r;
    let light=.56+.44*max(0.,dot(view,normalize(vec3f(-.30,.65,1.))));
    let sea=mix(vec3f(.04,.085,.115),o.color.rgb,.40);
    let land=mix(vec3f(.62,.57,.38),o.color.rgb,.24);
    var color=mix(sea,land,sample)*light;
    color*=1.-.24*smoothstep(.65,.985,r);
    let angle=vec2f(lon,lat)/.5235987756;
    let edge=abs(fract(angle+.5)-.5);
    let width=max(fwidth(angle)*.65,vec2f(.00001));
    let grid=max(1.-smoothstep(width.x,2.*width.x,edge.x),1.-smoothstep(width.y,2.*width.y,edge.y));
    color=mix(color,vec3f(.63,.70,.59),grid*.27*smoothstep(.10,.30,length(earth.xz)));
    return vec4f(color,1.);
}



// R68 menu wheel: 32 teeth, outer/root radii 34/28.56. All four wheels use
// its pitch (31.28/32 per tooth), with centers separated by summed pitch radii.
const GEAR_PITCH:f32=31.28/32.;
const GEAR_DEPTH:f32=2.72;
fn tooth_radius(r:f32,n:f32,a:f32)->f32 {
 let u=fract(a*n/6.283185307+.375);
 return r-GEAR_DEPTH+2.*GEAR_DEPTH*clamp(min(4.*u,3.-4.*u),0.,1.);
}
fn driven_angle(a:f32,n:f32,next:f32,contact:f32)->f32 {
 return (1.+n/next)*contact+3.141592654-3.141592654/next-a*n/next;
}
fn train_angles(phase:f32)->vec4f {
 let mid=driven_angle(phase,44.,32.,-2.146754980);
 let small=driven_angle(mid,32.,18.,-.436332313);
 return vec4f(phase,mid,small,driven_angle(small,18.,32.,-.506145483));
}
fn brass_gear(p:vec2f,center:vec2f,r:f32,n:f32,angle:f32)->vec4f {
 let q=p-center; let d=length(q);let a=atan2(q.y,q.x)-angle;
 let boundary=tooth_radius(r,n,a);
 let aa=max(fwidth(d),.65);
 let rim=(1.-smoothstep(boundary-aa,boundary+aa,d))*smoothstep(r-4.-aa,r-4.+aa,d);
 let hub=1.-smoothstep(3.-aa,3.+aa,d);
 let spokes=(1.-smoothstep(.13,.22,abs(sin(a*3.))))*(1.-smoothstep(r-3.,r-2.,d));
 let mask=max(rim,max(hub,spokes*.7));
 let shade=.75+.25*cos(a-.8);
 return vec4f(vec3f(shade),mask*.72);
}
@fragment fn clock_gears(o:Output)->@location(0) vec4f {
 let radius=min(116.,camera.view.x*.22);let scale=radius/184.;
 let p=(o.pos.xy-vec2f(camera.view.x,0.))/scale;
 let angles=train_angles(o.uv.x);
 // Size reference: large lower wheel, medium left wheel, small upper wheel.
 // Shape stays regular; the three internal diameters are 44:32:18.
 let c2=vec2f(-.874619707,.484809620)*((32.+18.)*GEAR_PITCH);
 let c1=c2+vec2f(-.906307787,.422618262)*((18.+32.)*GEAR_PITCH);
 let c0=c1+vec2f(.544639035,.838670568)*((32.+44.)*GEAR_PITCH);
 let g0=brass_gear(p,c0,44.*GEAR_PITCH,44.,angles.x);
 let g1=brass_gear(p,c1,32.*GEAR_PITCH,32.,angles.y);
 let g2=brass_gear(p,c2,18.*GEAR_PITCH,18.,angles.z);
 if g0.a>=g1.a && g0.a>=g2.a {return g0*o.color;}
 if g1.a>=g2.a {return g1*o.color;}return g2*o.color;
}

fn clock_menu_wheel(o:Output)->vec4f {
 let scale=min(116.,camera.view.x*.22)/184.;
 let p=(o.pos.xy-vec2f(camera.view.x,0.))/scale;
 let r=length(p);let a=atan2(p.y,p.x)-train_angles(o.uv.x).w;
 let aa=.65/scale;
 let alpha=1.-smoothstep(-aa,aa,r-tooth_radius(31.28,32.,a));
 var color=o.color.rgb;
 let ring=1.-smoothstep(.65/scale-aa,.65/scale+aa,abs(r-34.*.59));
 color=mix(color,o.color.rgb*.34,ring);
 let hole_angle=round(a/(3.141592654/6.))*(3.141592654/6.);
 let hole=length(p-vec2f(cos(hole_angle+train_angles(o.uv.x).w),sin(hole_angle+train_angles(o.uv.x).w))*34.*.51);
 let body=max(1.-smoothstep(34.*.26-aa,34.*.26+aa,r),1.-smoothstep(34.*.055-aa,34.*.055+aa,hole));
 color=mix(color,vec3f(6.,11.,16.)/255.,body);
 return vec4f(color,alpha*o.color.a);
}

// Lancet outline extended to the outer end of the speed marks.
fn clock_original_hand(o:Output)->vec4f {
 let scale=min(116.,camera.view.x*.22)/184.;
 let q=(o.pos.xy-vec2f(camera.view.x,0.))/scale;
 let direction=vec2f(cos(o.uv.x),sin(o.uv.x));
 let p=vec2f(dot(q,direction),dot(q,vec2f(-direction.y,direction.x)));
 let tip=165.;
 var half_width=3.5;
 if p.x>110.11 {half_width=mix(1.5,0.,clamp((p.x-110.11)/(tip-110.11),0.,1.));}
 else if p.x>50.05 {half_width=mix(2.3,1.5,(p.x-50.05)/60.06);}
 else if p.x>31.46 {half_width=mix(3.5,2.3,(p.x-31.46)/18.59);}
 let sd=max(abs(p.y)-half_width,max(-p.x,p.x-tip));let aa=.65/scale;
 let edge=1.-smoothstep(1.4-aa,1.4+aa,sd);
 let fill=1.-smoothstep(-aa,aa,sd);
 var color=mix(vec3f(3.,5.,6.)/255.,o.color.rgb,fill);
 let line=length(p-vec2f(clamp(p.x,31.46,tip-14.3),0.));
 let light=(1.-smoothstep(max(.6/scale,1.)*.5-aa,max(.6/scale,1.)*.5+aa,line))*.9;
 color=mix(color,mix(o.color.rgb,vec3f(1.),.42),light);
 return vec4f(color,edge*.96);
}

// Original atlas and gold rim retained; only the interior glass transmits more light.
@fragment fn clock_face(o:Output)->@location(0) vec4f {
 var c=textureSample(atlas,atlas_sampler,o.uv)*o.color;
 let px=o.uv*1024.;
 if px.x<=232. && px.y<=232. {
  let r=length((px-vec2f(232.,0.))/232.);
  c.a*=mix(.62,1.,smoothstep(.68,.78,r));
 }
 return c;
}
