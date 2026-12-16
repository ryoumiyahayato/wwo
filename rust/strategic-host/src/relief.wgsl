// Ground and every instance use the same piecewise-linear surface in metres.
// The final element is the map focus datum, independent of grid resolution.
struct HeightGrid {
    chart: vec4f,
    cells: vec2u,
    pad: vec2u,
    metres: array<f32>,
}
@group(1) @binding(11) var<storage,read_write> dem_grid: HeightGrid;

// Reconstruct geometry with the same cubic DEM basis as closeup_form.
// The 4x4 footprint fits within the tile gutter even at the date line.
fn relief_sample(page:LandscapePage)->f32 {
    let t=fract(page.texel-.5);
    return max(0.,dot(cover_spline(t.x),height_stencil(page)*cover_spline(t.y)));
}

fn ground_metres(pixel:vec2f)->f32 {
    let world=near_world(pixel);
    let layers=landscape_layers(degrees(vec2f(atan2(world.x,world.z),atan2(world.y,length(world.xz)))));
    var h=0.;
    if layers.fine.weight>.001 {
        h+=layers.fine.weight*relief_sample(layers.fine.page);
    }
    if layers.regional.weight>.001 {
        h+=layers.regional.weight*relief_sample(layers.regional.page);
    }
    if layers.parent.weight>.001 {
        h+=layers.parent.weight*relief_sample(layers.parent.page);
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
