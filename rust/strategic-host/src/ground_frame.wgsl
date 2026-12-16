struct ReliefGrid {
    chart: vec4f, // width, height, metres/pixel, pitch cosine
    cells: vec2u,
    pad: vec2u,
    metres: array<f32>,
}
@group(0) @binding(2) var<storage,read> relief: ReliefGrid;

fn relief_vertex(ij:vec2u)->f32 {
    let n=relief.cells;
    let stride=n.x+1u;
    let h=relief.metres[ij.y*stride+ij.x]-relief.metres[stride*(n.y+1u)];
    // A hard clamp to the available row margin turns every clipped slope
    // into the same screen-space ramp. Bound the projected displacement
    // smoothly, using the same surface for the drape and model footings.
    let uv=vec2f(ij)/vec2f(n);
    let edge=min(uv,1.-uv);
    let inset=smoothstep(vec2f(0.),vec2f(.19,.33),edge);
    let span=.060*relief.chart.y*relief.chart.z;
    let gain=mix(.48,1.,smoothstep(.64,.97,relief.chart.w));
    let rise=h*gain;
    let bounded=rise*inverseSqrt(1.+(rise/span)*(rise/span));
    return bounded*inset.y*mix(.53,1.,inset.x);
}

fn vertical_offset(h:f32)->vec3f {
    let c=relief.chart.w;
    return vec3f(0.,2.*sqrt(max(0.,1.-c*c)),-.25*c)*(h/(relief.chart.y*relief.chart.z));
}

fn floor_offset(clip:vec2f)->vec3f {
    let n=relief.cells;
    if n.x==0u {return vec3f(0.);}
    let uv=clamp(clip*vec2f(.5,-.5)+.5,vec2f(0.),vec2f(1.))*vec2f(n);
    let cell=min(vec2u(uv),n-1u);
    let f=uv-vec2f(cell);
    let lo=relief_vertex(cell);
    let hi=relief_vertex(cell+1u);
    let mid=relief_vertex(cell+select(vec2u(0,1),vec2u(1,0),f.x>f.y));
    return vertical_offset(lo*(1.-max(f.x,f.y))+mid*abs(f.x-f.y)+hi*min(f.x,f.y));
}
