// Ground and every instance use the same piecewise-linear surface in metres.
// The final element is the map focus datum, independent of grid resolution.
struct HeightGrid {
    chart: vec4f,
    cells: vec2u,
    pad: vec2u,
    metres: array<f32>,
}
@group(1) @binding(11) var<storage,read_write> dem_grid: HeightGrid;

fn ground_metres(pixel:vec2f)->f32 {
    let world=near_world(pixel);
    let layers=landscape_layers(degrees(vec2f(atan2(world.x,world.z),atan2(world.y,length(world.xz)))));
    var h=0.;
    if layers.fine.weight>.001 {
        h+=layers.fine.weight*max(0.,landscape_elevation(layers.fine.page,vec2f(0.)));
    }
    if layers.regional.weight>.001 {
        h+=layers.regional.weight*max(0.,landscape_elevation(layers.regional.page,vec2f(0.)));
    }
    if layers.parent.weight>.001 {
        h+=layers.parent.weight*max(0.,landscape_elevation(layers.parent.page,vec2f(0.)));
    }
    return h;
}

@compute @workgroup_size(8,8)
fn sample_relief(@builtin(global_invocation_id) id:vec3u) {
    let n=dem_grid.cells;
    if any(id.xy>n) {return;}
    let stride=n.x+1u;
    dem_grid.metres[id.y*stride+id.x]=ground_metres(vec2f(id.xy)/vec2f(n)*dem_grid.chart.xy);
    if all(id.xy==vec2u(0)) {
        dem_grid.metres[stride*(n.y+1u)]=ground_metres(dem_grid.chart.xy*.5);
    }
}
