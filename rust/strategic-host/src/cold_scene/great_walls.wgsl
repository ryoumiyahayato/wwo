// First and last miter vectors meet exactly at each shared section.
// Towers have identical vectors at both ends.
@vertex
fn frontier_vertex(@location(0) p:vec3f, @location(1) n:vec3f, @location(2) color:vec4f,
    @location(3) x:vec4f, @location(4) y:vec4f, @location(5) z:vec4f,
    @location(6) origin:vec4f) -> InstanceOut {
    let across=mix(x.xyz,vec3f(x.w,y.w,z.w),p.z);
    let foot=origin.xyz+across*p.x+z.xyz*p.z;
    let point=foot+floor_offset(foot.xy)+y.xyz*p.y;
    let along=normalize(z.xy);
    let sun=dot(n,vec3f(dot(normalize(across.xy),vec2f(-.53,.43)),.76,dot(along,vec2f(-.53,.43))));
    let light=(.43+.75*max(0.,sun))*mix(.34,1.,smoothstep(.0,1.2,p.y));
    return InstanceOut(vec4f(point,1.),vec4f(color.rgb*light,color.a*origin.w),1.,p.y);
}

@fragment
fn frontier(input:InstanceOut)->@location(0) vec4f {
    return encode(input);
}
