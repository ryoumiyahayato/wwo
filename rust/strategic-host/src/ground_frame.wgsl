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
    // Height moves a vertex only vertically. Keep the same relief gain
    // across the entire row, including both side edges of a wide viewport.
    let height_m=relief.chart.y*relief.chart.z;
    let span=.060*height_m;
    let gain=mix(.48,1.,smoothstep(.64,.97,relief.chart.w));
    let rise=h*gain;
    let bounded=rise*inverseSqrt(1.+(rise/span)*(rise/span));

    // Outward motion is clipped by the viewport. Only motion *away* from
    // a rim can uncover it. Limit that displacement to a fraction of the
    // distance from that rim. The transition grows with projected relief,
    // so a low plain no longer bends over a fixed third of the screen.
    let y=f32(ij.y)/f32(n.y);
    let margin=select(y,1.-y,bounded>0.)*height_m*.40;
    let projected2=bounded*bounded*max(0.,1.-relief.chart.w*relief.chart.w);
    return bounded*margin*inverseSqrt(max(1e-8,margin*margin+projected2));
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
