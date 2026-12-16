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

// A change in height dh moves a vertex sin(pitch)*dh/mpp pixels vertically.
// Bound the two derivatives of that displacement, not the elevation itself.
// Each invocation owns a disjoint line. Project columns first, then rows:
// min/max on rows preserves the column bound and both fixed end rows.
fn limit_drape(start:u32,stride:u32,count:u32,span:f32,column:bool) {
    let chart=dem_grid.chart;
    let sine=sqrt(max(.000001,1.-chart.w*chart.w));
    let step=span/f32(count)*chart.z/sine;
    let delta=step*select(.50,.42,column);
    let datum=dem_grid.metres[(dem_grid.cells.x+1u)*(dem_grid.cells.y+1u)];
    if column {
        // The chart has no offscreen colour. Ease the displacement into
        // the available margin without the crease of a hard height clamp.
        for(var i=0u;i<=count;i++) {
            let k=start+i*stride;
            let h=dem_grid.metres[k]-datum;
            let edge=f32(min(i,count-i))*step;
            let t=clamp(edge/max(1.,4.*abs(h)),0.,1.);
            dem_grid.metres[k]=datum+h*t*(2.-t);
        }
    }
    var prev=dem_grid.metres[start];
    for(var i=1u;i<=count;i++) {
        let k=start+i*stride;
        let h=clamp(dem_grid.metres[k],prev-delta,prev+delta);
        prev=select(h,datum,column && i==count);
        dem_grid.metres[k]=prev;
    }
    for(var i=count;i>0u;i--) {
        let k=start+(i-1u)*stride;
        prev=clamp(dem_grid.metres[k],prev-delta,prev+delta);
        dem_grid.metres[k]=prev;
    }
}

@compute @workgroup_size(64)
fn limit_columns(@builtin(global_invocation_id) id:vec3u) {
    let n=dem_grid.cells;
    if id.x<=n.x {limit_drape(id.x,n.x+1u,n.y,dem_grid.chart.y,true);}
}
@compute @workgroup_size(64)
fn limit_rows(@builtin(global_invocation_id) id:vec3u) {
    let n=dem_grid.cells;
    if id.x<=n.y {limit_drape(id.x*(n.x+1u),1u,n.x,dem_grid.chart.x,false);}
}
