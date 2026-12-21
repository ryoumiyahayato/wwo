// First and last miter vectors meet exactly at each shared section.
// Towers have identical vectors at both ends.
@vertex
fn frontier_vertex(@location(0) p:vec3f, @location(1) n:vec3f, @location(2) color:vec4f,
    @location(3) x:vec4f, @location(4) y:vec4f, @location(5) z:vec4f,
    @location(6) origin:vec4f) -> InstanceOut {
    // y.x is unused by the vertical axis. Zero marks a tower, negative a
    // Roman course, positive the Ming course's metres per screen pixel.
    var across=x.xyz;
    var center=origin.xyz+z.xyz*p.z;
    var direction=z.xy;
    var height=p.y;
    if y.x!=0. {
        across=mix(x.xyz,vec3f(x.w,y.w,z.w),p.z);
        center=mix(origin.xyz,z.xyz,p.z);
        direction=z.xy-origin.xy;
        // The four battlements per 360 m span become subpixel below
        // two pixels per period. Converge on their mean silhouette.
        if y.x>0. && p.y>=1. {
            height=mix(p.y,1.08,smoothstep(30.,58.,y.x));
        }
    }
    let foot=center+across*p.x;
    let point=foot+floor_offset(foot.xy)+vec3f(0.,y.yz)*height;
    let along=normalize(direction);
    let sun=dot(n,vec3f(dot(normalize(across.xy),vec2f(-.53,.43)),.76,dot(along,vec2f(-.53,.43))));
    let light=(.43+.75*max(0.,sun))*mix(.34,1.,smoothstep(.0,1.2,height));
    return InstanceOut(vec4f(point,1.),vec4f(color.rgb*light,color.a*origin.w),1.,height);
}

@fragment
fn frontier(input:InstanceOut)->@location(0) vec4f {
    return encode(input);
}
