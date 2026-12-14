// Separate compute entry points share the map's DEM, land-cover, QWG and
// road functions. Only the forest compute layout binds these two buffers.
struct ForestInput {
    chunks: array<vec4u,4096>,
    mask: array<u32>,
};
struct ForestOutput {
    draws: array<LandscapeDraw,6>,
    rows: array<mat4x4f>,
};
@group(1) @binding(9) var<storage,read> grove_in: ForestInput;
@group(1) @binding(10) var<storage,read_write> grove_out: ForestOutput;

fn forest_clear(ll:vec2f, metres:vec2f, radius:f32)->bool {
    let bin=vec2u(clamp(floor((ll+vec2f(180.,90.))*4.),vec2f(0.),vec2f(1439.,719.)));
    let slot=bin.y*1440u+bin.x;
    let end=grove_in.mask[slot+1u];
    for(var i=grove_in.mask[slot];i<end;i+=4u) {
        let row=bitcast<vec4f>(vec4u(grove_in.mask[i],grove_in.mask[i+1u],grove_in.mask[i+2u],grove_in.mask[i+3u]));
        var delta=ll-row.xy;
        delta.x-=360.*round(delta.x/360.);
        var p=delta*metres;
        var clearance=row.z;
        if row.w>=-90. {
            let line=(row.zw-row.xy)*metres;
            p-=line*clamp(dot(p,line)/max(1.,dot(line,line)),0.,1.);
            clearance=55.;
        }
        if dot(p,p)<(radius+clearance)*(radius+clearance) {return false;}
    }
    return true;
}

fn forest_dry(ll:vec2f)->bool {
    // Unknown pages cannot admit a site while the map is panning.
    return (water_area(ll)&3u)==1u;
}

@compute @workgroup_size(8,8,1)
fn forest_select(@builtin(global_invocation_id) id:vec3u) {
    let chunk=grove_in.chunks[id.z];
    let cell=chunk.xy+id.xy;
    let seed=landscape_seed(cell);
    let mpp=view.viewport.z*EARTH;
    let lod=1.-smoothstep(125.,250.,mpp);
    // A stable rank per site gives nested subsets across distances. Limit
    // density at large resolutions before testing the more expensive masks.
    let area=view.viewport.x*view.viewport.y/max(.3,view.chart_origin.z);
    let density=min(.94,9100.*204.*204./(area*mpp*mpp));
    let rank=landscape_random(seed+12017u);
    if lod<=0. || rank>=density {return;}
    let jitter=vec2f(landscape_random(seed+59u),landscape_random(seed+83u));
    let ll=(vec2f(cell)+.12+.76*jitter)/vec2f(f32(chunk.z),98304.)*vec2f(360.,-180.)+vec2f(-180.,90.);
    let world=landscape_world(ll);
    let px=landscape_pixels(world);
    let screen=view.viewport.xy;
    if any(px<vec2f(-14.)) || any(px>screen+14.) {return;}
    let page=landscape_page(ll,7u,false);
    if page.fade<=0. || page.slot<0 || landscape_coverage(page)>.09 {return;}
    let height=landscape_elevation(page,vec2f(0.));
    if height>=max(450.,4200.-43.*abs(ll.y)) || height< -450. {return;}
    let grade=length(landscape_slope(page,ll.y,.83,7u));
    if grade>.75 {return;}
    let cover=landscape_material(page,1.,1.,false);
    if cover.snow>.07 || cover.urban>.12 || cover.forest<.26 {return;}
    let closure=woodland_structure(world);
    let cover_weight=smoothstep(.22,.89,cover.forest)*mix(.24,1.,smoothstep(.19,.72,closure))*(1.-smoothstep(.38,.79,grade));
    if landscape_random(seed+7891u)>cover_weight {return;}
    let historic=historic_surface_page(ll,0.);
    if historic.weight>.01 && landscape_habitat(cover,historic).unassigned<.88 {return;}
    // Keep the individual crowns legible at the two nearest scale marks.
    // Cap the geographic footprint as the density LOD takes over. 23 m
    // encloses even the diagonal of the largest tropical mesh bounds.
    let scale=mix(.46,.71,landscape_random(seed+811u))*min(mpp,68.);
    let radius=scale*23.;
    let metres=vec2f(max(.01,cos(radians(ll.y))),1.)*(PI*EARTH/180.);
    if !forest_clear(ll,metres,radius) || !forest_dry(ll) {return;}
    if field_road(ll,radius+22.).clearance<radius+21. {return;}
    for(var n=0u;n<16u;n++) {
        let angle=f32(n)*PI*.25+select(0.,PI*.125,n>=8u);
        let reach=radius*select(1.,.5,n>=8u);
        if !forest_dry(ll+reach*vec2f(cos(angle),sin(angle))/metres) {return;}
    }

    // Same climate transition weights as select_top3_biomes on the ground.
    let needles=landscape_conifers(ll.y,height);
    let rain=(1.-smoothstep(14.,28.,abs(ll.y)))*(1.-smoothstep(700.,1800.,height));
    let choice=landscape_random(seed+691u);
    let kind=select(select(0u,2u,choice<needles+rain*(1.-needles)),1u,choice<needles);
    let index=atomicAdd(&grove_out.draws[kind].count,1u);
    if index>=16384u {return;}

    // Project the local tangent frame to the same depth chart as the cities.
    let angle=2.*PI*landscape_random(seed+932u);
    let c=cos(angle);
    let s=sin(angle);
    let pitch=view.chart_origin.z;
    let tilt=sqrt(max(0.,1.-pitch*pitch));
    let inv=scale/(screen*mpp);
    let x=vec3f(2.*c*inv.x,2.*s*pitch*inv.y,s*tilt*inv.y*.25);
    let z=vec3f(2.*s*inv.x,-2.*c*pitch*inv.y,-c*tilt*inv.y*.25);
    let y=vec3f(0.,2.*tilt*inv.y,-pitch*inv.y*.25);
    let pos=vec3f(2.*px.x/screen.x-1.,1.-2.*px.y/screen.y,.5+(.5-px.y/screen.y)*tilt/(4.*pitch));
    let alpha=lod*(1.-smoothstep(.74,1.,rank/density));
    let tint=mix(.87,1.12,landscape_random(seed+301u));
    grove_out.rows[kind*16384u+index]=mat4x4f(vec4f(x,11.),vec4f(y,alpha),vec4f(z,11.),vec4f(pos,tint));
}

@compute @workgroup_size(3)
fn forest_finish(@builtin(local_invocation_index) kind:u32) {
    let count=min(16384u,atomicLoad(&grove_out.draws[kind].count));
    atomicStore(&grove_out.draws[kind].count,count);
    atomicStore(&grove_out.draws[kind+3u].count,count);
}
