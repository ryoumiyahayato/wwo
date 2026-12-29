@group(1) @binding(0) var drape:texture_2d<f32>;
@group(1) @binding(1) var drape_filter:sampler;
struct GroundPoint {
    @builtin(position) clip:vec4f,
    @location(0) uv:vec2f,
}

@vertex fn terrain_vertex(@builtin(vertex_index) index:u32)->GroundPoint {
    let cols=relief.cells.x;
    let cell=index/6u;
    let ij=vec2u(cell%cols,cell/cols)+array<vec2u,6>(
        vec2u(0,0),vec2u(1,0),vec2u(1,1),vec2u(1,1),vec2u(0,1),vec2u(0,0))[index%6u];
    let uv=vec2f(ij)/vec2f(relief.cells);
    let c=relief.chart.w;
    let z=.5+(.5-uv.y)*sqrt(max(0.,1.-c*c))/(4.*c);
    let p=vec3f(uv*vec2f(2.,-2.)+vec2f(-1.,1.),z)+vertical_offset(relief_vertex(ij));
    // Sub-metre depth allowance for coplanar footings and contact shadows.
    return GroundPoint(vec4f(p.xy,p.z+0.25/(4.*relief.chart.y*relief.chart.z),1.),uv);
}
@fragment fn terrain_color(input:GroundPoint)->@location(0) vec4f {
    return textureSample(drape,drape_filter,input.uv);
}

@group(2) @binding(0) var ground_stroke:texture_2d<f32>;
struct MarkedTerrain {
    @location(0) color:vec4f,
    @location(1) stroke:f32,
}

@fragment fn marked_terrain(input:GroundPoint)->MarkedTerrain {
    return MarkedTerrain(textureSample(drape,drape_filter,input.uv),
                         textureSample(ground_stroke,drape_filter,input.uv).r);
}
