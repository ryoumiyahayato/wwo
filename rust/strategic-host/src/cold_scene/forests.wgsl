// Separate compute entry points share the map's DEM, land-cover, QWG and
// road functions. Only the forest compute layout binds these two buffers.
struct ForestInput {
    chunks: array<vec4u,4096>,
    mask: array<u32>,
};
struct ForestOutput {
    draws: array<LandscapeDraw,10>,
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

// January 1 = 0. Shift six calendar months before evaluating southern sites.
// Centres are mid-April, July, October and January in the local year.
fn local_season(lat:f32)->f32 {
    return fract((view.north.w+select(0.,6.,lat<0.)+8.5)/12.)*4.;
}

fn winter_snow(lat:f32,height:f32,phase:f32)->f32 {
    if abs(lat)<23.5 {return 0.;}
    let winter=1.-smoothstep(.24,.50,abs(phase-3.));
    return winter*smoothstep(36.,58.,abs(lat)+.011*max(0.,height));
}

// P77's displayed land corridors can depart from the network centreline.
fn clear_of_corridors(ll:vec2f,metres:vec2f,root:u32)->bool {
    let list=corridor_list(ll,root);
    if list==0u {return true;}
    for(var i=0u;i<city_water[root+list];i++) {
        let run=city_water[root+list+1u+i];
        var p=root+(run&0x3fffffu);
        let end=p+3u*(run>>22u);
        var a=(town_point(p)-ll)*metres;
        for(;p<end;p+=3u) {
            let b=(town_point(p+3u)-ll)*metres;
            let dir=b-a;
            let d=a-dir*clamp(dot(a,dir)/max(.001,dot(dir,dir)),-1.,0.);
            if dot(d,d)<330.*330. {return false;}
            a=b;
        }
    }
    return true;
}

@compute @workgroup_size(8,8,1)
fn farm_select(@builtin(global_invocation_id) id:vec3u) {
    let chunk=grove_in.chunks[id.z];
    let cell=chunk.xy/2u+id.xy;
    let ll=(vec2f(cell)+.5)/vec2f(f32(chunk.z/2u),49152.)*vec2f(360.,-180.)+vec2f(-180.,90.);
    let world=landscape_world(ll);
    let px=landscape_pixels(world);
    let screen=view.viewport.xy;
    let mpp=view.viewport.z*EARTH;
    let margin=300./mpp;
    if any(px<vec2f(-margin)) || any(px>screen+margin) {return;}
    let root=city_water[arrayLength(&city_water)-4u];
    let bits=hyde_use(ll,root);
    if bits==0u {return;}
    let seed=landscape_seed(cell);
    let intensity=f32(bits&7u)/7.;
    let pitch=view.chart_origin.z;
    let capacity=min(1.,7400.*407.*407.*pitch/(screen.x*screen.y*mpp*mpp));
    let rank=landscape_random(seed+917u);
    let share=min(capacity,.91*intensity*intensity);
    if rank>=share {return;}
    let page=landscape_page(ll,7u,false);
    if page.fade<=0. || page.slot<0 || landscape_coverage(page)>.09 {return;}
    let cover=landscape_material(page,1.,1.,false);
    if cover.forest>=.26 || cover.urban>.18 || cover.snow>.07 {return;}
    let slope=landscape_slope(page,ll.y,.83,7u);
    let terrace=ll.x>=-10. && ll.x<48. && ll.y>29. && ll.y<45.;
    if length(slope)>select(.085,.15,terrace) {return;}
    let metres=vec2f(max(.01,cos(radians(ll.y))),1.)*(PI*EARTH/180.);
    if !forest_clear(ll,metres,285.) || field_road(ll,310.).clearance<305. {return;}
    if !clear_of_corridors(ll,metres,root) {return;}
    if landscape_habitat(cover,historic_surface_page(ll,0.)).unassigned<.88 {return;}
    for(var j=-2;j<=2;j++) {
        for(var i=-2;i<=2;i++) {
            if !forest_dry(ll+vec2f(f32(i),f32(j))*100./metres) {return;}
        }
    }
    let rice=(bits&8u)!=0u || (ll.x>=95. && ll.x<150. && ll.y>17. && ll.y<56.);
    let america=ll.x< -32. && ll.x> -170.;
    let kind=select(select(select(0u,3u,terrace),2u,america),1u,rice);
    let index=atomicAdd(&grove_out.draws[6u+kind].count,1u);
    if index>=8192u {return;}
    let phase=local_season(ll.y);
    let height=landscape_elevation(page,vec2f(0.));
    let snow=winter_snow(ll.y,height,phase);
    // Stagger two tropical growth cycles, staying within the green poses.
    let cycle=1.+.34*sin(PI*(phase+2.*landscape_random(seed+991u)));
    let state=select(phase,cycle,abs(ll.y)<23.5);
    let tilt=sqrt(max(0.,1.-pitch*pitch));
    let inv=1./(screen*mpp);
    let up=vec3f(0.,2.*tilt*inv.y,-pitch*inv.y*.25);
    let right=vec3f(2.*inv.x,0.,0.);
    let ahead=vec3f(0.,2.*pitch*inv.y,tilt*inv.y*.25);
    let east=vec3f(cos(radians(ll.x)),0.,-sin(radians(ll.x)));
    let e=dot(east,view.chart_east.xyz);
    let n=dot(east,view.chart_north.xyz);
    let x=right*e+ahead*n+up*slope.x;
    let z=right*n-ahead*e-up*slope.y;
    let swap=landscape_random(landscape_seed(cell/3u)+271u)>.5;
    let sign_x=select(-1.,1.,landscape_random(seed+109u)<.5);
    let pos=vec3f(2.*px.x/screen.x-1.,1.-2.*px.y/screen.y,.5+(.5-px.y/screen.y)*tilt/(4.*pitch));
    let alpha=(1.-smoothstep(45.,62.5,mpp))*(1.-smoothstep(.92,1.,rank/capacity));
    let tint=.80+.19*landscape_random(seed+551u);
    grove_out.rows[49152u+kind*8192u+index]=mat4x4f(vec4f(sign_x*select(x,z,swap),state),
        vec4f(up,alpha),vec4f(sign_x*select(z,-x,swap),snow),vec4f(pos,tint));
}

@compute @workgroup_size(8,8,1)
fn forest_select(@builtin(global_invocation_id) id:vec3u) {
    let chunk=grove_in.chunks[id.z];
    // 32x32 sites per 64x64 chunk. At the 2 km mark this is 1/4
    // of the source lattice (previously ~0.42 at 1280x720).
    let cell=chunk.xy/2u+id.xy;
    let seed=landscape_seed(cell);
    let mpp=view.viewport.z*EARTH;
    let lod=1.-smoothstep(205.,250.,mpp);
    let area=view.viewport.x*view.viewport.y/max(.3,view.chart_origin.z);
    let density=min(1.,5460.*408.*408./(area*mpp*mpp));
    // Rank one site in each quadrant first, retaining even spacing as
    // density falls. No mesh or page requests are generated by this LOD.
    let bits=(cell.x ^ cell.y) & 7u;
    let order=((bits&1u)<<5u)|((cell.y&1u)<<4u)|((bits&2u)<<2u)
             |((cell.y&2u)<<1u)|((bits&4u)>>1u)|((cell.y&4u)>>2u);
    let rank=(f32(order)+landscape_random(seed+12017u))/64.;
    if lod<=0. || rank>=density {return;}
    let jitter=vec2f(landscape_random(seed+59u),landscape_random(seed+83u));
    let ll=(vec2f(cell)+.36+.28*jitter)/vec2f(f32(chunk.z/2u),49152.)*vec2f(360.,-180.)+vec2f(-180.,90.);
    let world=landscape_world(ll);
    let px=landscape_pixels(world);
    let screen=view.viewport.xy;
    if any(px<vec2f(-32.)) || any(px>screen+32.) {return;}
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
    // Mean crown diameter is 3.2 local units. Target 17.5% overlap
    // before the independent scale jitter; stop growth past 5 km.
    let spacing=min(1020.,408.*inverseSqrt(density));
    let scale=spacing/(.825*3.2*1.05)*mix(.85,1.25,landscape_random(seed+811u));
    let radius=scale*1.9;
    let metres=vec2f(max(.01,cos(radians(ll.y))),1.)*(PI*EARTH/180.);
    if !forest_clear(ll,metres,radius) || !forest_dry(ll) {return;}
    if field_road(ll,radius+22.).clearance<radius+21. {return;}
    for(var n=0u;n<16u;n++) {
        let angle=f32(n)*PI*.25+select(0.,PI*.125,n>=8u);
        let reach=radius*select(1.,.5,n>=8u);
        if !forest_dry(ll+reach*vec2f(cos(angle),sin(angle))/metres) {return;}
    }

    let alpine=height>=1600.;
    let pine=abs(ll.y)>55. || alpine || landscape_random(seed+691u)<landscape_conifers(ll.y,height);
    let kind=select(select(0u,1u,pine),2u,abs(ll.y)<23.5 && !alpine);
    let phase=local_season(ll.y);
    let foliage=select(phase,-f32(kind),kind!=0u);
    let snow=winter_snow(ll.y,height,phase);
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
    let alpha=lod*(1.-smoothstep(.92,1.,rank/density)*smoothstep(25.5,38.,mpp));
    let tint=mix(.87,1.12,landscape_random(seed+301u));
    grove_out.rows[kind*16384u+index]=mat4x4f(vec4f(x,foliage),vec4f(y,alpha),vec4f(z,snow),vec4f(pos-y*.055,-tint));
}

@compute @workgroup_size(4)
fn forest_finish(@builtin(local_invocation_index) kind:u32) {
    let fields=min(8192u,atomicLoad(&grove_out.draws[6u+kind].count));
    atomicStore(&grove_out.draws[6u+kind].count,fields);
    if kind>=3u {return;}
    let count=min(16384u,atomicLoad(&grove_out.draws[kind].count));
    atomicStore(&grove_out.draws[kind].count,count);
    atomicStore(&grove_out.draws[kind+3u].count,count);
}
