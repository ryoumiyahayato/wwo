// Separate compute entry points share the map's DEM, land-cover, QWG and
// road functions. Only the forest compute layout binds these two buffers.
struct ForestInput {
    chunks: array<vec4u,4096>,
    mask: array<u32>,
};
struct ForestOutput {
    draws: array<LandscapeDraw,6>,
    padding: vec2u, // six 20-byte commands, then the first row at byte 128
    rows: array<array<f32,15>>,
};
@group(1) @binding(9) var<storage,read> grove_in: ForestInput;
@group(1) @binding(10) var<storage,read_write> grove_out: ForestOutput;

// Distance to the nearest fixed footprint, or negative on exclusion.
fn forest_margin(ll:vec2f, metres:vec2f, radius:f32)->f32 {
    var margin=1e6;
    let bin=vec2u(clamp(floor((ll+vec2f(180.,90.))*4.),vec2f(0.),vec2f(1439.,719.)));
    let slot=bin.y*1440u+bin.x;
    let group_index=(slot/32u)*2u;
    let bits=grove_in.mask[group_index];
    let bit=1u<<(slot%32u);
    if (bits&bit)==0u {return margin;}
    let range_index=grove_in.mask[group_index+1u]+countOneBits(bits&(bit-1u));
    let end=grove_in.mask[range_index+1u];
    for(var i=grove_in.mask[range_index];i<end;i+=4u) {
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
        if dot(p,p)<(radius+clearance)*(radius+clearance) {return -1.;}
        if row.w< -90. {margin=min(margin,length(p)-clearance);}
    }
    return margin;
}

fn forest_dry(ll:vec2f)->bool {
    // Unknown pages cannot admit a site while the map is panning.
    return (water_area(ll)&3u)==1u;
}

// Class 3 is inland water. Unknown and marine pages never seed groves.
fn inland_bank(ll:vec2f, metres:vec2f)->bool {
    for(var i=0u;i<4u;i++) {
        let dir=array<vec2f,4>(vec2f(1.,0.),vec2f(0.,1.),vec2f(-1.,0.),vec2f(0.,-1.));
        if (water_area(ll+dir[i]*1060./metres)&3u)==3u {return true;}
    }
    return false;
}

@compute @workgroup_size(8,8,1)
fn forest_select(@builtin(global_invocation_id) id:vec3u) {
    let chunk=grove_in.chunks[id.z];
    // 32x32 sites per 64x64 chunk. At the 2 km mark this is 1/4
    // of the source lattice (previously ~0.42 at 1280x720).
    let cell=chunk.xy/2u+id.xy;
    let seed=landscape_seed(cell);
    let mpp=view.viewport.z*EARTH;
    let lod=1.-smoothstep(240.,300.,mpp);
    let area=view.viewport.x*view.viewport.y/max(.3,view.chart_origin.z);
    let model=smoothstep(25.5,62.5,mpp);
    let budget=mix(5460.,10000.,model)*(1.-.48*smoothstep(85.,245.,mpp));
    let density=min(1.,budget*408.*408./(area*mpp*mpp));
    // Reject cheap candidates first. Independent ranks avoid the repeating
    // diagonals of the old 8x8 ordering. Reserve more sites at minimum mpp.
    let rank=landscape_random(seed+12017u);
    let limit=min(1.,density*mix(1.85,1.42,model));
    if lod<=0. || rank>=limit {return;}
    let jitter=vec2f(landscape_random(seed+59u),landscape_random(seed+83u));
    let ll=(vec2f(cell)+.025+.95*jitter)/vec2f(f32(chunk.z/2u),49152.)*vec2f(360.,-180.)+vec2f(-180.,90.);
    let world=landscape_world(ll);
    let px=landscape_pixels(world);
    let screen=view.viewport.xy;
    if any(px<vec2f(-32.)) || any(px>screen+32.) {return;}
    let pattern=forest_patch(world);
    let packing=forest_packing(pattern);
    var cutoff=limit*packing*mix(.62,1.,packing);
    // Reuse the original rank. Only the lowest eight percent of the
    // existing budget may reach cover lookup through a sparse patch.
    let reserve=limit*forest_reserve(pattern,mpp);
    if rank>=max(cutoff,reserve) {return;}
    // At 20 km the atlas can select Z6 for the entire view. Its cover
    // and elevation must use the same physical texel size for slope tests.
    if view.map_style.z<6. {return;}
    let level=min(7u,u32(view.map_style.z));
    let page=landscape_page(ll,level,true);
    if page.fade<=0. || page.slot<0 {return;}
    let height=landscape_elevation(page,vec2f(0.));
    if height< -450. || height>5200. {return;}
    let slope=landscape_slope(page,ll.y,.83,level);
    let grade=length(slope);
    if grade>.75 {return;}
    let cover=rural_cover(landscape_material(page,1.,1.,false),grade,height,0.);
    let site=habitat_at(ll,height,grade,cover);
    let lower=rank>=cutoff;
    var interior_cutoff=cutoff;
    if reserve>cutoff && cover.crop+cover.urban+cover.bare+cover.snow+cover.damp<=0. {
        interior_cutoff=max(cutoff,reserve*humid_interior(cover,site,grade,height));
    }
    if rank>=interior_cutoff {return;}
    // Cold continental annual means can put the estimated tree line at
    // sea level. Trust mapped boreal forest on low ground below permanent ice.
    let boreal=smoothstep(52.,58.,abs(ll.y))*smoothstep(.40,.80,cover.forest);
    let treeline=max(site.treeline,boreal*min(1050.,site.permanent-400.));
    if cover.snow>.07 || cover.urban>.12 || height>=treeline
        || height>=site.permanent {return;}
    let metres=vec2f(max(.01,cos(radians(ll.y))),1.)*(PI*EARTH/180.);
    let plain=grade<.105 && height<1700.;
    let bank=plain && mpp<145. && inland_bank(ll,metres);
    if lower && bank {return;}
    // CRU moisture is regional. A green shore pixel need not itself
    // be classified as sand to carry a palm grove.
    let palm=bank && site.moisture-.25*cover.damp<.23 && abs(ll.y)<36.;
    if !palm && (site.desert*site.sand>.62 || (!bank && landscape_coverage(page)>.09)) {return;}
    let fringe=1.-smoothstep(treeline-440.,treeline,height);
    let closure=woodland_structure(world);
    let sparse=site.savanna*smoothstep(.09,.57,cover.grass+cover.shrub);
    let woodland=smoothstep(.14,.82,cover.forest)*mix(.34,1.,smoothstep(.19,.72,closure));
    let farm=historical_farm(ll,cover,grade,height,mpp);
    if lower && farm>0. {return;}
    // Fade through one continuous rank interval, including the original
    // sites where a thin group becomes part of a larger stand.
    if !bank && farm<=0. {cutoff=interior_cutoff;}
    let cultivated=farm>.5;
    // Break open woodland into stands on two scales. Opposing DEM taps
    // from landscape_slope distinguish gullies from inclined hillsides.
    let hollow=smoothstep(2.,20.,valley_height-height)*(1.-smoothstep(.06,.22,grade));
    let moisture=max(cover.damp,hollow);
    let grove=smoothstep(.60,.77,.74*woodland_structure(world*.19)+.26*closure+.19*moisture);
    let openWood=site.heat*(1.-smoothstep(.52,.77,site.moisture));
    let closed=woodland*woodland_retention(openWood,site.desert,grove);
    let wild=max(closed*mix(.94,.012,farm),
        sparse*(.014+.91*grove)*mix(1.,.04,farm));
    let chance=landscape_random(seed+7891u);
    if !bank && !cultivated && chance>wild {return;}

    // Each cold mesh already groups several trees. As nearby sites
    // coalesce, widen the footprint faster than the vertical silhouette.
    let alpine=height>=1600.;
    let pine=abs(ll.y)>55. || alpine || landscape_random(seed+691u)<landscape_conifers(ll.y,height);
    let solitary=!bank && !cultivated && sparse>.05 && grove<.18 && woodland<.3;
    let tropical=abs(ll.y)<23.5 && !alpine;
    let broadleaf=solitary || tropical || openWood>.58;
    let mixed=tropical && sparse<.3 && landscape_random(seed+327u)<.24;
    let kind=select(select(0u,1u,pine && !broadleaf),2u,palm || (mixed && !solitary));
    let variation=mix(.58,1.26,landscape_random(seed+811u))*mix(.71,1.24,pattern.y);
    let natural=mix(mix(16.,30.,site.moisture),7.5,max(sparse,1.-fringe));
    // Fold the mean canopy area of culled neighbours into surviving
    // stands. A single representative covers at most four lattice cells.
    // Isolated palms and shelter belts keep their own footprint.
    let represented=1.+min(3.,1./density-1.)*woodland*model;
    let breadth=select((490.+410.*packing)*sqrt(represented),1040.,palm);
    let unit=vec3f(2.899,3.51,3.274)[kind];
    // At closer stops a grove still represents a stand. Keep
    // at least its 5 km screen footprint down to minimum mpp.
    let stand=min(mpp/62.5,1.)*(1.-.35*smoothstep(86.,260.,mpp));
    let scale=mix(natural/unit,breadth/3.7,stand)*variation;
    // The same stand field drives the underpainting. The fringe has
    // shorter, more open crowns than the sheltered centre. Keep the
    // footprint used for road, water and historic-site clearances.
    let depth=smoothstep(.29,.82,.57*pattern.y+.43*closure);
    // A grouped mesh stands for many crowns. Keep its feet in place,
    // compress the silhouette on exposed slopes and vary the upper line
    // with shelter. Avoid stretching slender tropical stands into spires.
    let shelter=clamp(.65*depth+.35*packing-.35*smoothstep(.12,.49,grade),0.,1.);
    // Keep low, scattered trees distinct from closed moist woodland
    // within the same mesh class. Never change the selected species,
    // the root position or the radius used to clear the stand.
    let moist=smoothstep(.36,.78,site.moisture+.14*cover.damp);
    let closure_light=clamp(.56*woodland+.28*depth+.16*packing,0.,1.);
    // Close the upper canopy inside accepted moist groups without
    // changing the population, horizontal radius or clearance tests.
    let dense=moist_canopy(site.heat,site.moisture,cover.forest,packing)
        *(1.-smoothstep(80.,125.,mpp))*(1.-smoothstep(.035,.17,grade))
        *(1.-smoothstep(800.,1700.,height))*(1.-farm);
    let canopy=mix(moist*closure_light,1.,.63*dense)*(1.-.65*sparse);
    let profile=mix(vec3f(.68,.65,.53),vec3f(1.,.93,.83),shelter)[kind]
        *mix(.77,1.24,canopy);
    let crown_height=select((411.+156.*woodland)*mix(.67,1.12,depth)*profile,858.,palm);
    let rise=mix(natural,crown_height,stand)*variation/unit*mix(.65,1.,packing)
        *mix(.83,1.14,landscape_random(seed+843u));
    let radius=scale*2.;
    let margin=forest_margin(ll,metres,radius);
    if margin<0. {return;}
    let belt=select(0.,.83,bank || (cultivated && margin<950.))*(1.-smoothstep(90.,145.,mpp));
    if chance>max(wild,belt)*fringe*(1.-smoothstep(.38,.75,grade)) {return;}
    let historic=historic_surface_page(ll,0.);
    if historic.weight>.01 && landscape_habitat(cover,historic).unassigned<.88 {return;}
    if !forest_dry(ll) {return;}
    if field_road(ll,radius+22.).clearance<radius+21. {return;}
    for(var n=0u;n<16u;n++) {
        let angle=f32(n)*PI*.25+select(0.,PI*.125,n>=8u);
        let reach=radius*select(1.,.5,n>=8u);
        if !forest_dry(ll+reach*vec2f(cos(angle),sin(angle))/metres) {return;}
    }

    let phase=local_season(ll.y);
    let leaf=select(phase,1.,tropical || openWood>.58);
    let foliage=select(select(select(leaf,-f32(kind),kind!=0u),-3.,palm),-4.,solitary);
    let cap=smoothstep(site.snowline-140.,site.snowline+330.,height);
    let frost=winter_snow(ll.y,height,phase)*(.29+.56*site.moisture);
    let snow=max(cap,frost*.72)*(.68+.23*pattern.y)*(1.-.27*smoothstep(.22,.59,grade));
    let index=atomicAdd(&grove_out.draws[kind].count,1u);
    if index>=16384u {return;}

    // Project the local tangent frame to the same depth chart as the cities.
    let angle=2.*PI*landscape_random(seed+932u);
    let c=cos(angle);
    let s=sin(angle);
    let pitch=view.chart_origin.z;
    let tilt=sqrt(max(0.,1.-pitch*pitch));
    // The humid forest floor already carries the shade of culled crowns.
    // Keep the full clearance envelope above, but give the drawn stand
    // only a small share of their extra area. Retain the same distance
    // falloff beyond the point where stand reaches its full size.
    var drawn_scale=scale;
    if !solitary && !palm && !bank && !cultivated && belt==0. && represented>1. {
        let interior=humid_interior(cover,site,grade,height)
            *(1.-smoothstep(0.,.05,cover.crop+cover.urban+cover.bare+cover.snow+cover.damp+farm));
        let joined=interior*smoothstep(.19,.41,pattern.x);
        let visible_area=1.+(represented-1.)*mix(1.,.10,joined);
        drawn_scale=mix(natural/unit,breadth*sqrt(visible_area/represented)/3.7,stand)*variation;
    }
    let inv=drawn_scale/(screen*mpp);
    let x=vec3f(2.*c*inv.x,2.*s*pitch*inv.y,s*tilt*inv.y*.25);
    let z=vec3f(2.*s*inv.x,-2.*c*pitch*inv.y,-c*tilt*inv.y*.25);
    let y=vec3f(0.,2.*tilt,-pitch*.25)*(rise/(screen.y*mpp));
    let pos=vec3f(2.*px.x/screen.x-1.,1.-2.*px.y/screen.y,.5+(.5-px.y/screen.y)*tilt/(4.*pitch));
    let distance_fade=(1.-.69*smoothstep(43.,140.,mpp)-.095*cap)*(1.-.31*snow)
        *mix(.55,1.,packing)*mix(.72,1.,depth);
    let alpha=page.fade*lod*distance_fade*smoothstep(0.,max(1.,.22*radius),margin-radius)*(1.-smoothstep(.86,1.,rank/cutoff)*smoothstep(25.5,38.,mpp));
    let tint=mix(.90,1.06,landscape_random(seed+301u))+.13*(depth-.5);
    let origin=pos-y*.055;
    // tint also seeds each tree's transform. Keep it independent of the
    // DEM. Store 16 canopy bands and 65 exposure bands in the integral
    // part of the streamed row. Retain the fractional snow amount.
    // The existing opposing DEM taps also identify sheltered valley
    // floors where a nearly level tangent alone would give full light.
    let aspect=clamp(-dot(slope,LANDSCAPE_SUN.xy)*4.6-.46*hollow,-1.,1.);
    let coat=2.*(65.*round(15.*canopy)+round(32.*aspect))+snow;
    grove_out.rows[kind*16384u+index]=array<f32,15>(x.x,x.y,x.z,foliage,y.y,y.z,alpha,
        z.x,z.y,z.z,coat,origin.x,origin.y,origin.z,-tint);
}

@compute @workgroup_size(4)
fn forest_finish(@builtin(local_invocation_index) kind:u32) {
    if kind>=3u {return;}
    let count=min(16384u,atomicLoad(&grove_out.draws[kind].count));
    atomicStore(&grove_out.draws[kind].count,count);
    atomicStore(&grove_out.draws[kind+3u].count,count);
}
