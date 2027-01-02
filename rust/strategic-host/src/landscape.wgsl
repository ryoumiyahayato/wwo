// Landscape data follows the color QPK grid, including its four-sample border.
struct LandscapePage {
    texel: vec2f,
    slot: i32,
    regional_slot: i32,
    fade: f32,
    regional_fade: f32,
};

fn landscape_page(ll: vec2f, level: u32, at_surface: bool) -> LandscapePage {
    let uv = natural_uv(ll);
    let rows = 1i << level;
    let position = uv * vec2f(f32(rows*2), f32(rows));
    let cell = vec2i(position);
    let entry = textureLoad(terrain_index, cell+vec2i(0,rows-1), 0);
    let index = entry.r;
    let q = fract(position);
    var fade = f32(index >> 24u) / 255.;
    if at_surface && view.chart_origin.w <= .5 {
        // Instance preparation can see a decoded page early. At the surface,
        // both the color and relief must be visible at this point.
        let color_fade=f32((index>>16u)&255u)/255.;
        fade=page_coverage(cell,q,rows,24u,min(fade,color_fade));
    }
    let regional_slot=i32((index >> 9u) & 127u) - 1;
    var regional_fade=select(0.,1.,regional_slot>=0);
    if at_surface && view.chart_origin.w <= .5 {
        regional_fade=page_coverage(cell,q,rows,32u,min(f32(entry.g&255u)/255.,fade));
    }
    return LandscapePage(q * 256. + 4., i32(index & 511u) - 1, regional_slot, fade, regional_fade);
}

fn landscape_height_texel(at:vec2i,slot:i32)->f32 {
    let p=page_origin(slot)+clamp(at,vec2i(0),vec2i(263));
    let layer=3*(slot>>4u);
    let rg=vec2f(textureLoad(landscape_data,p,layer,0).r,textureLoad(landscape_data,p,layer+1,0).r);
    return dot(round(rg*255.),vec2f(1.,256.))-32768.;
}

fn landscape_elevation(page: LandscapePage, offset: vec2f) -> f32 {
    // Filter decoded metres, not separately quantized bytes across a carry.
    let position=page.texel+offset-.5;
    let at=vec2i(floor(position));
    let f=fract(position);
    let top=mix(landscape_height_texel(at,page.slot),landscape_height_texel(at+vec2i(1,0),page.slot),f.x);
    let bottom=mix(landscape_height_texel(at+vec2i(0,1),page.slot),landscape_height_texel(at+vec2i(1,1),page.slot),f.x);
    return mix(top,bottom,f.y);
}

fn landscape_coverage(page: LandscapePage) -> f32 {
    let xy=vec2f(page_origin(page.slot))+page.texel;
    return textureSampleLevel(terrain_detail, linear, xy/1056., page.slot>>4u, 0.).a;
}

// The opposing DEM taps distinguish a valley floor from a ridge with
// the same gradient. Reuse them for the agricultural mask.
var<private> valley_height:f32=0.;
var<private> surrounding_height:f32=0.;
var<private> opposing_heights:vec2f=vec2f(0.);
fn landscape_slope(page: LandscapePage, latitude: f32, radius: f32, level: u32) -> vec2f {
    let longitude_scale = max(.025, cos(radians(latitude)));
    let polar = 1.-smoothstep(.12,.37,longitude_scale);
    // Narrow longitude texels magnify column-to-column DEM errors near the
    // poles. Expand the physical footprint within the shared QPK gutter.
    let east_radius = mix(radius,min(3.5,radius/longitude_scale),polar);
    let east = landscape_elevation(page, vec2f(east_radius,0.));
    let west = landscape_elevation(page, vec2f(-east_radius,0.));
    let north = landscape_elevation(page, vec2f(0.,-radius));
    let south = landscape_elevation(page, vec2f(0.,radius));
    opposing_heights=.5*vec2f(east+west,north+south);
    valley_height=max(east+west,north+south)*.5;
    surrounding_height=(east+west+north+south)*.25;
    let metres = (PI * EARTH) / f32(256u << level);
    let east_span = mix(east_radius*longitude_scale,radius,polar);
    return vec2f(east-west, north-south) / (2. * metres * vec2f(east_span,radius));
}

const LANDSCAPE_SUN: vec3f = vec3f(-.59, .54, .60);
const SAND_AXIS: vec3f = vec3f(.80,-.36,.48);
const SAND_CROSS: vec3f = vec3f(-.48,.36,.80);

struct LandCover {
    forest: f32,
    shrub: f32,
    grass: f32,
    damp: f32,
    crop: f32,
    urban: f32,
    bare: f32,
    snow: f32,
    regional: f32,
};

fn mix_cover(a: LandCover, b: LandCover, t: f32) -> LandCover {
    return LandCover(mix(a.forest,b.forest,t),mix(a.shrub,b.shrub,t),mix(a.grass,b.grass,t),
        mix(a.damp,b.damp,t),mix(a.crop,b.crop,t),mix(a.urban,b.urban,t),mix(a.bare,b.bare,t),
        mix(a.snow,b.snow,t),mix(a.regional,b.regional,t));
}

fn regional_scale(mpp: f32) -> f32 {
    // The same scale envelope applies to every supplemental cover source.
    return 1.-smoothstep(80.,260.,mpp);
}

fn class_fraction(classes: vec4u, weights: vec4f, code: u32) -> f32 {
    return dot(weights, select(vec4f(0.), vec4f(1.), classes == vec4u(code)));
}

fn cover_spline(t: f32) -> vec4f {
    let t2 = t*t;
    let t3 = t2*t;
    let u = 1.-t;
    return vec4f(u*u*u,4.-6.*t2+3.*t3,1.+3.*t+3.*t2-3.*t3,t3)/6.;
}

fn cover_axis(t: f32) -> vec4f {
    // Use a narrow symmetric transition at the reconstructed edge; the
    // wider spline still carries the area of small patches at the fringe.
    let edge=smoothstep(.28,.72,t);
    return mix(vec4f(0.,1.-edge,edge,0.),cover_spline(t),.46);
}

struct CoverStencil {
    classes: array<vec4u,4>,
    weights: array<vec4f,4>,
};

fn cover_stencil(slot: i32, sample: vec2f, wx: vec4f, wy: vec4f) -> CoverStencil {
    let layer=3*(slot>>4u)+2;
    let xy=vec2f(page_origin(slot))+sample;
    let a = vec4u(round(textureGather(0,landscape_data,linear,(xy+vec2f(-1.,-1.))/1056.,layer)*15.));
    let b = vec4u(round(textureGather(0,landscape_data,linear,(xy+vec2f(1.,-1.))/1056.,layer)*15.));
    let c = vec4u(round(textureGather(0,landscape_data,linear,(xy+vec2f(-1.,1.))/1056.,layer)*15.));
    let d = vec4u(round(textureGather(0,landscape_data,linear,(xy+vec2f(1.,1.))/1056.,layer)*15.));
    return CoverStencil(array(a,b,c,d),array(wx.xyyx*wy.yyxx,wx.zwwz*wy.yyxx,wx.xyyx*wy.wwzz,wx.zwwz*wy.wwzz));
}

fn stencil_fraction(stencil: CoverStencil, code: u32) -> f32 {
    return class_fraction(stencil.classes[0],stencil.weights[0],code)
        +class_fraction(stencil.classes[1],stencil.weights[1],code)
        +class_fraction(stencil.classes[2],stencil.weights[2],code)
        +class_fraction(stencil.classes[3],stencil.weights[3],code);
}

fn legacy_landscape_material(page: LandscapePage, smooth_snow: bool) -> LandCover {
    // Shear along each axis in turn. The artwork rounds source corners on a
    // sub-texel scale while preserving area. The phase matches across gutters.
    let cycle = (2.*PI)/256.;
    let x = page.texel.x+.28*sin(cycle*67.*page.texel.y)+.13*sin(cycle*29.*page.texel.y);
    let y = page.texel.y+.28*sin(cycle*53.*x)+.13*sin(cycle*23.*x);
    let sample = vec2f(x,y);
    let f = fract(sample-.5);
    // Surface weights use floor(sample-.5) as their base. Centre each
    // gather between its four texels so sampler rounding cannot advance
    // the stencil before the weights wrap. Leave site placement alone.
    let anchor = select(sample,floor(sample-.5)+1.,smooth_snow);
    let stencil = cover_stencil(page.slot,anchor,cover_axis(f.x),cover_axis(f.y));

    var fraction = array<f32,12>();
    for (var code=1u; code<12u; code+=1u) {
        fraction[code] = stencil_fraction(stencil,code);
    }
    let snow = fraction[7];
    if smooth_snow && snow > .01 && snow < .99 {
        let total = 1.-stencil_fraction(stencil,0u);
        let exposed = total-snow;
        let edge = smoothstep(.01,.16,min(snow,exposed));
        if edge > .001 {
            // Interpolate the snow mask on the source grid. The shear used by
            // the other materials makes conspicuous teeth at snow edges.
            let phase = fract(page.texel-.5);
            let unwarped = cover_stencil(page.slot,floor(page.texel-.5)+1.,cover_spline(phase.x),cover_spline(phase.y));
            let snow_mix = mix(snow,min(total,stencil_fraction(unwarped,7u)),edge);
            let exposed_scale = (total-snow_mix)/exposed;
            for (var code=1u; code<12u; code+=1u) {
                fraction[code] *= exposed_scale;
            }
            fraction[7] = snow_mix;
        }
    }
    return LandCover(fraction[1]+fraction[10],fraction[2],fraction[3],
        fraction[9]+fraction[11],fraction[4],fraction[5],fraction[6],fraction[7],0.);
}

fn forest_child(texel: vec2i, slot: i32) -> f32 {
    let bank = textureLoad(regional_cover,texel/2,slot,0);
    return bank[u32((texel.y & 1)*2 + (texel.x & 1))];
}

fn reconstructed_forest(page: LandscapePage, offset: vec2f) -> f32 {
    let texel = (page.texel+offset)*2.-.5;
    let cell = vec2i(texel);
    let t = fract(texel);
    let a = mix(forest_child(cell,page.regional_slot),forest_child(cell+vec2i(1,0),page.regional_slot),t.x);
    let b = mix(forest_child(cell+vec2i(0,1),page.regional_slot),
                forest_child(cell+vec2i(1,1),page.regional_slot),t.x);
    return mix(a,b,t.y);
}

fn forest_contour(page: LandscapePage) -> f32 {
    // A quadratic reconstruction rounds the axis changes of the sampled
    // cover field. Its weights sum to one and it stays within the source
    // neighbourhood, including across a page gutter.
    let texel = page.texel*2.-.5;
    let centre = vec2i(floor(texel+.5));
    let phase = texel-vec2f(centre);
    let low = .5*(vec2f(.5)-phase)*(vec2f(.5)-phase);
    let high = .5*(vec2f(.5)+phase)*(vec2f(.5)+phase);
    let mid = vec2f(1.)-low-high;
    let wx = vec3f(low.x,mid.x,high.x);
    let wy = vec3f(low.y,mid.y,high.y);
    var cover = 0.;
    for (var y=0;y<3;y++) {
        let row = centre+vec2i(0,y-1);
        let samples = vec3f(forest_child(row+vec2i(-1,0),page.regional_slot),
            forest_child(row,page.regional_slot),forest_child(row+vec2i(1,0),page.regional_slot));
        cover += dot(samples,wx)*wy[y];
    }
    return cover;
}

fn regional_material(page: LandscapePage, scale_weight: f32, forest_detail: f32, coverage: ptr<function,f32>) -> LandCover {
    let regional_weight = scale_weight*page.regional_fade;
    if page.regional_slot < 0 || regional_weight <= .001 {
        return LandCover();
    }
    let uv = page.texel / vec2f(792.,264.);
    let b = textureSampleLevel(regional_cover,linear,uv+vec2f(2./3.,0.),page.regional_slot,0.);
    if b.a*regional_weight <= .001 { return LandCover(); }
    let a = textureSampleLevel(regional_cover,linear,uv+vec2f(1./3.,0.),page.regional_slot,0.);
    let broad = dot(textureSampleLevel(regional_cover,linear,uv,page.regional_slot,0.),vec4f(.25));
    let open = dot(a.rgb+b.rgb,vec3f(1.));
    let observed = smoothstep(.01,.50,broad+open+a.a);
    let weight = b.a * regional_weight * observed;
    if weight <= .001 { return LandCover(); }
    var forest = broad;
    var rest = 1.;
    if forest_detail > .001 {
        // Keep water, town and unknown acreage fixed as the forest edge resolves.
        let edge = reconstructed_forest(page,vec2f(0.));
        let shape = smoothstep(.08,.22,edge)*(1.-smoothstep(.75,.92,edge));
        var resolved = edge;
        // Keep finer copses or gaps that are absent from the parent mean.
        let retained = 1.-smoothstep(.07,.21,abs(edge-broad));
        if shape*retained>.001 { resolved = mix(edge,forest_contour(page),shape*retained*.78); }
        forest = min(broad+open,mix(broad,resolved,forest_detail));
        rest = (open+broad-forest)/max(.0001,open);
        if open <= .0001 { forest = broad; }
    }
    *coverage = weight;
    return LandCover(forest,a.r*rest,a.g*rest,b.b*rest,a.b*rest,a.a,b.r*rest,b.g*rest,1.);
}

fn landscape_material(page: LandscapePage, scale_weight: f32, forest_detail: f32, smooth_snow: bool) -> LandCover {
    var weight=0.;
    let land=regional_material(page,scale_weight,forest_detail,&weight);
    if weight >= .999 { return land; }
    let legacy=legacy_landscape_material(page,smooth_snow);
    if weight <= .001 { return legacy; }
    return mix_cover(legacy,land,weight);
}

const FOREST_GROUND: vec3f = vec3f(.318,.391,.277);
const SHRUB_GROUND: vec3f = vec3f(.445,.468,.332);
const GRASS_GROUND: vec3f = vec3f(.466,.512,.353);
const DAMP_GROUND: vec3f = vec3f(.365,.440,.338);
const CROP_GROUND: vec3f = vec3f(.537,.535,.369);
const BUILT_GROUND: vec3f = vec3f(.508,.502,.455);
const SOIL_GROUND: vec3f = vec3f(.574,.500,.412);
const SAND_GROUND: vec3f = vec3f(.711,.602,.448);
const ROCK_GROUND: vec3f = vec3f(.497,.496,.466);
const SNOW_GROUND: vec3f = vec3f(.839,.881,.899);

fn landscape_wood(cover: LandCover) -> vec2f {
    return vec2f(cover.forest*.94,cover.shrub*.38);
}

// The ground and cached stands share one continuous, world-space structure.
// Its variations describe canopy closure inside the recorded woodland.
// The survey pass can light the same interpolated stand without looking
// up neighbouring stands. Placement and packing only need its first value.
fn woodland_form(world: vec3f, need_slope: bool) -> vec4f {
    let point = world*(EARTH/830.);
    let cell = bitcast<vec3u>(vec3i(floor(point)));
    let f = fract(point);
    let weights = f*f*(3.-2.*f);
    let seed = cell.x*116831u+cell.y*24571u+cell.z*72139u;
    let left=vec4f(landscape_random(seed),landscape_random(seed+24571u),
        landscape_random(seed+72139u),landscape_random(seed+96710u));
    let right=vec4f(landscape_random(seed+116831u),landscape_random(seed+141402u),
        landscape_random(seed+188970u),landscape_random(seed+213541u));
    let rows=mix(left,right,weights.x);
    let planes=mix(rows.xz,rows.yw,weights.y);
    let density=mix(planes.x,planes.y,weights.z);
    if !need_slope {return vec4f(density,0.,0.,0.);}
    let dx=right-left;
    let dx_planes=mix(dx.xz,dx.yw,weights.y);
    let delta=vec3f(mix(dx_planes.x,dx_planes.y,weights.z),
        mix(rows.y-rows.x,rows.w-rows.z,weights.z),planes.y-planes.x);
    return vec4f(density,delta*6.*f*(1.-f));
}

fn woodland_structure(world: vec3f) -> f32 {
    return woodland_form(world,false).x;
}

// Use the same warped stand in the understory and the resident crowns.
fn forest_patch(world:vec3f)->vec2f {
    let bend=vec2f(woodland_structure(world*.16),woodland_structure(world.zxy*.33))-.5;
    let warped=world+vec3f(bend,bend.x-bend.y)*(3400./EARTH);
    let stand=woodland_structure(warped*.12);
    let edge=woodland_structure(warped*.31);
    let detail=woodland_structure(warped*.73);
    return vec2f(.52*stand+.32*edge+.16*detail,edge);
}

fn forest_packing(pattern:vec2f)->f32 {
    return smoothstep(.455,.648,pattern.x);
}

// A packed group is still porous in hot dry woodland. Use the same
// climatic thinning for the tree candidates and their ground shade.
fn woodland_retention(open_wood:f32, desert:f32, grove:f32)->f32 {
    return (1.-desert)*mix(1.,.025+.975*grove,open_wood);
}

fn moist_canopy(heat:f32, moisture:f32, forest:f32, packing:f32)->f32 {
    return heat*smoothstep(.56,.78,moisture)*smoothstep(.49,.89,forest)*packing;
}

fn landscape_conifers(latitude: f32, height: f32) -> f32 {
    return smoothstep(34.,67.,abs(latitude)+smoothstep(400.,1950.,height)*20.);
}

fn woodland_palette(conifers: f32) -> vec3f {
    return FOREST_GROUND+mix(vec3f(.022,.027,.010),vec3f(-.022,-.010,-.008),conifers);
}

struct LandscapeLayer {
    page: LandscapePage,
    weight: f32,
};

struct LandscapeLayers {
    fine: LandscapeLayer,
    regional: LandscapeLayer,
    parent: LandscapeLayer,
    parent_level:u32,
};

// FXC requires a struct return here. Naga's HLSL array return loses its extent.
fn landscape_layers(ll: vec2f) -> LandscapeLayers {
    var fine = LandscapeLayer(LandscapePage(vec2f(0.),-1,-1,0.,0.),0.);
    var regional = fine;
    let fine_zoom = natural_lod_weight(7u);
    let regional_zoom = natural_lod_weight(6u);
    if fine_zoom > .001 {
        fine.page = landscape_page(ll,7u,true);
        fine.weight = fine.page.fade*fine_zoom;
    }
    if (1.-fine.weight)*regional_zoom > .001 {
        regional.page = landscape_page(ll,6u,true);
        regional.weight = regional.page.fade*regional_zoom*(1.-fine.weight);
    }
    // A complete coarser level can be selected when a polar cap contains
    // more visible pages than atlas slots. Keep the same metre heights.
    var parent=LandscapeLayer(LandscapePage(vec2f(0.),-1,-1,0.,0.),0.);
    var level=5u;
    let remaining=1.-fine.weight-regional.weight;
    if remaining>.001 && view.viewport.z*EARTH<1250. {
        for (;level>=3u;level--) {
            let zoom=natural_lod_weight(level);
            if zoom<=.001 {continue;}
            parent.page=landscape_page(ll,level,true);
            parent.weight=remaining*zoom*parent.page.fade;
            if parent.weight>.001 {break;}
        }
    }
    return LandscapeLayers(fine,regional,parent,level);
}

fn blended_landcover(layers: LandscapeLayers, weight: f32, mpp: f32) -> LandCover {
    let regional = regional_scale(mpp);
    let forest_detail = .79*(1.-smoothstep(36.,128.,mpp));
    // Sample only the contributing levels. Use the same decoder for both.
    let first=select(0,1,layers.fine.weight<=.001);
    let last=select(1,0,first==0 && layers.regional.weight<=.001);
    let pages=array(layers.fine.page,layers.regional.page);
    var result:LandCover;
    for (var i=first;i<=last;i++) {
        let cover=landscape_material(pages[i],regional,forest_detail,true);
        if i==first {result=cover;}
        else {result=mix_cover(result,cover,layers.regional.weight/weight);}
    }
    return result;
}

fn rural_cover(land: LandCover, grade: f32, height: f32, detail: f32) -> LandCover {
    var result = land;
    // Legacy pages only store one land class per sample. Do not give their
    // inferred outlines the same authority as an area-covered regional page.
    let confidence = mix(.47,1.,land.regional);
    let open = land.grass+land.crop+land.shrub;
    let mosaic = open+land.forest;
    if mosaic > .001 && open > .001 {
        // Resolve the same boundary in the ground and in the model cache.
        // Preserve total natural cover and leave water, settlement and unknown intact.
        let forest = land.forest/mosaic;
        // Keep the shoulders of smaller mixed stands. Close to an
        // established contact, most pixels belong to one side of the edge.
        let edge = smoothstep(.474,.526,forest);
        let core = smoothstep(.12,.28,forest)*(1.-smoothstep(.75,.92,forest));
        result.forest = mosaic*mix(forest,edge,detail*confidence*(.55+core*.45));
        let remainder = (mosaic-result.forest)/open;
        result.grass *= remainder;
        result.crop *= remainder;
        result.shrub *= remainder;
    }
    let open_fields = result.grass+result.crop;
    if open_fields > .001 {
        let crop = result.crop/open_fields;
        let boundary = smoothstep(.455,.545,crop);
        // Fractional open agricultural ground can contain both crops and
        // grazing. Keep the mix in broad, gently sloping field country;
        // otherwise the sampling grid becomes the edge of every meadow.
        let open_country = smoothstep(.66,.91,open_fields)*(1.-smoothstep(.025,.11,grade));
        result.crop = open_fields*mix(crop,boundary,detail*confidence*mix(.91,.24,open_country));
        result.grass = open_fields-result.crop;
    }
    // At exposed woodland margins an existing grass share can carry
    // scrub. This transfers within open ground and never creates cropland.
    let rim = smoothstep(.10,.36,land.forest)*(1.-smoothstep(.44,.60,land.forest));
    let upland = smoothstep(275.,570.,height)*smoothstep(.027,.105,grade);
    let margin = result.grass*min(.66,rim*.89+upland*.82)*detail;
    result.grass -= margin;
    result.shrub += margin;
    return result;
}

fn classified_ground(land: LandCover) -> f32 {
    return land.forest + land.shrub + land.grass + land.damp + land.crop + land.urban + land.bare + land.snow;
}

fn geographic_ground_tint(ll: vec2f, fallback: vec3f) -> vec4f {
    if textureNumLayers(landscape_data) <= 1u { return vec4f(fallback,1.); }
    let layers = landscape_layers(ll);
    let weight = layers.fine.weight+layers.regional.weight;
    if weight <= .001 { return vec4f(fallback,1.); }
    let land = blended_landcover(layers,weight,view.viewport.z*EARTH);
    let tint = (FOREST_GROUND-fallback)*land.forest+(SHRUB_GROUND-fallback)*land.shrub
        +(GRASS_GROUND-fallback)*land.grass+(DAMP_GROUND-fallback)*land.damp
        +(CROP_GROUND-fallback)*land.crop+(BUILT_GROUND-fallback)*land.urban*.23
        +(SOIL_GROUND-fallback)*land.bare+(SNOW_GROUND-fallback)*land.snow;
    // A subdued urban tint still accounts for the entire mapped urban area.
    return vec4f(fallback+tint*weight,max(0.,1.-classified_ground(land)));
}

fn landscape_survey_mask(ll: vec2f, mpp: f32) -> f32 {
    if view.close_sample.z <= .5 || view.close_sample.x <= 0. { return 0.; }
    let survey = close_terrain(ll, mpp / max(.3, view.chart_origin.z), vec4f(0.,0.,0.,-1.));
    return clamp(1. + survey.a, 0., 1.);
}

fn field_region(ll: vec2f, centre: vec2f, half_extent: vec2f) -> f32 {
    let delta = abs(ll-centre)/half_extent;
    return 1.-smoothstep(.72,1.,max(delta.x,delta.y));
}

fn material_grain(world: vec3f, mpp: f32, layer: i32, span: f32, fade: f32) -> f32 {
    if mpp >= fade { return 0.; }
    let average = textureLoad(surface_art,vec2i(0),layer,i32(textureNumLevels(surface_art))-1).rgb;
    let paint = painted_material(world,mpp,layer,span);
    let light = vec3f(.24,.65,.11);
    return dot(paint-average,light)/max(.18,dot(average,light))*(1.-smoothstep(fade*.45,fade,mpp));
}

fn woodland_ground(world:vec3f, latitude:f32, mpp:f32, mapped:f32) -> vec3f {
    let detail=1.-smoothstep(49.,103.,mpp);
    if detail<=.001 {return FOREST_GROUND;}
    let oil=map_theme().realistic<.5 && view.road_layer.x!=4u;
    let crown=clamp(material_grain(world,mpp,WOODLAND,select(930.,1340.,oil),97.),-.28,.28);
    let stand=woodland_form(world,true);
    let east=vec3f(world.z,0.,-world.x)/max(.095,length(world.xz));
    let key=east*LANDSCAPE_SUN.x+cross(world,east)*LANDSCAPE_SUN.y;
    let facing=clamp(-dot(stand.yzw,key),-.62,.62);
    // Use the raw surveyed fraction here. Page fading and street coverage
    // are composited later and should never draw a rim around the page.
    let margin=1.-smoothstep(.15,.93,mapped);
    let opening=1.-smoothstep(.17,.83,stand.x-.17*crown);
    let needles=landscape_conifers(latitude,0.);
    let dormant=smoothstep(.26,.88,1.-abs(local_season(latitude)-3.))*(1.-needles)
        *smoothstep(19.,42.,abs(latitude));
    let litter=mix(vec3f(.47,.53,.29),vec3f(.56,.47,.32),dormant);
    let under=mix(woodland_palette(needles),litter,.04+.12*dormant
        +opening*(.18+.25*margin)+.09*margin);
    var light=.82*crown+.21*facing+.13*(opening-.5);
    if oil {
        // A single lit shoulder breaks into the darker mass. Group the
        // scanned texture on that face and leave broad rests in shadow.
        let side=smoothstep(-.16,.32,facing+.69*crown+.20*(opening-.5));
        light=.23*(side-.40)+(.29+.59*side)*crown+.16*(opening-.5);
    }
    return mix(FOREST_GROUND,under*(1.+light),detail);
}

fn rock_share(land: LandCover, grade: f32, height: f32) -> vec2f {
    let bare = land.bare*max(smoothstep(.13,.48,grade),smoothstep(1550.,3550.,height)*.70);
    return vec2f(bare,smoothstep(.43,.95,grade)*.47);
}

fn biome_span(layer: i32) -> f32 {
    // Texel periods are physical ground patches, not inches of material.
    // The second octave in sample_pbr_plane uses 3.29 times each period.
    switch layer {
        case 0: { return 1540.; }
        case 1: { return 1370.; }
        case 2: { return 1660.; }
        case 3: { return 1280.; }
        case 4: { return 1480.; }
        case 5: { return 1120.; }
        case 6: { return 1410.; }
        case 7: { return 1200.; }
        case 8: { return 1030.; }
        case 9: { return 1160.; }
        case 10: { return 1690.; }
        case 11: { return 1290.; }
        case 12: { return 1520.; }
        default: { return 1010.; }
    }
}

struct BiomeTop3 {
    idx: vec3i,
    weights: vec3f,
};

fn select_top3_biomes(land: LandCover, grade: f32, height: f32, abs_lat: f32, water: f32) -> BiomeTop3 {
    // A missing survey carries no measured bare or grass fraction. Its
    // albedo comes from the QPK, outside the scanned biome blend.
    let safe_bare = land.bare;
    let safe_grass = land.grass;

    let slope_rock = smoothstep(.24, .72, grade) * (1. - land.snow * .55) * (1. - land.urban * .5);
    let talus = smoothstep(.15, .48, grade) * (1. - slope_rock)
        * (.28 + .72 * max(safe_bare, smoothstep(800., 2400., height))) * (1. - land.snow * .45);
    let hill_slope = smoothstep(.08, .32, grade) * (1. - slope_rock - talus) * .22 * (1. - land.forest * .78) * (1. - land.snow * .75);
    let veg_scale = max(0., 1. - slope_rock - talus);

    let conifer_frac = landscape_conifers(abs_lat, height);
    let tropical_frac = (1. - smoothstep(14., 28., abs_lat)) * (1. - smoothstep(700., 1800., height));
    let w_conifer = conifer_frac;
    let w_rain = tropical_frac * (1. - conifer_frac);
    let w_broad = max(0., 1. - w_conifer - w_rain);
    let forest_norm = max(.0001, w_conifer + w_rain + w_broad);
    let forest_w = land.forest * veg_scale;

    let cold_zone = clamp(max(smoothstep(56., 69., abs_lat), smoothstep(2600., 4000., height) * .88), 0., 1.);
    let tundra_shift = cold_zone * .75;
    let grass_w = safe_grass * veg_scale;
    let shrub_w = land.shrub * veg_scale;

    let coastal_sand = smoothstep(.01, .26, water) * (1. - smoothstep(.08, .22, grade)) * (1. - cold_zone);
    let desert_sand = (1. - cold_zone) * (1. - smoothstep(.14, .36, grade)) * (1. - smoothstep(1800., 3300., height))
        * smoothstep(.16, .62, safe_bare);
    let sand_share = clamp(max(coastal_sand, desert_sand), 0., 1.);
    let tundra_share = cold_zone * (1. - sand_share);
    let bare_earth = max(0., 1. - sand_share - tundra_share);
    let bare_w = safe_bare * veg_scale;
    let beach_bonus = water * .08 * coastal_sand;

    var weights = array<f32, 14>(
        forest_w * (w_broad / forest_norm),
        forest_w * (w_conifer / forest_norm),
        forest_w * (w_rain / forest_norm),
        grass_w * (1. - tundra_shift),
        shrub_w * (1. - tundra_shift * .7),
        land.crop * veg_scale,
        hill_slope + bare_w * bare_earth,
        slope_rock,
        talus,
        land.damp * veg_scale,
        bare_w * sand_share + beach_bonus,
        bare_w * tundra_share + (grass_w + shrub_w * .7) * tundra_shift,
        land.snow * (1. - slope_rock * .45),
        land.urban * veg_scale,
    );
    var idx = vec3i(0, 1, 2);
    var top_w = vec3f(-1., -1., -1.);
    var fourth = 0.;
    for (var i = 0u; i < 14u; i += 1u) {
        let w = weights[i];
        if w > top_w.x {
            fourth = max(fourth,top_w.z);
            top_w = vec3f(w, top_w.x, top_w.y);
            idx = vec3i(i32(i), idx.x, idx.y);
        } else if w > top_w.y {
            fourth = max(fourth,top_w.z);
            top_w = vec3f(top_w.x, w, top_w.y);
            idx = vec3i(idx.x, i32(i), idx.y);
        } else if w > top_w.z {
            fourth = max(fourth,top_w.z);
            top_w = vec3f(top_w.x, top_w.y, w);
            idx = vec3i(idx.x,idx.y,i32(i));
        } else {
            fourth = max(fourth,w);
        }
    }
    // Let the third layer fade through a tie when the first two carry the
    // surface. In a broad tie all three retain weight and visible texture.
    let separated = smoothstep(.08,.30,top_w.x + top_w.y - 2. * fourth);
    let third = top_w.z * mix(1.,smoothstep(0.,.08,top_w.z - fourth),separated);
    return BiomeTop3(idx,vec3f(top_w.xy,third));
}

fn oil_biome_palette(layer: i32) -> vec3f {
    switch layer {
        case 0: { return vec3f(.21, .34, .18); }   // natural classical broadleaf green
        case 1: { return vec3f(.17, .27, .19); }   // deep pine conifer
        case 2: { return vec3f(.15, .32, .17); }   // deep humid woodland
        case 3: { return vec3f(.38, .47, .26); }   // soft olive meadow
        case 4: { return vec3f(.47, .44, .30); }   // dry sage & steppe grass
        case 5: { return vec3f(.51, .47, .31); }   // restrained warm cropland
        case 6: { return vec3f(.43, .39, .33); }   // calm umber hill earth
        case 7: { return vec3f(.41, .41, .40); }   // natural neutral rock cliff
        case 8: { return vec3f(.49, .48, .44); }   // weathered pale stone scree
        case 9: { return vec3f(.23, .31, .25); }   // muted marshland olive-slate
        case 10: { return vec3f(.72, .61, .44); }  // natural warm sand
        case 11: { return vec3f(.41, .41, .34); }  // lichen & alpine tundra
        case 12: { return vec3f(.91, .92, .93); }  // crisp natural snow
        default: { return vec3f(.54, .49, .43); }  // warm neutral urban stone
    }
}

struct OilMark {
    stroke: f32,
    ridge: vec2f,
    plant_lip: f32,
};

const OIL_LUMA: vec3f = vec3f(.2126,.7152,.0722);

fn oil_zoom_weights(m: f32) -> vec3f {
    let far = oil_s(625.,6250.,m);
    let near = 1.-oil_s(25.5,625.,m);
    return vec3f(far,max(0.,1.-far-near),near);
}

fn oil_unit(v: vec3f) -> vec3f {
    return v / max(length(v),1e-4);
}

// brush.x is canopy, y is exposed mineral, z is water. Work in a tangent
// frame at every point. Both sides of a tile or longitude seam see the
// same daubs and the same pair of neighbouring physical brush sizes.
// Ground carries grass, scrub, the land switch and resolved dry terrain.
// Flow carries signed relief, stand margin, moisture and damp low cover.
// For the water brush alone, flow.w opens the flat side of the brush
// over resolved sea. Lakes, ice and the orbital wash keep the round tip.
// Snow strokes carry plain, escarpment and dry ice sheet weights on land.
// Cliff is the close, two-footprint support for a shared slope brush.
// Wall opens the long side of that brush on exposed alpine faces.
fn oil_lattice(world: vec3f, slope: vec2f, spine:vec4f, steady:f32, trim:vec2f, period: f32, brush:vec3f, ground:vec4f,
               mineral:vec2f, flow:vec4f, snow_brush:vec4f, flank:f32, flat_wash:f32, cliff:f32, wall:f32, canopy_lay:f32) -> OilMark {
    let latitude_support = length(world.xz);
    let east = oil_unit(vec3f(world.z,0.,-world.x));
    let north = cross(world,east);
    let contour = oil_unit(cross(world,east*slope.x+north*slope.y));
    let downslope = cross(world,contour);
    let mountain = smoothstep(.003+.009*ground.z,.078+.032*ground.z-.021*brush.x,length(slope))
        *smoothstep(.014,.095,latitude_support);
    let axis = vec3f(.81,.24,.53);
    let projected = axis-world*dot(axis,world);
    let backup = oil_unit(cross(world,vec3f(-.51,.16,.78)));
    let wind=ground_field(world*vec3f(6.,9.,6.));
    let bow=sin(world.y*9.3)*.26+wind*.81;
    let gust=ground_field(world.zxy*(EARTH/(period*5.7)));
    let grass=ground.x*(1.-mountain);
    let scrub=ground.y*(1.-mountain);
    let low_mat=clamp(grass+scrub,0.,1.);
    let trade=east+north*(bow+1.68*gust);
    let dry_axis=projected+backup*(1.-smoothstep(.02,.16,length(projected)));
    // Keep the field of directions coherent over several brush lengths.
    let ice_lay=snow_brush.z;
    // The long dry sheet pass is shared by both brush footprints.
    // Open the heel and keep neighbouring pulls on the same lay.
    let sheet_drag=snow_brush.w;
    let sheet=max(snow_brush.x,ice_lay);
    let scarp=snow_brush.y;
    let plain=max(sheet,(mineral.x+mineral.y)*(1.-mountain));
    let knife=max(scarp,mineral.x*mountain);
    // Keep the broad world-space lay across nearly level ground. A tiny
    // change in the sampled gradient should not turn each wet patch uphill.
    // Turn a group of parallel pulls together. Let one group spread the
    // broad heel, and the next draw the narrower side out across it.
    let sweep_turn=flat_wash*(smoothstep(-.26,.24,gust+.19*(flow.z-.5))-.5);
    let sweep=dry_axis+cross(world,dry_axis)*((1.46+.91*ground.z-1.09*low_mat)
        *(1.-.78*plain+.32*ice_lay-.29*sheet_drag)*gust*(1.-.71*flank)*(1.-.95*flat_wash)*(1.-.64*canopy_lay)+.82*wind+.72*sweep_turn);
    let length_scale=mix(.88,.685,brush.x)-.264*brush.z;
    let width=mix(.244,.284,brush.x)-.043*brush.y-.023*brush.z;
    // Adjacent marine strokes share a lay. Their shoulders open together,
    // while individual bristles can still catch the light at different ends.
    let close=1.-smoothstep(1280.,8300.,period);
    let low=close*(1.-mountain)*(1.-brush.y)*(1.-brush.z);
    let sea=close*brush.z;
    let marine=brush.z*flow.w;
    let rock=mineral.x;
    let sand=mineral.y;
    let rock_face=max(ground.w,scarp);
    let facet=mountain*rock_face;
    let tuft=brush.x*ground.w*(1.-.65*mountain);
    let lay=low_mat*ground.w;
    let grove=brush.x*ground.w*(1.-mountain);
    let foliage=max(grove,lay);
    // Work out the lay once per footprint. Rotate a dry pull across the
    // wind on sand. Turn shorter groups of crowns at the stand margin.
    // A damp swale can follow the fall line before a hill is steep enough
    // for the chisel. A level pixel has no reliable fall line.
    let forest=brush.x*ground.w;
    let fringe=forest*flow.y;
    let wet=ground.w*flow.w;
    // At regional footprints a brush can span several small changes
    // of aspect. Keep one lay over rolling low cover. Leave crowns,
    // steep faces and damp hollows on their own measured direction.
    let recess=smoothstep(1280.,3960.,period);
    let grazing=ground.w*clamp(ground.x+ground.y,0.,1.)*(1.-brush.x)
        *(1.-brush.y)*(1.-flow.w);
    let rolling=grazing*(.31+.69*recess);
    // Let the stand turn as a group. Keep a shorter turn on its slope
    // so the DEM shoulder, rather than the wind, still carries the mass.
    let turn=(lay*(.42-.87*flow.z)+(.61*forest+.39*grove)*(1.63*flow.y-.76))*(1.-.85*flank);
    var dry=sweep+cross(world,sweep)*turn*(1.-.72*canopy_lay);
    if sand>0. {
        // Pull along the long side of the same deposit as dune_light.
        // Keep a little of the hand bias before the measured slope
        // takes over on the shoulder of a rocky bank.
        let band=cross(world,SAND_AXIS);
        let line=mix(band,cross(world,SAND_CROSS),sand_crossfade(world));
        dry=mix(dry,line+.27*gust*cross(world,line),.83*sand);
    }
    let flat=oil_unit(mix(dry,trade,brush.z));
    let flat_side=cross(world,flat);
    let follow=max(max(mountain*(1.-.54*rolling),wet*smoothstep(.005,.045,length(slope)))
        *(1.-.84*flat_wash),flank);
    // One lay per group. Draw along a shoulder, then turn the shorter
    // stroke down the face. Use the same turn at the adjoining treeline.
    let p=world*(EARTH/period);
    let eddy=ground_field(p*.37);
    let long_pull=smoothstep(-.24,.21,.87*flow.x+.58*gust+.49*eddy-.17*fringe);
    let cut_across=clamp(.43-.83*flow.x+.41*gust+.21*(flow.z-.5),.02,.97);
    let fall=mix(mix(cut_across,.04+.28*flow.y,brush.x)+forest*(.04+.23*flow.y),.96,flow.w);
    // Draw across a convex shoulder and down its shaded wall. Group
    // the breaks on the same fixed field as the longer drag below.
    let ridge_pull=smoothstep(-.33,.48,.61*flow.x+.44*eddy-.72*gust);
    let pitch=mix(.82-.69*long_pull,.88-.77*ridge_pull,cliff)
        +wall*(.055+.21*ridge_pull-.16*max(0.,flow.x));
    let downhill=follow*rock_face*mix(fall,pitch,flank);
    let bevel_head=mix(contour+downslope*(.39*brush.y*(1.-rock_face)+.41*gust),
        downslope,downhill);
    let bevel_side=mix(downslope*(.53-.33*rock_face),contour*.19,downhill);
    // Project the flat stroke F onto the bevel B without flipping its
    // ends. Both F and B are linear in the hand bias. Expand
    // (1-.82*follow)*F + follow*B*dot(B,F) once for all eight corners.
    // A common scale on F cancels when the final tangent is normalized.
    // At a long crest the gradient rotates across a single stroke.
    // Project both brush axes onto the same unsigned ridge direction.
    // Keep some of the hand bias even on a fully resolved shoulder.
    let bevel=follow*(1.-spine.w);
    let d0=bevel*dot(bevel_head,flat);
    let d1=bevel*(dot(bevel_head,flat_side)+dot(bevel_side,flat));
    let d2=bevel*dot(bevel_side,flat_side);
    let hand_gain=1.-.82*(bevel+spine.z);
    var heading=flat*hand_gain+bevel_head*d0;
    var swing=flat_side*hand_gain+bevel_head*d1+bevel_side*d0;
    if spine.z>0. {
        let en=vec2f(dot(flat,east),dot(flat,north));
        let xx=.5*(spine.z+spine.x);
        let xy=.5*spine.y;
        let yy=.5*(spine.z-spine.x);
        let a=east*xx+north*xy;
        let b=east*xy+north*yy;
        heading+=a*en.x+b*en.y;
        swing+=b*en.x-a*en.y;
    }
    let twist=bevel_head*d2+bevel_side*d1;
    let curl=bevel_side*d2;
    // Long oblique cuts on convex shoulders, short blunt falls through
    // hollows. Drier grass catches on the tip, wet grasses lie down.
    let crest=facet*max(0.,flow.x)*(1.-brush.x);
    let hollow=facet*max(0.,-flow.x)*(1.-brush.x);
    let scrape=plain*smoothstep(-.21,.45,eddy-.71*gust+.39*wind);
    // On a shoulder the long pull still uses the side of the brush.
    // Avoid narrowing the same dab at the crest, the heel and the tip.
    // Grass on a rolling shoulder turns on its side as one passage.
    // The level wash and mineral cuts already have their own taper.
    let grass_turn=grazing*(1.-flat_wash)*(1.-flank)*(1.-recess)*clamp(eddy-.44*gust,-.5,.5);
    let taper=lay*(.62-.48*flow.z)+.22*fringe+.33*sand+.24*scrape+.14*flank*long_pull+.21*grass_turn
        +cliff*(.69-.27*ridge_pull)-.36*wall;
    // Carry a long heel along the shoulder. Keep the secondary pulls
    // short and broad on the fall line, using the same fixed centres.
    let span_base=1.-.17*facet-.24*tuft+.36*crest-.21*hollow-.16*fringe-.14*forest
        +.19*plain+.41*scrape+flank*(.23*long_pull-.07+.15*fringe)-.19*flat_wash+.31*sweep_turn
        +cliff*(.08+.24*ridge_pull)+wall*(.33+.26*hollow);
    let width_base=1.+.16*facet+.18*tuft-.11*lay+.15*forest-.18*crest+.17*hollow+.07*fringe
        +.17*plain-.57*scrape+flank*(.61-.12*long_pull)+.22*flat_wash-.29*sweep_turn-.36*grass_turn
        +cliff*(.39-.26*ridge_pull)+wall*(.32+.19*ridge_pull);
    // A short heel opens out beside a long, narrow pull. Each fixed
    // grid uses its existing draw and one lay across a group.
    let span_draw=(.44-.24*flank)*facet+.32*flat_wash+.52*ice_lay+.42*cliff;
    let width_draw=(.25-.15*flank)*facet+.23*flat_wash+.21*ice_lay+.36*cliff;
    let thickness=1.+.18*fringe-.32*wet-.43*sand-.44*sheet+.19*knife;
    let reach=(length_scale+sea*.166-low*(.105-.081*brush.x)-.048*grass-.21*scrub
        +.33*sand-.09*rock+.16*lay+.17*wet-.13*fringe+.16*flat_wash-.15*ice_lay+.23*sheet_drag)
        *(1.-.31*spine.w+.14*spine.z)*(1.-.24*steady)
        *(1.-trim.x*(.56+.44*downhill)*(1.-.53*spine.z))*(1.-.37*canopy_lay);
    // Preserve the long axis of a measured crest, but keep the broad
    // side of the blade from bridging its opposing rock and snow faces.
    let breadth=(width-sea*.019+low*(.128-.115*brush.x)+.026*grass+.076*scrub
        -.127*sand-.061*rock*low+.13*flat_wash+.041*ice_lay+.12*sheet_drag)
        *(1.-trim.y*(1.-.38*downhill))*(1.+.21*canopy_lay);
    let scatter=(mix(.51,.97,brush.x)+low*.19-sea*.26+.41*scrub-.09*grass-.31*sand)
        *(1.-.63*foliage)*(1.-.49*facet-.23*lay)*(1.-.73*plain)*(1.-.43*flank)*(1.-.64*flat_wash);
    let turn_bias=eddy*(.67-.29*sea)*(1.-.71*plain)*(1.-.41*rolling)*(1.-.84*flank)*(1.-.91*flat_wash)
        +.79*grass_turn;
    let pull=(1.-.59*low-.76*sea)*(1.-.62*rock-.48*sand)*(1.-.73*sheet)*(1.-.63*rolling)
        *(1.-.86*flank)*(1.-.81*flat_wash);
    // Neighbours draw from one wash. On a plain its value changes over
    // several brush lengths. Individual dabs carry less independent tint
    // as the crowns recede. Keep the cut of rock and steep faces intact.
    let sweep_load=mix(clamp(.72*gust+.54*eddy,-.48,.48),
        clamp(1.09*gust+.71*eddy+.22*flow.x,-.69,.69),cliff);
    let broad=marine*smoothstep(-.39,.32,eddy-.62*gust+.16*wind);
    let shared_load=max(max(foliage,.87*rolling)*(.59+.18*recess),plain*.73-.21*scrape)+.38*broad;
    // Keep part of each dab's own colour even when adjacent pulls share
    // a heading. The wetter wash carries more of the common pigment.
    let pickup=mix(mix(mix(shared_load,.34+.16*flow.z,flat_wash),.49-.11*fringe,flank),
        .76+.16*ridge_pull,cliff)-.16*wall;
    let notch_gain=max(max(low_mat,.76*rolling),.69*rock);
    let seam_gain=mix(.52-.26*flow.z,1.,brush.x);
    let drag_gain=(1.68-1.19*flow.z)*(1.-brush.x);
    let plant_cover=max(forest,ground.w*(ground.x+ground.y));
    let bristle=(1.-.83*sand)*(1.-.86*flank);
    let drag_edge=1.-.89*flank;
    let fold_trim=.046*flank;
    let corner_bias=(.22+.19*scrub-.15*mountain+.23*tuft-.31*grove)*(1.-.76*flank)+.29*cliff-.12*wall;
    let lower = vec3i(floor(p));
    let feather = smoothstep(vec3f(0.),vec3f(1.),fract(p));
    var stroke_sum = 0.;
    var ridge_sum = vec3f(0.);
    var lip_sum = 0.;
    var weight_sum = 0.;
    for (var i=0u; i<8u; i+=1u) {
        let corner = vec3u(i&1u,(i>>1u)&1u,i>>2u);
        let axis_weight = mix(1.-feather,feather,vec3f(corner));
        let w = axis_weight.x*axis_weight.y*axis_weight.z;
        if w <= 0. { continue; }
        let cell = lower+vec3i(corner);
        let bits = bitcast<vec3u>(cell);
        let key = (bits.x*747796405u) ^ (bits.y*277803737u) ^ (bits.z*2891336453u);
        let jitter = .25+.50*vec3f(landscape_random(key+17u),
            landscape_random(key+47u),landscape_random(key+83u));
        // Each grid point identifies the same cell across both sides of a seam.
        // Its center lies at .25 to .75 within that cell.
        let delta = p-(vec3f(cell)-.5+jitter);
        let bias=(2.*landscape_random(key+109u)-1.)*scatter+turn_bias;
        let tangent=oil_unit(heading+bias*(swing+bias*(twist+bias*curl)));
        let side = oil_unit(cross(world,tangent));
        // Cell phase varies length and pressure, not the direction of a ridge.
        let draw=smoothstep(.42,.59,jitter.z);
        let span=span_base+span_draw*draw+lay*(jitter.y-.09)+grove*(.16+.41*draw)
            +marine*(.20*draw-.24)-.12*broad;
        let width_scale=width_base-width_draw*draw+.77*broad+marine*(.48-.35*draw);
        let along=dot(delta,tangent)/(reach*(.59+.82*jitter.z)*span);
        let bend=(along*along-.2)*(.16*eddy+.048*bias)*pull*(1.-.68*facet);
        let across=dot(delta,side)/(breadth*(.56+.88*jitter.x)*width_scale)+bend;
        let depth=dot(delta,world)/.76;
        let drag=sin(across*(4.3+4.7*jitter.y)+.64*along+bias*4.);
        let load=mix(mix(-1.,1.,landscape_random(key+157u)),sweep_load,pickup);
        var rim:f32;
        var pressure:f32;
        var rise:vec2f;
        var plant_lip=0.;
        if ground.z>0. {
            // Tilt the cut across the tip and split some of the filaments.
            // The same bristles leave a notch in the silhouette and a
            // streak in the body. A rock face takes a straighter cut.
            // On low cover a brush leaves one short off-centre incision
            // in a broad plane. Several parallel furrows are reserved for
            // the chisel on steeper faces. Vary the heel with the cell.
            let incision=abs(across+.31*load-.14*along)+.55*abs(along+.47*load);
            let notch=1.-smoothstep(.09,.45,incision);
            let tooth=mix(smoothstep(.31,.94,drag),notch,notch_gain)*bristle;
            let rake=(jitter.y-.5)*(1.46+.88*facet-.72*lay);
            let end=along+across*rake+(.09-.061*mountain+.19*rock)*tooth;
            let tip=smoothstep(-.35,.94,end);
            let edge=across*(1.+along*(jitter.x-.47)*1.1+tip*(.56*sand+.24*rock+.13*grove+taper))
                +.061*drag*(1.-low_mat)*(1.-sand)*drag_edge;
            let shape=abs(vec2f(end,edge));
            let blade=max(shape.x,shape.y)+corner_bias*min(shape.x,shape.y);
            rim=blade+.35*depth*depth;
            // Keep the highlight on a broken leading edge, not on the
            // entire perimeter. The broad plane carries the pigment.
            let face=smoothstep(-.74,.64,across+rake*.39);
            let thick=mix(1.,smoothstep(.30,.72,jitter.x+.11*load),low_mat);
            let cut=smoothstep(.41,.89,end)*(.86-.59*tooth)*thick*(1.+.31*rock-.68*sand);
            let furrow=(tooth-.31+.2*low_mat)*(.38+.19*mountain)*thick;
            pressure=load*(1.19+.23*face-.36*low_mat+(.38-tip)*(.72*sand+.43*rock))
                +furrow+.19*along+.25*cut;
            rise=vec2f(.21*along+cut,(face-.5)*(.52+.84*thick)+furrow+.38*cut*rake);
            // A broad, loaded heel breaks into a dry tip. Across a slope
            // the two planes of a stroke meet along an offset fold.
            let fold=smoothstep(-.24+fold_trim,.21-fold_trim,across+.36*load+.13*along)-.5;
            // Keep a signed seam inside the stroke. A short crown turns
            // over the fold, a dry swath drags out to a broken tip.
            // Both sides vanish at the same footprint as the pigment.
            if plant_cover>0. && flat_wash<1. {
                let shoulder=1.-abs(2.*face-1.);
                let seam=fold*shoulder*(1.63-.91*tip);
                let bristles=(cut-.38*tip)*(.57+.71*face);
                plant_lip=seam*seam_gain+bristles*drag_gain+.53*brush.x*cut;
            }
            pressure+=lay*(.32*load*(1.-tip)-.19*tooth)+facet*(.37*fold+.30*cut)
                +.34*crest*cut+.29*fringe*(face-tip)+.26*sand*(face-.5)
                +scrape*(.49*fold-.33*tooth)+knife*(.34*cut+.28*fold);
            rise+=vec2f(.57*tuft*along,(.86*facet+.45*crest)*fold+.44*tuft*across);
            if flat_wash>0. {
                // A short block deposits colour across its full heel. A
                // longer pull sheds it sooner. The loaded side follows the
                // raked cut and carries the dab's hue, not a sunlit rim.
                let heel_load=load*(1.35-tip*(.28+.39*draw));
                let side_cut=abs(edge-.72*rake-.67*load+.14*end);
                let strip=1.-smoothstep(.07,.29,side_cut);
                let ink=heel_load+.52*fold*(1.-tip)+.21*load*cut;
                pressure=mix(pressure,ink,flat_wash);
                plant_lip=mix(plant_lip,strip*(1.-.76*tip)*(load+.87*rake),flat_wash);
            }
            if flank>0. {
                // The broad fold carries signed pressure. Only a loaded
                // corner leaves a raised tip, fixed to the same world cell.
                let bevel=fold*(1.-.43*tip);
                let loaded=smoothstep(.30,.66,jitter.y+.25*load);
                let end_cut=cut*(.23+.77*face)*loaded;
                plant_lip=mix(plant_lip,.28*bevel+.83*end_cut,flank);
                pressure=mix(pressure,.97*load+.74*bevel+.21*end_cut,flank);
                rise=mix(rise,vec2f(.17*tip+.71*end_cut,1.23*bevel+.38*rake*end_cut),flank);
                if cliff>0. {
                    // Open the loaded side into a plane on a high wall.
                    // Carry one ridge down that side instead of splitting
                    // every tail into a row of short, bright cuts.
                    let trail=tip*tip*smoothstep(.18,.87,drag);
                    rim+=(cliff*.81-.65*wall)*trail;
                    let drag_side=edge+.21*end-.52*rake-.41*load;
                    let strip=1.-smoothstep(.043+.10*wall,.31+.32*wall,abs(drag_side-.26*wall));
                    let bank=strip*loaded*(.49+.51*draw)*(1.-.69*tip);
                    let knife_fold=mix(bevel*loaded,(face-.40)*(.45+.55*loaded)*(1.-.43*tip),wall);
                    let end_lift=end_cut*(1.-wall);
                    plant_lip=mix(plant_lip,bank+.33*end_lift+.32*wall*face*loaded*(1.-tip),cliff);
                    pressure=mix(pressure,load*(1.53-.61*tip)+(.52+.51*wall)*knife_fold+.24*bank,cliff);
                    rise=mix(rise,vec2f(.41*end_lift,knife_fold+bank*(.85*load+.59*rake)),cliff);
                }
            }
            rise*=thickness;
        } else {
            // A raked, uneven tip presents a flat plane to the light.
            // Keep the break off centre and vary its position per dab.
            let rake=marine*(jitter.y-.5)*1.48;
            let shape=vec2f(along*(1.+.085*drag)+rake*across,
                across*(1.+(.18+.43*rake)*along)+marine*.08*drag);
            let squarish=max(abs(shape.x),abs(shape.y));
            let corner_weight=.62+.27*brush.y+.14*low-.32*sea-.19*brush.x;
            rim=mix(length(shape),squarish,mix(corner_weight,.85,marine))+.46*depth*depth;
            let lip=smoothstep(.49-.24*sea+.105*clamp(along,-1.,1.),.84,rim);
            pressure=load+.115*drag*pull+.16*along+.16*lip*load;
            rise=vec2f(along*(.14+.46*lip),across*(.64+1.15*lip)+.26*drag*pull);
            if marine>0. {
                let plane=smoothstep(-.47,.43,shape.y+.27*load-.15*along)-.5;
                let tip_gap=abs(shape.x+.46*load+.19*drag);
                let fleck=(1.-smoothstep(.17,.63,tip_gap))*smoothstep(.02,.62,-shape.y+.12*drag);
                pressure=mix(pressure,1.16*load+.43*plane+.11*drag+.18*fleck,marine);
                rise=mix(rise,vec2f(.17*along+rake*fleck,.64*plane-.89*fleck),marine);
            }
        }
        let coverage=1.-smoothstep(.71,1.05,rim);
        let weight=w*coverage;
        stroke_sum+=weight*pressure;
        lip_sum+=weight*plant_lip;
        ridge_sum -= weight*(tangent*rise.x+side*rise.y);
        weight_sum += weight;
    }
    let total = (.18+weight_sum)/mix(1.,max(.05,smoothstep(.004,.17,latitude_support)),brush.z);
    // Project the paint lip once. At the poles use a continuous tangent
    // frame instead of turning the bristles with every meridian.
    let local=vec2f(dot(ridge_sum,east),dot(ridge_sum,north));
    let cap=vec2f(ridge_sum.x,-sign(world.y)*ridge_sum.z);
    let ridge=mix(cap,local,smoothstep(.014,.095,latitude_support))*(1.-.45*pickup)/total;
    // A dry tip can leave a hollow even where the cut carried no paint.
    // Limit only the deepest pressure in open grass, before combining
    // the mark with the separate slope light and stand shadow.
    let stroke=stroke_sum/total;
    let lip=lip_sum/total;
    let heel=stroke-.53*grazing*min(0.,stroke+.23);
    let seam=lip-.72*grazing*min(0.,lip+.095);
    return OilMark(heel,ridge/max(1.,length(ridge)),seam);
}

fn oil_stroke_field(world: vec3f, slope: vec2f, spine:vec4f, steady:f32, trim:vec2f, m: f32, brush:vec3f, ground:vec4f,
                    mineral:vec2f, flow:vec4f, snow_brush:vec4f, flank:f32, flat_wash:f32, cliff:f32, wall:f32, canopy_lay:f32) -> OilMark {
    // The chart supplies the sphere normal. Only adjacent, fixed grids blend.
    var footprints = array<f32,8>(25.5,62.5,200.,625.,2000.,6250.,18000.,48000.);
    var periods = array<f32,8>(515.,1280.,3960.,12100.,37400.,114000.,288000.,768000.);
    var i=0u;
    while i<7u && m>=footprints[i+1u] {i++;}
    let fine=oil_lattice(world,slope,spine,steady,trim,periods[i],brush,ground,mineral,flow,snow_brush,flank,flat_wash,cliff,wall,canopy_lay);
    if i==7u {return fine;}
    let lod_weight=oil_s(footprints[i],footprints[i+1u],m);
    if lod_weight<=0. {return fine;}
    let coarse=oil_lattice(world,slope,spine,steady,trim,periods[i+1u],brush,ground,mineral,flow,snow_brush,flank,flat_wash,cliff,wall,canopy_lay);
    // Let a loaded stroke survive the handoff instead of averaging its
    // heel with empty canvas. The two endpoints stay exactly on their LOD.
    let pull=clamp(abs(coarse.stroke)-abs(fine.stroke),-.8,.8);
    let t=lod_weight+ground.w*lod_weight*(1.-lod_weight)*pull;
    let ridge=mix(fine.ridge,coarse.ridge,t);
    return OilMark(mix(fine.stroke,coarse.stroke,t),ridge/max(1.,length(ridge)),
        mix(fine.plant_lip,coarse.plant_lip,t));
}

fn oil_surface_mark(world: vec3f, slope: vec2f, m: f32, brush:vec3f, ground:vec4f,
                    mineral:vec2f, flow:vec4f) -> OilMark {
    return oil_stroke_field(world,slope,vec4f(0.),0.,vec2f(0.),m,brush,ground,mineral,flow,vec4f(0.),0.,0.,0.,0.,0.);
}

fn oil_mark(world:vec3f, slope:vec2f, m:f32, brush:vec3f) -> OilMark {
    return oil_surface_mark(world,slope,m,brush,vec4f(0.),vec2f(0.),vec4f(0.));
}

fn oil_overlay_gain(mpp: f32) -> f32 {
    let overlay = view.settings.y>.5 && view.settings.y<2.5 && view.settings.z>.5;
    let opacity=select(political_opacity(mpp),smoothstep(140.,440.,mpp),view.settings.y>1.5);
    return select(1.,1.-.5*opacity,overlay);
}

fn oil_layer_residual(material: PbrSample, layer: i32) -> f32 {
    let mean = textureLoad(surface_art,vec2i(0),layer,max(0,i32(textureNumLevels(surface_art))-1));
    return dot(material.albedo-mean.rgb,OIL_LUMA)*.76 + (material.height-mean.a)*.36;
}

fn oil_paint(base: vec3f, slope: vec2f, mark: OilMark, zoom: vec3f,
             brush:vec3f, overlay_gain: f32, theme: MapThemeParams) -> vec3f {
    let y = dot(base,OIL_LUMA);
    let band = y*7.+mark.stroke*.29;
    let level = (floor(band)+smoothstep(.34,.66,fract(band)))/7.;
    let blocks = dot(zoom,vec3f(.51,.66,.52))*overlay_gain*(1.-.43*brush.x)
        *(1.-.76*smoothstep(.53,.79,min(base.r,base.b)));
    let pigment = base+vec3f((level-y)*blocks);
    let sun = oil_unit(vec3f(-.63,.44,.64));
    let ng = oil_unit(vec3f(-slope*2.05,1.));
    let incline = max(0.,dot(ng,sun))-sun.z;
    let slope_light = dot(zoom,vec3f(.22,.62,.46));
    let temperature = clamp(incline*.9+(y-.45)*.20,-.28,.28);
    let wash = mix(vec3f(1.),theme.sun_warmth,smoothstep(0.,.28,temperature));
    let tint = mix(wash,theme.shadow_cool,smoothstep(0.,.28,-temperature));
    let compensated = tint/max(.1,dot(tint,OIL_LUMA));
    let light = 1.+clamp(incline,-.32,.28)*slope_light*.47;
    let diffuse = pigment*mix(vec3f(1.),compensated,slope_light)*light;
    let deposit=mark.stroke*dot(zoom,vec3f(.113,.129,.103));
    let raised=oil_unit(vec3f(mark.ridge*(.79+.35*brush.y),1.));
    let sheen=dot(raised,sun)-sun.z;
    let highlight=smoothstep(.09,.345,sheen);
    let hue=mix(vec3f(1.16,.94,.68),vec3f(.97,1.17,.54),brush.x);
    let snow=smoothstep(.61,.87,min(base.r,base.b))*(1.-smoothstep(.015,.22,length(slope)));
    let paint=deposit*hue*(1.-.38*snow)+sheen*vec3f(.106,.113,.129)*(1.-.53*snow)
        +highlight*vec3f(.084,.071,.051)*(1.-.78*snow);
    let diffuse_fill=vec3f(.043,.061,.08)*smoothstep(.22,.61,brush.y)*(1.-smoothstep(.025,.29,y));
    return diffuse+diffuse_fill+paint*overlay_gain;
}

fn oil_dry(water: f32) -> f32 {
    return 1.-smoothstep(.04,.65,water);
}

// The distant geographic page has baked colour and water coverage.
// Leave detail, exact-page views and the administrative inks alone.
fn orbital_ground(water:f32,mpp:f32)->f32 {
    if view.settings.y>=.5 || view.map_style.y<=.5 || view.chart_origin.w>.5
        || view.road_layer.x!=0u {return 0.;}
    return smoothstep(LAND_MATERIAL_MPP,7000.,mpp)*(1.-smoothstep(0.,.08,water));
}

// The overview palette blends bare earth (.73,.61,.44) with exposed
// rock (.65,.60,.53) before multiplying by a scalar hillshade. Both
// colours sum to 1.78. Estimate only this light and the colour mixture,
// never height or a slope vector. Fade off the palette line on mixed
// ground, including the uncertainty of the compressed overview.
fn orbital_mineral(base:vec3f)->vec3f {
    let light=(base.r+base.g+base.b)/1.78;
    let tone=base/max(.35,light);
    let rock=clamp((.29-(tone.r-tone.b))/.17,0.,.77);
    let dry_tone=vec3f(.73,.61,.44)+vec3f(-.08,-.01,.09)*rock;
    let error=abs(tone-dry_tone);
    let match_gain=1.-smoothstep(.008,.048,max(error.r,max(error.g,error.b)));
    let support=match_gain*smoothstep(.55,.74,light)*(1.-smoothstep(1.11,1.23,light));
    let delta=light-.98;
    return vec3f(support,delta/(1.+22.*abs(delta)),rock);
}

fn oil_macro(base: vec3f, world: vec3f, water: f32, mpp: f32, theme: MapThemeParams) -> vec3f {
    let m = view.viewport.z*EARTH;
    let flat = vec2f(0.);
    let canopy=smoothstep(.018,.119,base.g-base.r)*(1.-smoothstep(.27,.52,base.g));
    let brush=vec3f(canopy,smoothstep(.52,.81,base.b),0.);
    var mark=oil_surface_mark(world,flat,m,brush,vec4f(0.,0.,1.,0.),vec2f(0.),vec4f(0.));
    let drift=ground_field(world.zxy*(EARTH/max(4930.,mpp*84.)));
    let touch=smoothstep(-.02,.56,drift+.3*ground_field(world*(EARTH/max(1630.,mpp*27.))));
    var press=mix(.59+.41*touch,.18+.58*touch,brush.y);
    var wash=vec3f(.028,.034,.044)*drift*brush.y;
    let orbit=orbital_ground(water,mpp)*(1.-smoothstep(.56,.79,min(base.r,base.b)));
    if orbit>0. {
        let mineral=orbital_mineral(base);
        let dry=orbit*mineral.x;
        let source_form=smoothstep(.004,.028,abs(mineral.y)+.017*mineral.z);
        // Keep the broad colour load. Give up more of the raised edge
        // where it would run straight across a shaded face in the QPK.
        let rest=orbit*(.16+.13*(1.-touch))+dry*(.29+.26*source_form);
        mark.ridge*=1.-rest;
        mark.stroke*=1.-.49*rest;
        press*=1.-.39*rest;
        let shade=base*(1.49*mineral.y);
        let rock_tint=vec3f(-.037,-.009,.022)*mineral.z;
        wash+=dry*(shade+rock_tint+vec3f(.035,.022,.006)*drift*(1.-source_form));
    }
    let paint = oil_paint(base,flat,mark,oil_zoom_weights(m),
        brush,oil_overlay_gain(mpp),theme);
    return clamp(base+((paint-base)*press+wash)*oil_dry(water),vec3f(0.),vec3f(1.));
}

fn natural_arable_variation(world: vec3f, mpp: f32, arable_share: f32, urban_share: f32, slope_len: f32, field_contrast: f32) -> vec2f {
    // Soft, borderless, non-warped multi-scale luminance & olive/ochre balance (+/-4.5% max).
    let flat = (1. - smoothstep(.05, .14, slope_len))
        * (1. - smoothstep(.08, .28, urban_share))
        * smoothstep(.15, .48, arable_share);
    let fade = flat * (1. - smoothstep(220.,620.,mpp)) * field_contrast;
    if fade <= 0. { return vec2f(0.); }
    let broad = ground_field(world * (EARTH / 3400.) + vec3f(2.1, 5.7, 3.3));
    let medium = ground_field(world * (EARTH / 950.) + vec3f(7.4, 1.9, 6.2));
    let tone = clamp(broad * .65 + medium * .35, -1., 1.);
    return vec2f(tone * .045 * fade, (medium - broad * .5) * .035 * fade);
}

fn atlas_elevation_ink(height: f32, grade: f32, mpp: f32, interval: f32) -> f32 {
    // Width in elevation units follows the true screen-space footprint.
    // A line fades out while still resolvable, rather than aliasing in flats
    // or becoming a filled stripe on steep slopes.
    let dz = max(1.,grade * mpp);
    let distance_m = abs(fract(height / interval + .5) - .5) * interval;
    let antialias = 1. - smoothstep(dz * .31 + 1.4,dz * 1.13 + 3.,distance_m);
    let support = smoothstep(.028,.12,grade) * (1. - smoothstep(interval * .10,interval * .34,dz));
    return antialias * support;
}

// The 80 px ruler spans 10 km at 125 m/px. The minimum scale is 25.5 m/px.
fn closeup_weight(mpp: f32) -> f32 {
    return 1. - smoothstep(25.5,125.,mpp);
}

// First and negative second derivatives of cover_spline. The 4x4 stencil
// stays in the DEM gutter at tile boundaries, including the antimeridian.
fn height_derivative(t: f32) -> vec4f {
    return .5 * vec4f(-(1.-t)*(1.-t),3.*t*t-4.*t,1.+2.*t-3.*t*t,t*t);
}

fn height_convexity(t: f32) -> vec4f {
    return vec4f(t-1.,2.-3.*t,3.*t-1.,-t);
}

fn height_stencil(page: LandscapePage) -> mat4x4f {
    let cell = vec2i(floor(page.texel - .5)) - vec2i(1);
    var rows: mat4x4f;
    for (var i = 0; i < 4; i++) {
        let q = cell + vec2i(0,i);
        rows[i] = vec4f(landscape_height_texel(q,page.slot),
                        landscape_height_texel(q+vec2i(1,0),page.slot),
                        landscape_height_texel(q+vec2i(2,0),page.slot),
                        landscape_height_texel(q+vec2i(3,0),page.slot));
    }
    return rows;
}

// The ordinary cross fits inside the cubic stencil while its radius
// stays below one texel. Preserve the bilinear centre and both flanks.
fn height_pair(row:vec4f,xy:vec2f)->vec2f {
    let low=mix(select(row.x,row.y,xy.x>=0.),select(row.y,row.z,xy.x>=0.),fract(xy.x));
    let high=mix(select(row.y,row.z,xy.y>=1.),select(row.z,row.w,xy.y>=1.),fract(xy.y));
    return vec2f(low,high);
}

// Inner rows run south. Return east/north gradient, opposing high
// bank and four-side mean, in the same units as landscape_slope.
fn close_cross(rows:mat4x4f,texel:vec2f,column:vec4f,radius:f32,parallel:f32)->vec4f {
    let origin=floor(texel-.5);
    let lo=texel-radius-.5-origin;
    let hi=texel+radius-.5-origin;
    let ew=mix(height_pair(rows[1],vec2f(lo.x,hi.x)),height_pair(rows[2],vec2f(lo.x,hi.x)),
        fract(texel.y-.5));
    let ns=height_pair(column,vec2f(lo.y,hi.y));
    let span=(2.*radius*(PI*EARTH/f32(256u<<7u)))*vec2f(parallel,1.);
    let sums=vec2f(ew.y+ew.x,ns.x+ns.y);
    return vec4f(vec2f(ew.y-ew.x,ns.x-ns.y)/span,.5*max(sums.x,sums.y),.25*(sums.x+ns.x+ns.y));
}

// Four farther sights share a metric radius, limited by the QPK gutter
// on narrow parallels. Only the light-facing sight can block direct sun.
// A single inclined plane, even in deep shade, encloses no sky here.
fn mountain_shelter(page:LandscapePage,h:f32,parallel:f32,slope:vec2f)->vec3f {
    let sun=normalize(LANDSCAPE_SUN.xy);
    let cell=(PI*EARTH/f32(256u<<7u))*vec2f(parallel,1.);
    let range_m=min(1200.,3.45*cell.x/max(abs(sun.x),abs(sun.y)));
    let reach=vec2f(range_m,-range_m)/cell;
    let along=reach*sun;
    let across=reach*vec2f(-sun.y,sun.x);
    let rises=(vec4f(landscape_elevation(page,along),landscape_elevation(page,-along),
                     landscape_elevation(page,across),landscape_elevation(page,-across))-h)/range_m;
    let walls=min(rises.xz,rises.yw);
    let enclosed=smoothstep(vec2f(.012),vec2f(.29),walls);
    let sky=min(1.,max(enclosed.x,enclosed.y)+.32*min(enclosed.x,enclosed.y));
    let horizon=LANDSCAPE_SUN.z/length(LANDSCAPE_SUN.xy);
    // A planar slope is its own horizon. Count only terrain above both
    // that tangent and the horizontal, in the original east/north frame.
    // The downhill half of the sky faces more of the inclined surface.
    let along_grade=dot(slope,sun);
    let across_grade=dot(slope,vec2f(-sun.y,sun.x));
    let tangent=vec4f(along_grade,-along_grade,across_grade,-across_grade);
    let excess=rises-max(tangent,vec4f(0.));
    let blocked=smoothstep(vec4f(.025),vec4f(.31),excess);
    let facing=vec4f(.34)-.22*clamp(tangent*2.,vec4f(-1.),vec4f(1.));
    let side=dot(blocked,facing);
    let incline=smoothstep(.0016,.0225,dot(slope,slope));
    let gap=(1.-sky)*incline*side/(.68+side);
    return vec3f(sky,smoothstep(horizon,horizon+.21,rises.x),gap);
}

struct CloseupForm {
    slope: vec2f,
    light_gain: f32,
    crest_delta: vec2f,
    bend: f32,
    mountain_bend: f32,
    hollow: f32,
    spine: vec3f,
}

fn closeup_form(rows:mat4x4f, t:vec2f, latitude: f32, resolve_faces:bool) -> CloseupForm {
    let east = rows * cover_spline(t.y);
    let south = cover_spline(t.x) * rows;
    let span = (PI*EARTH)/f32(256u<<7u) * vec2f(max(.12,cos(radians(latitude))),1.);
    let dx = height_derivative(t.x);
    let dy = height_derivative(t.y);
    let slope = vec2f(dot(east,dx),-dot(south,dy)) / span;
    let cx = height_convexity(t.x);
    let cy = height_convexity(t.y);
    let bend = vec2f(dot(east,cx),dot(south,cy)) / span;
    // Negative Hessian in east/north metres. Increasing row numbers run
    // south, so the mixed derivative changes sign a second time.
    let diagonal = bend / span;
    let cross_bend = dot(dx,rows*dy)/(span.x*span.y);
    let trace = diagonal.x+diagonal.y;
    // Use the turn of the surface normal on steep slopes. A constant
    // change in gradient turns a steep wall less than a level crest.
    let inv = inverseSqrt(1.+dot(slope,slope));
    let along = dot(diagonal,slope*slope)+2.*cross_bend*slope.x*slope.y;
    let turn = (trace-along*inv*inv)*inv*sqrt(span.x*span.y);
    // The most concave section can be oblique to both DEM axes.
    // Estimate the rise in metres at the near slope radius.
    let axis = vec2f(diagonal.y-diagonal.x,-2.*cross_bend);
    let spread = length(axis);
    // The smaller eigenvalue follows a crest. Store its doubled angle
    // so the direction stays continuous through a half turn. The ratio
    // tends to zero at a balanced saddle and one on a cylindrical shoulder.
    let ratio = trace/max(spread,1e-8);
    let strength = smoothstep(.035,.21,spread*span.x)*smoothstep(.28,.94,ratio)
        *(1.-smoothstep(1.25,2.85,ratio));
    let spine = vec3f(axis*(strength/max(spread,1e-8)),strength);
    let reach = .74*span.x;
    let hollow = .25*(spread-trace)*reach*reach;
    // At fixed transverse smoothing the Catmull-Rom derivative differs
    // from the B-spline derivative by t(1-t) times this signed third
    // difference. Constant, planar and quadratic profiles need no lift.
    // Project onto the existing gradient so the correction cannot turn
    // a slope. Suppress balanced saddles and bound the gain to +/-30%.
    let third = vec4f(1.,-3.,3.,-1.);
    let correction = t*(1.-t)*vec2f(dot(east,third),-dot(south,third))/span;
    let gain = .48*dot(slope,correction)/(.012+dot(slope,slope));
    let light_gain = gain*inverseSqrt(1.+gain*gain/.09)*smoothstep(.28,.88,abs(ratio));
    // Resolve a cross-slope turn even when neither map axis reverses.
    // A saddle has opposite principal signs (abs(ratio)<1). Ease up
    // from a cylindrical profile. Round peaks have no reliable axis.
    let shoulder=smoothstep(.042,.19,spread*span.x)*smoothstep(1.,1.08,abs(ratio))
        *(1.-smoothstep(1.23,2.55,abs(ratio)));
    var crest_delta = vec2f(0.);
    if resolve_faces && shoulder>0. {
        // Compare adjacent secants on either side of the sample. Blend
        // across cell boundaries so a change of stencil leaves no seam.
        let first=vec2f(east.y-east.x,south.y-south.x)/span;
        let middle=vec2f(east.z-east.y,south.z-south.y)/span;
        let last=vec2f(east.w-east.z,south.w-south.z)/span;
        let before=mix(first,middle,t);
        let after=mix(middle,last,t);
        // Project the two-dimensional derivative difference onto the
        // dominant Hessian axis. Reverse the projector for a hollow.
        let ix=dx+third*(t.x*(1.-t.x));
        let iy=dy+third*(t.y*(1.-t.y));
        let delta=correction+vec2f(dot(ix,rows*cy),-dot(cx,rows*iy))/(6.*span);
        let direction=axis*(sign(trace)/max(spread,1e-8));
        let across=.5*(delta-vec2f(dot(direction,delta),direction.y*delta.x-direction.x*delta.y));
        // Adjacent secants use south-positive row indices. Bound each
        // correction by the observed east/north range, including zero
        // displacement where the original slope is already at a limit.
        let a=before*vec2f(1.,-1.)-slope;
        let b=after*vec2f(1.,-1.)-slope;
        let limited=clamp(across,min(vec2f(0.),min(a,b)),max(vec2f(0.),max(a,b)));
        crest_delta=.84*shoulder*limited;
    }
    // Ease a sharp crest into the existing unit bend limit before it
    // feeds the snow highlight and the stone pigment.
    let replaced=smoothstep(.00001,.0016,dot(crest_delta,crest_delta));
    return CloseupForm(slope,light_gain*(1.-replaced),crest_delta,bend.x+bend.y,turn*inverseSqrt(1.+turn*turn),hollow,spine);
}

fn closeup_surface(color: vec3f, world: vec3f, land: LandCover, form: vec3f,
                   height: f32, mpp: f32, rock_normal: vec2f, realistic: f32) -> vec3f {
    // Exaggerate the vertical component in the DEM tangent frame only.
    // Leave the chart and the ground positions of all overlays unchanged.
    let grade = length(form.xy);
    let mountain = smoothstep(.038,.32,grade);
    let crest = smoothstep(.045,.55,form.z);
    let hollow = smoothstep(.055,.49,-form.z);
    let up = normalize(vec3f(-form.xy * mix(1.65,2.65,mountain),1.));
    let sun = normalize(LANDSCAPE_SUN);
    let incidence = dot(up,sun);
    let light = smoothstep(.48,.99,incidence);
    let shade = 1.-smoothstep(-.28,.57,incidence);
    // The natural theme already receives a full diffuse pass.
    let diffuse = clamp(incidence-sun.z,-.54,.4) * mix(.67,.27,realistic);
    let tint = vec3f(.065,.021,-.037)*light + vec3f(-.077,-.015,.112)*shade;
    let rim = crest * smoothstep(.04,.82,incidence);
    var lit = color * (1. + diffuse + tint*mountain - .13*hollow)
        + vec3f(.097,.089,.068)*rim + vec3f(.013,.023,.041)*shade;

    // Fixed ground wavelengths keep detail in place when zooming. The finer
    // octave drops out before a period projects to less than two pixels.
    let stone = max(smoothstep(.19,.56,grade),land.bare*smoothstep(900.,2600.,height));
    let meadow = (land.grass+land.crop)*(1.-smoothstep(.11,.32,grade));
    if max(max(stone,land.snow),meadow) > .001 {
        let p = world * (EARTH/252.);
        let grain = ground_field(p);
        var fleck = 0.;
        if mpp < 56. {
            fleck = ground_field(p.zxy*2.23+vec3f(7.1,3.4,8.2)) * (1.-smoothstep(29.,56.,mpp));
        }
        let soil = grain + .65*fleck;
        lit += meadow * soil * mix(vec3f(.074,.087,.039),vec3f(.113,.083,.042),land.crop);

        // Keep rock grain fixed to the surface. Periodic elevation bands
        // bunch together on steep faces under an oblique projection.
        let fracture = .18*soil + .047*(crest-hollow) + .13*dot(rock_normal,sun.xy);
        let face = stone * (1.-land.forest) * (1.-land.snow*.79);
        lit *= 1. + face*fracture;
        let edge = 4.*land.snow*(1.-land.snow);
        let drift = edge * clamp(.31*soil + .12*hollow - .14*mountain,-.24,.24);
        lit += vec3f(.49,.51,.55)*drift + vec3f(.041,.048,.059)*land.snow*soil;
    }
    // Roll off only positive light on pale snow to keep the crest texture.
    let gain = lit-color;
    let headroom = 1.-smoothstep(vec3f(.69),vec3f(1.),color);
    return clamp(color + min(gain,vec3f(0.)) + max(gain,vec3f(0.))*headroom,vec3f(0.),vec3f(1.));
}

// These scans contain long straight seams in both colour and displacement.
// The rotated broad octave projects them across entire valleys. At oblique
// scales keep their mean material and vary it with isotropic ground grain.
fn ground_sample(world:vec3f, mpp:f32, layer:i32) -> PbrSample {
    let period=biome_span(layer);
    let tilt=1.-smoothstep(.86,.995,view.chart_origin.z);
    let tilted=(layer==BIOME_MARSH_WET || layer==BIOME_STEEP_ROCK) && tilt>0.;
    var surface:PbrSample;
    if tilted {
        let mean=pbr_at(vec2f(.5),layer,period,period);
        let reach=mpp/max(.5,view.chart_origin.z);
        let grain=ground_field(world*(EARTH/317.))*(1.-smoothstep(94.,212.,reach));
        let mottling=ground_field(world.yzx*(EARTH/963.))*(1.-smoothstep(300.,650.,reach));
        let variation=.13*grain+.07*mottling;
        surface=PbrSample(mean.albedo*(1.+variation),mean.height+variation,
            vec2f(0.),mean.roughness,mean.ao);
        if tilt>=1. {return surface;}
    }
    let scan=sample_pbr_layer(world,mpp,layer,period);
    if !tilted {return scan;}
    return PbrSample(mix(scan.albedo,surface.albedo,tilt),mix(scan.height,surface.height,tilt),
        scan.normal_xy*(1.-tilt),mix(scan.roughness,surface.roughness,tilt),mix(scan.ao,surface.ao,tilt));
}

// The fourth component carries the scan's lighting relative to the DEM.
// Recover its lost share after the biome colour replaces the substrate.
fn ground_motif(base: vec3f, ll: vec2f, world: vec3f, land: LandCover,
                slope: vec2f, height: f32, form: vec3f, fine: LandscapeLayer, water: f32, mpp: f32,
                unrecorded: f32, ground_gain: f32) -> vec4f {
    if view.road_layer.x==4u {return vec4f(land.urban,land.grass+land.crop,land.forest,0.);}
    let near_gain = closeup_weight(mpp)*fine.weight*(1.-smoothstep(.02,.28,water))
        * (1.-smoothstep(.035,.44,land.urban));
    let grade = length(slope);
    let top3 = select_top3_biomes(land, grade, height, abs(ll.y), water);
    let idx = top3.idx;
    let top_w = top3.weights;

    let neutral = PbrSample(base,.5,vec2f(0.),.82,1.);
    var samples=array<PbrSample,3>(neutral,neutral,neutral);
    for (var i=0u; i<3u; i++) {
        if top_w[i]>0. {samples[i]=ground_sample(world,mpp,idx[i]);}
    }
    let p0=samples[0];
    let p1=samples[1];
    let p2=samples[2];

    let h_vec = vec3f(p0.height,p1.height,p2.height);
    let h_mod = mix(vec3f(1.),.72 + .56 * h_vec,1. - smoothstep(35.,180.,mpp));
    let weighted = top_w * h_mod;
    let bw = weighted / max(.0001,dot(weighted,vec3f(1.)));
    let confidence = smoothstep(0.,.18,dot(top_w,vec3f(1.)));

    let pbr_albedo = mix(base,p0.albedo * bw.x + p1.albedo * bw.y + p2.albedo * bw.z,confidence);
    let pbr_nxy = (p0.normal_xy * bw.x + p1.normal_xy * bw.y + p2.normal_xy * bw.z) * confidence;
    let pbr_rough = mix(.82,clamp(p0.roughness * bw.x + p1.roughness * bw.y + p2.roughness * bw.z,.08,.98),confidence);
    let pbr_ao = mix(1.,clamp(p0.ao * bw.x + p1.ao * bw.y + p2.ao * bw.z,.15,1.),confidence);

    let unsettled = unrecorded * (1. - smoothstep(5., 24., mpp));
    let urban_tint = mix(pbr_albedo, mix(BUILT_GROUND, vec3f(.543,.509,.431), unsettled), land.urban * .35);
    let macro_luma = max(.12, dot(urban_tint, vec3f(.299, .587, .114)));
    let matched_pbr = clamp(urban_tint * mix(vec3f(1.), base / vec3f(macro_luma), .58), vec3f(0.), vec3f(1.));

    let material_support = 1. - smoothstep(200.,760.,mpp);
    let theme = map_theme();
    let damp = smoothstep(.04,.50,land.damp);
    let substrate = max(.72,land.regional);
    let detail_slope = mix(slope,form.xy,near_gain);
    if theme.realistic < .5 {
        let m = view.viewport.z*EARTH;
        let zoom = oil_zoom_weights(m);
        let oil_target = oil_biome_palette(idx.x)*bw.x + oil_biome_palette(idx.y)*bw.y
            + oil_biome_palette(idx.z)*bw.z;
        let scan_support = material_support*ground_gain;
        let binder = mix(base,matched_pbr,dot(zoom,vec3f(0.,.26,.15))*scan_support*confidence);
        let pigment = mix(binder,oil_target,dot(zoom,vec3f(0.,.54,.62))*ground_gain*confidence);
        var residual = 0.;
        if zoom.z > 0. && scan_support > 0. {
            if bw.x > 0. { residual += oil_layer_residual(p0,idx.x)*bw.x; }
            if bw.y > 0. { residual += oil_layer_residual(p1,idx.y)*bw.y; }
            if bw.z > 0. { residual += oil_layer_residual(p2,idx.z)*bw.z; }
            residual = clamp(residual,-.09,.09)*scan_support*confidence;
        }
        // Keep the measured relief in the binder. Lay one coat of directional
        // paint after the biome, farm, and snow layers have been resolved.
        var paint = pigment+vec3f(residual*.76*zoom.z);
        let contour_mix = smoothstep(45.,215.,mpp);
        let fine_ink = atlas_elevation_ink(height,grade,mpp,100.);
        let index_ink = atlas_elevation_ink(height,grade,mpp,500.);
        let contours = (fine_ink * (1. - contour_mix) * .10 + index_ink * .14)
            * (1. - smoothstep(340.,760.,mpp)) * (1. - land.snow * .36);
        // Reserve contour ink for the overhead atlas.
        paint *= 1.-contours*ground_gain*smoothstep(.90,.995,view.chart_origin.z);
        paint = mix(paint,paint*vec3f(.73,.86,.82),damp*scan_support*.36);
        if near_gain > 0. {
            paint = mix(paint,closeup_surface(paint,world,land,form,height,mpp,pbr_nxy,0.),near_gain*ground_gain);
        }
        return vec4f(clamp(mix(base,paint,oil_dry(water)),vec3f(0.),vec3f(1.)),0.);
    }

    // The natural theme retains measured albedo, normal, AO and roughness.
    // The low-amplitude substrate grain also covers the pack's flat-normal
    // fallback without introducing atlas contours or paper into this theme.
    let pp = world * (EARTH / 635.);
    let stone_grain = ground_field(pp * vec3f(.84,1.19,1.03));
    let broad_grain = ground_field(pp.zxy * .39 + vec3f(1.7,4.1,8.9));
    let micro_support = 1. - smoothstep(44.,215.,mpp);
    let relief_grain = broad_grain * .61 + stone_grain * .39 * micro_support;
    let arable_shift = natural_arable_variation(world,mpp,land.crop + land.grass * .65,land.urban,grade,theme.field_contrast);
    let pigment = mix(base,matched_pbr,material_support * .78 * substrate * confidence);
    let albedo = pigment * (1. + (relief_grain * .18 + arable_shift.x) * material_support);
    let geometry = normalize(vec3f(-detail_slope * 1.56,1.));
    let normal_amp = theme.normal_strength * mix(.25,.88,1. - smoothstep(36.,620.,mpp))
        * (1. - land.snow * .25);
    let normal = normalize(vec3f(geometry.xy + pbr_nxy * normal_amp,geometry.z));
    let diffuse = max(0.,dot(normal,LANDSCAPE_SUN));
    let relief = (diffuse - LANDSCAPE_SUN.z) * .72;
    let ao = mix(1.,pbr_ao,.40 * material_support);
    let rough = mix(.82,pbr_rough,material_support * .90);
    let pitch = sqrt(max(0.,1. - view.chart_origin.z * view.chart_origin.z));
    let view_dir = normalize(vec3f(0.,-pitch,max(.30,view.chart_origin.z)));
    let half_dir = normalize(LANDSCAPE_SUN + view_dir);
    let specular = pow(max(dot(normal,half_dir),0.),mix(170.,13.,rough))
        * pow(1. - rough,2.1) * diffuse * material_support * .44;
    let grazing = pow(1. - max(dot(normal,view_dir),0.),4.) * pow(1. - rough,2.)
        * material_support * .23;
    var lit = albedo * (1. + clamp(relief,-.36,.31)) * ao;
    lit = mix(lit,lit * .78,damp * material_support * .39);
    lit = mix(lit,vec3f(.62,.75,.86),grazing) + vec3f(1.,.97,.92) * specular;
    if near_gain > 0. {
        lit = mix(lit,closeup_surface(lit,world,land,form,height,mpp,pbr_nxy,1.),near_gain);
    }
    // Carry a bounded part of the sampled displacement through the biome
    // replacement. Rougher surfaces scatter the crest light more evenly.
    let tooth=clamp(dot(bw,h_vec)-.5,-.24,.24)*confidence;
    let grain_light=tooth*(.11+.21*(1.-rough)*diffuse);
    let scan_light=.72*(diffuse-max(0.,dot(geometry,LANDSCAPE_SUN)))+.40*(ao-1.)+grain_light;
    return vec4f(clamp(lit,vec3f(0.),vec3f(1.)),clamp(scan_light,-.12,.12));

}

// Layer 1. CRU CL 2.0, annual moisture, sea-level temperature and
// first harmonic of precipitation. Half-degree land cell centres.
fn climate_cell(p:vec2i)->vec4f {
    let idx=u32(clamp(p.y,0,359)*720+(p.x+720)%720);
    let word=city_water[arrayLength(&city_water)-259204u+idx];
    if word==0u {
        let lat=abs(89.75-.5*f32(p.y));
        return vec4f(.49,(73.-.009*lat*lat)/90.,.5,.5);
    }
    return unpack4x8unorm(word);
}

struct Habitat {
    moisture:f32, heat:f32, rain:f32, savanna:f32,
    desert:f32, sand:f32, plateau:f32, treeline:f32, snowline:f32, permanent:f32,
    climate_moisture:f32, climate_rain:f32,
};

// Retain gaps in the stand field. Only the surveyed forest interior can
// carry a lower tier between packed groups. A damp bank alone cannot
// supply the climatic moisture needed to admit that tier.
fn forest_reserve(pattern:vec2f,mpp:f32)->f32 {
    return .08*(1.-smoothstep(80.,125.,mpp))*smoothstep(.22,.43,pattern.x);
}

fn humid_interior(land:LandCover,site:Habitat,grade:f32,h:f32)->f32 {
    // habitat_at fades savanna to zero at .78 forest. Start here so
    // the two habitats never overlap, without testing float equality.
    return smoothstep(.78,.96,land.forest)*smoothstep(.63,.74,site.climate_moisture)
        *smoothstep(.52,.94,site.heat)*(1.-smoothstep(.035,.17,grade))
        *(1.-smoothstep(800.,1700.,h));
}

// Both the coarse elevation fallback and detailed chart use these two
// altitudes. Rainfall is expressed as a bounded moisture index.
fn snow_limits(latitude:f32,moist:f32)->vec2f {
    let lat=abs(latitude);
    let permanent=clamp(5780.-.73*lat*lat-6.*lat+1400.*(.46-moist),80.,6200.);
    let summer=cos((local_season(latitude)-1.)*PI*.5);
    let winter=(1.-summer)*.5*smoothstep(20.,55.,lat);
    return vec2f(permanent,permanent-winter*mix(2550.,4100.,moist));
}

fn climate_at(ll:vec2f)->vec4f {
    let uv=(vec2f(ll.x,-ll.y)+vec2f(180.,90.))*2.-.5;
    let p=vec2i(floor(uv));
    let f=fract(uv);
    return mix(mix(climate_cell(p),climate_cell(p+vec2i(1,0)),f.x),
                    mix(climate_cell(p+vec2i(0,1)),climate_cell(p+vec2i(1,1)),f.x),f.y);
}

fn seasonal_rain(climate:vec4f)->f32 {
    let angle=(view.north.w-.5)*PI/6.;
    return dot(climate.zw*2.-1.,vec2f(cos(angle),sin(angle)));
}

fn habitat_at(ll:vec2f,h:f32,grade:f32,cover:LandCover)->Habitat {
    let climate=climate_at(ll);
    let lat=abs(ll.y);
    let annual=90.*climate.y-45.-.0065*h;
    let rainfall=seasonal_rain(climate);
    let moist=clamp(climate.x+.25*cover.damp,0.,1.);
    let heat=smoothstep(9.,23.,annual);
    let seasonal=1.-smoothstep(12.,34.,lat);
    let savanna=heat*smoothstep(.19,.40,moist)*(1.-smoothstep(.53,.71,moist))
        *(1.-smoothstep(.28,.78,cover.forest));
    let arid=(1.-smoothstep(.14,.40,moist))*(1.-smoothstep(52.,68.,lat));
    let desert=arid*smoothstep(.09,.78,cover.bare+.5*cover.shrub+.24*arid);
    let sand=smoothstep(.24,.84,cover.bare)*(1.-smoothstep(.022,.12,grade))
        *smoothstep(-3.,23.,annual)*(1.-smoothstep(.10,.285,moist));
    let plateau=smoothstep(1250.,3500.,h)*(1.-smoothstep(.095,.33,grade));
    let limits=snow_limits(ll.y,moist);
    let permanent=limits.x;
    let snowline=limits.y;
    let treeline=min(permanent-400.,max(0.,(annual+.0065*h-3.+9.*(1.-seasonal))/.0065));
    return Habitat(moist,heat,clamp(moist+rainfall*.67,0.,1.),savanna,
        desert,sand,plateau,treeline,snowline,permanent,climate.x,clamp(climate.x+rainfall*.67,0.,1.));
}

// Switch to the second tangent only where the first is foreshortened.
fn sand_crossfade(world:vec3f)->f32 {
    return smoothstep(.58,.91,abs(dot(world,SAND_AXIS)));
}

// A wide lit flank and a short return of pigment. The same two
// physical scales are filtered by footprint in both styles. Only the
// paint profile changes, never the terrain normal or horizon.
fn dune_light(world:vec3f,mpp:f32,drift:f32,detail:f32,sweep:f32,
              exposure:f32,oil:bool)->vec3f {
    let t=world*EARTH;
    let bend=ground_field(t.yzx/1230.);
    let ripple=ground_field(t/415.);
    let u=dot(t,SAND_AXIS);
    let v=dot(t,SAND_CROSS);
    let turn=sand_crossfade(world);
    let east=oil_unit(vec3f(world.z,0.,-world.x));
    let sun=east*LANDSCAPE_SUN.x+cross(world,east)*LANDSCAPE_SUN.y;
    let side=vec2f(dot(sun,SAND_AXIS),dot(sun,SAND_CROSS));
    // Vary spacing across a bank and the run of each pull along it.
    // Both envelopes drift through the crest phase, so neighbouring
    // flanks need not widen, turn or trail off together.
    let across=vec2f(u/965.,v/1210.);
    let along=vec2f(v,u);
    let fan=sin(2.31*across+along/2120.+1.25*drift+.83*bend);
    let run=sin(1.19*across-along/1140.+2.14*sweep+.64*bend);
    let phase=2.*PI*across+2.9*sweep+1.7*drift+.72*bend+.94*fan+.81*run;
    let face=sin(phase);
    let roll=cos(phase);
    let lit=face*side;
    let width=.30+.12*run;
    let blade=smoothstep(-width,width,lit)-.5;
    let taper=smoothstep(vec2f(-.76),vec2f(.25),.61*run-.46*fan+.52*bend+.17*ripple);
    let profile=mix(lit,blade,select(.08,.55,oil))*(1.+(.61+.27*fan)*roll)
        *(.14+.98*taper);
    let bank=mix(profile.x,profile.y,turn);
    let reach=.71*sweep+.61*drift+.43*bend+clamp(4.*exposure,-.21,.21);
    let group=smoothstep(-.24,.43,reach+.12*ripple);
    // Leave space between groups. Short strokes trail just one part
    // of the long pull and disappear before the broad face does.
    let flecks=smoothstep(.01,.54,bend-.36*drift+.21*ripple);
    let teeth=face*(2.*roll-.76)*taper;
    let grain=mix(teeth.x,teeth.y,turn)*flecks*(1.-smoothstep(32.,75.,mpp));
    let mass=bank*select(.112,.171,oil)*group;
    let pigment=detail*(1.-smoothstep(71.,119.,mpp))
        *(mass+select(.024,.013,oil)*grain+.023*ripple);
    // Preserve the signed flanks before the fixed brush light. The two
    // projections share the pigment's phase, taper and tangent handoff.
    var flank=vec2f(0.);
    if oil && alpine_view() {
        let lobes=face*(1.+(.61+.27*fan)*roll)*(.14+.98*taper);
        let axis=mix(SAND_AXIS*lobes.x,SAND_CROSS*lobes.y,turn);
        flank=vec2f(dot(axis,east),dot(axis,cross(world,east)))*group;
    }
    return vec3f(pigment,flank);
}
struct BiomeWeights {
    open:vec4f, // grassland, savanna, mobile sand, stony desert
    upland:vec2f, // plateau, woodland
    soil:f32,
    bare:vec2f, // measured bare portions of plateau and soil, already counted above
    marsh:f32, // wet share when joining the other pigments, independent of scan selection
};

// A shared, oblique division inside each pair makes adjacent plots
// complementary. Unsplit pairs form longer uninterrupted fields.
// Return plot number, nearest boundary distance in metres and position
// across the actual holding (-1 to 1), plus width at its centreline.
// A merged pair has no centre seam and carries the full double width.
fn field_division(at:f32, unit:f32, salt:u32, lateral:f32, merge:f32)->vec4f {
    let pair=floor(at*.5);
    let id=salt+bitcast<u32>(i32(pair))*39119u;
    let position=at-2.*pair;
    let centre=mix(.60,1.40,landscape_random(id));
    let cut=centre+.26*(landscape_random(id+241u)-.5)*lateral;
    let divided=landscape_random(id+73u)>=merge;
    let gap=min(position,2.-position);
    let upper=divided && position>=cut;
    let start=select(0.,cut,upper);
    let end=select(2.,cut,divided && !upper);
    return vec4f(pair*2.+select(0.,1.,upper),
        unit*select(gap,min(gap,abs(position-cut)),divided),
        2.*(position-start)/max(.001,end-start)-1.,
        unit*select(2.,select(centre,2.-centre,upper),divided));
}

// Warped seed cells span about 7–10 km at the equator. Only the seed
// address wraps. The displacement remains continuous at the dateline.
fn field_parcels(ll:vec2f, world:vec3f, drift:f32, mpp:f32, season:vec3f, slope:vec2f,
                 relief_gain:f32,oil:bool,damp_crop:f32,damp_bank:f32)->vec4f {
    let bend=ground_field(world.yzx*(EARTH/4530.));
    let q=ll*vec2f(4096./360.,2730./180.)+vec2f(bend*.092+.015*drift,.023*drift-.06*bend);
    let cell=vec2i(floor(q));
    var nearest=4.;
    var second=4.;
    var delta=vec2f(0.);
    var district=0u;
    for(var y=-1;y<=1;y++) {
        for(var x=-1;x<=1;x++) {
            let offset=vec2i(x,y);
            let address=bitcast<vec2u>(cell+offset);
            let key=landscape_seed(vec2u(address.x&4095u,address.y));
            let pos=.18+.64*vec2f(landscape_random(key),landscape_random(key+723u));
            let v=fract(q)-vec2f(offset)-pos;
            let r=dot(v,v);
            second=min(second,max(nearest,r));
            if r<nearest {nearest=r;delta=v;district=key;}
        }
    }

    // Give each catchment its own bearing, row spacing and mixture of crops.
    let angle=PI*landscape_random(district+313u);
    let axis=vec2f(cos(angle),sin(angle));
    let metres=delta*vec2f(2.*PI*EARTH/4096.*max(.15,cos(radians(ll.y))),PI*EARTH/2730.);
    let local=vec2f(dot(metres,axis),dot(metres,vec2f(-axis.y,axis.x)));
    // Split groups of fields before splitting individual parcels. Neighbouring
    // holdings share the bend along a valley but not a continuous row seam.
    let width=mix(235.,596.,landscape_random(district+31u));
    let lane=ground_field(world.zxy*(EARTH/2380.)+bend*.53);
    let reach=local.x/(width*4.8)+.13*drift;
    let estate=field_division(reach,width*4.8,district+1547u,drift,.18);
    let owner=district+bitcast<u32>(i32(estate.x))*31943u;
    let step=width*mix(.68,1.34,landscape_random(owner+421u));
    // Tilt each holding about its own origin. A shift shared across its
    // width keeps the furrow and the cut of the parcel in the same frame.
    let turn=.41*(landscape_random(owner+73u)-.5);
    let offset=(reach-estate.x-.5)*width*4.8;
    let cross_distance=local.y-turn*offset+step*(.11*drift+.15*lane);
    let across=cross_distance/step+landscape_random(owner);
    let strip=field_division(across,step,owner,drift*2.,.34);
    let row=owner+bitcast<u32>(i32(strip.x))*12517u;
    let span=step*mix(.82,2.10,landscape_random(row+790u));
    let lateral=across-strip.x-.5;
    let along=(local.x+turn*lateral*step)/span+landscape_random(row)+.09*drift+.14*lane;
    let lot=field_division(along,span,row+643u,lateral,.24);
    let plot=row+bitcast<u32>(i32(lot.x))*24133u;
    let interior=smoothstep(0.,1.18*mpp,min(strip.y,lot.y));
    let seam=smoothstep(0.,.0012*mpp,second-nearest)*smoothstep(0.,1.8*mpp,estate.y);
    let plot_load=landscape_random(plot+111u);
    let holding=landscape_random(owner+31u);
    let strip_load=landscape_random(row+439u);
    // Keep the broad wash coherent across the ends of several lots.
    // Retire individual plot contrasts before the whole holding recedes.
    let resolved=smoothstep(1.65,5.4,min(step,span)/mpp);
    let detail=resolved*(1.-smoothstep(62.5,122.,mpp));
    let wash=.15*landscape_random(district+99u)+.35*holding+.25
        +.11*bend+.16*lane+.09*drift;
    let plot_detail=select(0.,detail,oil);
    let ripeness=wash+(.23+.77*detail)*((.21-.09*plot_detail)*(strip_load-.5)
        +(select(.22,.14,oil)+.14*plot_detail)*(plot_load-.5));
    var tint=mix(vec3f(.201,.388,.171),vec3f(.548,.656,.282),smoothstep(.12,.62,ripeness));
    tint=mix(tint,vec3f(.836,.716,.436),smoothstep(.54,.81,ripeness));
    let fallow=smoothstep(.78,.96,landscape_random(plot+57u)+.09*drift);
    let stubble=mix(.13,fallow,.21+.79*detail);
    tint=mix(tint,vec3f(.743,.568,.384),stubble);
    // Keep a shared soil colour between adjacent plots. Let the broader
    // strips carry the wash after individual furrows become subpixel.
    let spacing=clamp(step*(.31+.29*strip_load),107.,248.);
    // Keep long strips on the holding's bearing. Shorter plots can be
    // worked from the end. The choice is fixed per plot at every scale.
    // Use the joined dimensions, stable along the oblique cut. Only
    // nearly square plots vary their direction with the existing load.
    let transverse=select(span<1.56*step && .39*holding+.61*plot_load>.53,
        lot.w<strip.w*(.77+.56*plot_load),oil);
    let stroke_uv=select(vec2f(local.x/(span+253.),cross_distance/spacing),
        vec2f(cross_distance/(step+253.),-local.x/spacing),transverse);
    let furrow=ground_field(vec3f(stroke_uv,bend*1.4));
    let brush=smoothstep(1.65,4.1,spacing/mpp)*interior*detail;
    let cross_row=vec2f(-axis.y,axis.x)-axis*turn;
    let rim=clamp(-dot(slope,cross_row)*dot(cross_row,LANDSCAPE_SUN.xy)*9.,-.35,.35);
    let broken=smoothstep(-.33,.39,lane+.53*bend+.26*drift);
    var bed=mix(season,vec3f(.346,.453,.219),.12+.10*lane)+vec3f(.068,.059,.033)*bend;
    // Keep the original maturation and fallow pattern. Moist loam cools
    // the base even where the standing crop has already turned to straw.
    if damp_crop>0. {
        let loam=vec3f(.395,.374,.266)+.30*(season-vec3f(.5));
        let stalk=mix(vec3f(.207,.414,.241),vec3f(.682,.622,.326),smoothstep(.32,.83,ripeness));
        bed=mix(bed,mix(loam,vec3f(.305,.432,.282),.58*(1.-stubble)),.76*damp_crop);
        tint=mix(tint,mix(stalk,loam,stubble),damp_crop);
    }
    // Keep the light of a tilled plot distinct from the shared grade.
    // A transverse pass catches the sun on the short side of the plot.
    let cut=select(cross_row,axis+turn*cross_row,transverse);
    let furrow_light=clamp(-dot(slope,cut)*dot(cut,LANDSCAPE_SUN.xy)*9.,-.35,.35);
    let strip_light=(strip_load-.5)*(.61+.39*holding-.29*plot_detail)+.57*furrow_light
        +(.53+.29*plot_detail)*(plot_load-.5)*interior;
    let coat=mix(bed,tint,(.19+.32*broken)*mix(.31,1.,resolved));
    var crop=coat+vec3f(.059,.056,.036)*strip_light*detail;
    if oil {
        // Draw on the actual divided or merged strip. A group shares
        // the loaded side, but each pull releases at a different point.
        let hand=select(-1.,1.,turn>0.);
        let pull_axis=select(vec2f(lot.z,strip.z),vec2f(strip.z,-lot.z),transverse)*hand;
        let advance=pull_axis.x+.26*furrow;
        let tip=smoothstep(-.64,.58+.35*plot_load,advance);
        let across_blade=pull_axis.y+.26*furrow+.19*advance-.47*(strip_load-.5);
        let breadth=(.57+.46*plot_load)*(1.-.56*tip);
        let heel=1.-smoothstep(.14*breadth,breadth,abs(across_blade));
        let loaded=smoothstep(.18,.81,.41*holding+.59*strip_load+.38*lane);
        let pull=detail*interior*(.35+.65*loaded)*(1.-.55*fallow);
        let plane=(heel-.32)*(.94-.57*tip)+.38*furrow+.62*furrow_light;
        let paint=mix(vec3f(.074,.104,.062),vec3f(.143,.110,.068),smoothstep(.28,.72,wash));
        // Catch ochre on one side of a few long heels. Lose the edge
        // before the tip and at the ends of a holding.
        let lip=1.-smoothstep(.04,.37,abs(across_blade-.42*breadth));
        let pickup=smoothstep(.52,.88,.54*plot_load+.46*loaded+.28*furrow);
        crop+=paint*pull*plane+vec3f(.166,.133,.082)*brush*lip*pickup*(1.-tip)*(1.-.66*damp_crop);
        // Carry a broken hollow under the same pull. Release the pigment
        // on stubble and at the ends instead of repeating a row pattern.
        let groove=smoothstep(.04,.43,-furrow-.24*furrow_light+.13*bend);
        let cut_load=brush*pull*(.36+.64*broken)*(1.-.54*stubble);
        crop+=cut_load*(vec3f(.083,.073,.047)*heel*(1.-tip)*pickup
            -vec3f(.119,.098,.065)*groove*(.72+.28*damp_crop));
    } else {
        // The same elongated furrow sample carries broken strips of
        // exposed earth through the seasonal colour. Retain tilled soil
        // on fallow plots without drawing a second set of parallel rows.
        let rake=smoothstep(-.24,.22,furrow+.09*strip.z-.06*lot.z)-.5;
        let soil=vec3f(.46,.341,.224)+.24*(season-vec3f(.5));
        let exposure=brush*(.21+.29*fallow)*(.5-rake);
        crop=mix(crop,soil,exposure)+vec3f(.089,.078,.055)*brush*rake*(1.+rim);
    }
    var pigment=mix(bed,crop,(.90+.10*interior)*(.22+.78*seam))*(1.+.058*drift);
    // A signed light term travels separately from the crop colour. On
    // seasonal snow only the turn of the surface should remain visible.
    var relief=0.;
    if relief_gain*seam*detail>0. {
        let reach_m=min(.23*step,spacing*(.31+.20*holding));
        let resolved_bank=smoothstep(.63,2.12,reach_m/mpp);
        let distance_m=vec2f(strip.y,lot.y);
        let band=1.-smoothstep(vec2f(.12*reach_m),vec2f(reach_m),distance_m);
        // Filter the signed bank across its own centre. Only the other
        // boundary tapers the whole band, so its crest survives at 48 m.
        let ends=smoothstep(vec2f(0.),vec2f(1.42*mpp),distance_m.yx);
        let shoulder=band*ends*smoothstep(vec2f(0.),vec2f(.52*mpp),distance_m);
        let side=clamp(-1.75*vec2f(strip.z,lot.z),vec2f(-1.),vec2f(1.));
        let exposure=vec2f(dot(cross_row,LANDSCAPE_SUN.xy),
            dot(axis+turn*cross_row,LANDSCAPE_SUN.xy));
        // Break up the runs with the existing field stroke. Ease off at
        // corners and where the district changes bearing. Short ends and
        // long banks do not both receive a continuous outline.
        let run=smoothstep(-.23,.29,furrow+.38*lane+.47*(strip_load-.5));
        // Catch the short return on the adjoining lot, without
        // outlining both sides of an entire holding.
        let end_load=.64*(1.-run)+.25*plot_detail*run*plot_load;
        let pressure=select(vec2f(run,end_load),vec2f(end_load,run),transverse);
        let banks=dot(shoulder*side*exposure,pressure);
        // Darken the sheltered shoulder only. This travels with the
        // existing broken bank and disappears under snow with the crop.
        pigment-=vec3f(.133,.099,.048)*(damp_bank*detail*seam*resolved_bank*max(0.,-banks));
        if oil {
            let bank_load=detail*seam*resolved_bank*(.22+.78*broken)*(1.-.52*stubble);
            pigment+=bank_load*(vec3f(.096,.082,.049)*max(0.,banks)
                +vec3f(.112,.096,.065)*min(0.,banks)*(1.-.64*damp_bank));
        }
        let edge=resolved_bank*banks*(1.+rim)*(.64+.36*broken)*select(1.27,1.16,oil);
        let pass_light=select(.59,.36,oil)*furrow+.33*rim+.15*(strip_load-.5);
        relief=relief_gain*seam*(detail*edge+brush*pass_light*(1.-.53*fallow));
    }
    return vec4f(pigment,relief);
}

// Dual of the triangular lattice. Each vertex owns a hexagonal region.
// Neighbours share the edge taps. Their three colour classes select
// 1 : sqrt(3) : sqrt(8.25) frequencies independently of the random artwork.
fn ground_cell(id:vec2i, delta:vec2f, first:i32, scale:f32) -> vec3f {
    let key=landscape_seed(bitcast<vec2u>(id));
    let angle=2.*PI*landscape_random(key+17u);
    let axis=vec2f(cos(angle),sin(angle));
    let phase=vec2f(landscape_random(key+83u),landscape_random(key+719u));
    let variant=i32(3.*landscape_random(key+163u));
    let band=((id.x-id.y)%3+3)%3;
    let rate=vec3f(1.,1.7320508,2.8722813)[band];
    let offset=vec2f(delta.x+.5*delta.y,.8660254*delta.y);
    let uv=phase+mat2x2f(axis,vec2f(-axis.y,axis.x))*offset*(rate*scale);
    // Each 256 square has four wrapped texels on every side.
    return textureSampleLevel(terrain_world,linear,(fract(uv)*256.+4.)/264.,first+variant,0.).rgb;
}

fn ground_plane(q:vec2f, first:i32, scale:f32)->vec3f {
    let grid=vec2f(q.x-.57735027*q.y,1.15470054*q.y);
    let cell=vec2i(floor(grid));
    let f=fract(grid);
    let upper=f.x+f.y>1.;
    let corner=select(vec2i(0),vec2i(1),upper);
    let bary=vec3f(abs(1.-f.x-f.y),select(f.x,1.-f.y,upper),select(f.y,1.-f.x,upper));
    let w=bary*bary;
    let a=ground_cell(cell+corner,f-vec2f(corner),first,scale);
    let b=ground_cell(cell+vec2i(1,0),f-vec2f(1.,0.),first,scale);
    let c=ground_cell(cell+vec2i(0,1),f-vec2f(0.,1.),first,scale);
    return (a*w.x+b*w.y+c*w.z)/dot(w,vec3f(1.));
}

// Blend projections only near the cube diagonals. Earth-fixed coordinates
// keep cell addresses continuous across the date line and both poles.
fn ground_colour(p:vec3f, planes:vec3f, first:i32, scale:f32)->vec3f {
    var color=vec3f(0.);
    let axes=mat3x2f(p.zy,p.xz,p.xy);
    for (var i=0u; i<3u; i++) {
        if planes[i]>0. {color+=planes[i]*ground_plane(axes[i],first,scale);}
    }
    return color;
}

fn ground_variants(base:vec3f,world:vec3f,land:LandCover,w:BiomeWeights,
                   farm:f32,snow:f32,drift:f32,fine:f32,wet:f32,steppe:f32,
                   restore:f32)->vec3f {
    let n=abs(world);
    let edge=max(n.x,max(n.y,n.z));
    let mask=smoothstep(vec3f(edge-.105),vec3f(edge),n);
    let planes=mask/dot(mask,vec3f(1.));
    let p=world*(EARTH/3520.)+vec3f(.12,-.09,.07)*drift+vec3f(.018,.011,-.013)*fine;
    let open=1.-smoothstep(.07,.6,land.urban+land.damp);
    let frost=max(snow,w.upland.x);
    let wild=open*(1.-farm)*(1.-frost);
    let heath=clamp(land.shrub+.78*land.bare+w.open.w,0.,1.);
    let woods=wild*w.upland.y;
    let scrub=(wild-woods)*heath;
    let meadow=(wild-woods-scrub)*clamp(w.open.x+w.open.y+land.grass+.35*land.crop,0.,1.);
    var color=base;
    let weights=vec4f(meadow,scrub,woods,frost);
    // These nearest scans have colour only. Preserve the seasonal hue
    // even as the contribution of the observed light and dark patches
    // increases. Compress large departures from the local substrate.
    let contrast=weights*vec4f(.51,.64,.83,0.)*restore;
    var grain_light=0.;
    for (var i=0;i<4;i++) {
        if weights[i]<=.001 {continue;}
        // Vary grain inside the cell, preserving its neighbours and phases.
        let scale=select(.18,mix(.18,.32,steppe),i==0);
        let art=ground_colour(p,planes,2+3*i,scale);
        let delta=dot(art-base,OIL_LUMA);
        grain_light+=contrast[i]*delta/(1.+3.6*abs(delta));
        if i==0 {
            let hue=vec3f(.06,-.018,.012)*(.42-wet);
            // The regional dry-season hue should survive the scanned
            // ground layer, especially on land shared with pasture.
            let dry=max(steppe,w.open.y)*(1.-wet);
            let straw=mix(base,art+hue,.29-.17*dry)+.026*fine;
            let luma=dot(straw,vec3f(.2126,.7152,.0722));
            // HSV saturation is chroma / peak. Compensate for the peak
            // moving toward luminance while preserving the original luma.
            let peak=max(straw.x,max(straw.y,straw.z));
            let reduction=.19*steppe;
            let fade=reduction*peak/max(.0001,mix(luma,peak,reduction));
            let pigment=mix(straw,vec3f(luma),fade);
            color+=meadow*(pigment-base);
        } else if i==3 {
            color+=open*frost*(.118*(art-vec3f(.71,.72,.71))+.013*fine);
        } else {
            color+=weights[i]*select(.24,.18,i==2)*(art-base);
        }
    }
    return color+base*grain_light;
}

fn natural_weights(site:Habitat,land:LandCover,h:f32)->BiomeWeights {
    let wood=land.forest*(1.-smoothstep(site.treeline-300.,site.treeline+20.,h));
    let meadow=land.grass+.55*land.shrub+.10*land.crop;
    let dry=site.desert*(1.-land.damp);
    let open=vec4f(meadow*(1.-site.savanna),site.savanna*(meadow+.26),
        dry*site.sand,dry*(1.-site.sand));
    // Keep the plateau scan weight independent of its pigment. Only
    // the surveyed bare part follows the mineral bed onto a shoulder.
    let plateau=site.plateau*(1.-.64*dry);
    let mapped=classified_ground(land)-land.snow;
    let upland=vec2f(plateau*clamp(mapped,0.,1.),wood);
    let bare_soil=.60*land.bare*(1.-dry)*(1.-site.plateau);
    let soil=.10+.86*land.urban+.65*land.crop+bare_soil;
    let sum=dot(open,vec4f(1.))+dot(upland,vec2f(1.))+soil;
    let bare_plateau=max(0.,upland.x-plateau*clamp(mapped-land.bare,0.,1.));
    return BiomeWeights(open/sum,upland/sum,soil/sum,vec2f(bare_plateau,bare_soil)/sum,
        land.damp/(sum+land.damp));
}

fn mountain_stone(tone:f32)->vec3f {
    return mix(vec3f(.335,.347,.380),vec3f(.592,.558,.508),smoothstep(-.61,.60,tone));
}

// Layer 2. Shared DEM slope, signed curvature, snow retention and ice.
// All pigment structure is anchored to the unit sphere or elevation.
// Use the same snowline and exposed surface for both pigment and brush.
struct StrataPaint {
    color:vec3f,
    climate_moisture:f32,
    sheet:f32,
    mineral:vec2f,
    dry_face:f32,
    high_face:f32,
    terrain:f32,
    flow:vec4f,
    plants:vec4f,
    canopy_lay:f32,
    wet_lay:f32,
    sand_face:vec2f,
    weak_sheet:f32,
    sheet_lay:vec3f,
};

// Lighting only. The measured gradient and curvature used for cover,
// ice retention and the agricultural mask stay in their original frame.
struct SheetLight {
    tilt:vec2f,
    normal_slope:vec2f,
    ridge:f32,
    valley:f32,
    unresolved:f32,
};

struct MountainLight {
    wide: f32,
    change: f32,
    support: f32,
    steady: f32,
    recovery: f32,
    crest_delta: vec2f,
    shelter: vec3f, // opposed walls, direct horizon, one-sided sky loss
}

fn natural_strata(base:vec3f,ll:vec2f,world:vec3f,land:LandCover,
                  slope:vec2f,h:f32,ridge:f32,valley:f32,mpp:f32,farm:f32,rice:f32,oil:bool,
                  paint_slope:vec2f,residency:f32,scan_light:f32,bank_rise:f32,
                  bank_paint:vec3f,light_slope:vec2f,near_bend:f32,snow_light_frame:SheetLight,
                  slope_match:f32,face_support:f32,bend_support:f32,planes:MountainLight)->StrataPaint {
    let grade=length(slope);
    let site=habitat_at(ll,h,grade,land);
    let w=natural_weights(site,land,h);
    // Kilometre-scale swathes survive the handoff from scanned close-ups to
    // regional colours. Drop the short waves before they alias at coarse LOD.
    let country=ground_field(world*(EARTH/14800.));
    let drift=mix(ground_field(world*(EARTH/1840.)),country,smoothstep(345.,910.,mpp));
    let leaf_point=world.zxy*(EARTH/292.);
    var leaf_field=vec2f(0.);
    var humid=0.;
    if mpp<125. && land.forest>.78 {
        let margin=land.crop+land.urban+land.bare+land.snow+land.damp+farm;
        humid=humid_interior(land,site,grade,h)*(1.-smoothstep(0.,.05,margin))
            *(1.-smoothstep(80.,125.,mpp));
    }
    // Evaluate the same eight corners once. The second component is
    // the static 292 m field's derivative towards the landscape light.
    if humid>0. && land.damp<=0. {
        let east=oil_unit(vec3f(world.z,0.,-world.x));
        let sun=east*LANDSCAPE_SUN.x+cross(world,east)*LANDSCAPE_SUN.y;
        leaf_field=cloud_fold(leaf_point,vec3i(0),sun.zxy);
    } else {
        leaf_field.x=ground_field(leaf_point);
    }
    let fine=leaf_field.x*(1.-smoothstep(80.,235.,mpp));
    let grit=ground_field(world.yzx*(EARTH/134.))*(1.-smoothstep(48.,118.,mpp));
    let local=local_season(ll.y);
    let d=abs(vec4f(0.,1.,2.,3.)-local);
    let s=1.-smoothstep(vec4f(.08),vec4f(.92),min(d,4.-d));
    let grass=vec3f(.515,.615,.317)*s.x+vec3f(.31,.51,.253)*s.y
        +vec3f(.682,.56,.305)*s.z+vec3f(.54,.487,.357)*s.w;
    let wet=smoothstep(.25,.79,site.rain+.22*drift+.056*fine+.16*country);
    let savanna=mix(vec3f(.728,.568,.301),vec3f(.411,.477,.224),wet);
    let pasture=mix(grass,savanna,site.heat);
    let close=1.-smoothstep(80.,190.,mpp);
    let blade=1.+.155*country+.084*drift+(.12*fine+.08*grit)*(1.-.66*close);
    let riparian=smoothstep(.08,.59,land.damp)*(1.-smoothstep(.03,.19,grade));
    let meadow=mix(grass,vec3f(.55,.465,.268),.37*(1.-wet));
    let herb=mix(mix(meadow,savanna,site.heat),vec3f(.269,.418,.266),riparian*.51)*blade;
    let rubble=smoothstep(.018,.16,grade);
    let sweep=ground_field(world.yzx*(EARTH/6170.)+country*.51);
    // Sand and gravel share a broad substrate. The small octave used to
    // traverse almost the entire sand palette once per 1.84 km cell.
    // Reserve it for flecks inside the transition between broad deposits.
    let deposit=.64*country+.46*sweep;
    let broken_edge=1.-smoothstep(.045,.29,abs(deposit+.09*drift));
    let grains=drift*(.065+.14*broken_edge)+fine*(.027+.054*close*broken_edge);
    let stone=mix(vec3f(.443,.337,.266),vec3f(.637,.33,.164),site.heat)
        *(1.+.23*deposit+.29*grains+(.14*fine+.105*grit)*(.18+.82*rubble));
    let sand_base=mix(vec3f(.723,.481,.289),vec3f(.882,.733,.488),clamp(.58+deposit+grains,0.,1.));
    let high=mix(vec3f(.562,.457,.367),vec3f(.407,.492,.326),
        smoothstep(.23,.63,site.moisture+drift*.17+.23*country))*(1.+.14*fine+.09*ridge);
    let conifers=landscape_conifers(ll.y,h);
    let deciduous=vec3f(.313,.476,.192)*s.x+vec3f(.168,.344,.147)*s.y
        +vec3f(.573,.328,.108)*s.z+vec3f(.284,.242,.193)*s.w;
    let evergreen=mix(vec3f(.137,.259,.211),vec3f(.116,.321,.183),site.heat);
    let leaf=mix(deciduous,evergreen,max(conifers,site.heat));
    let grove=smoothstep(-.36,.45,drift+.53*fine+.22*country);
    let flatland=1.-smoothstep(.035,.17,grade);
    // Open the canopy colour on sun-facing shoulders. The broad, damp
    // hollows stay cool, even where the cover page has just one class.
    let exposure=-dot(light_slope,LANDSCAPE_SUN.xy);
    let aspect=clamp(exposure*3.8,-.42,.42);
    let shoulder=clamp(.51+aspect+.28*ridge-.26*valley+.23*sweep,0.,1.);
    let deep=leaf*(.87+.16*grove+.12*country+.10*sweep+.025*fine)
        +vec3f(.088,.064,.019)*shoulder;
    // Reuse the grouped crowns' acceptance curve for both the open
    // understory and the shade under a full stand. At regional distance
    // fade back into broad slope colour, not a uniformly dark cover cell.
    let fringe=1.-smoothstep(.17,.89,land.forest);
    let open_wood=site.heat*(1.-smoothstep(.52,.77,site.moisture));
    var crown_mass=0.;
    var canopy_lay=0.;
    var stand_edge=0.;
    var open_floor=0.;
    if land.forest>.035 && mpp<163. {
        let pattern=forest_patch(world);
        let packing=forest_packing(pattern);
        crown_mass=packing*mix(.62,1.,packing);
        stand_edge=pattern.y;
        // Estimate shelter from the existing patch and hollow. Only the
        // instance pass resolves individual sites and their clearances.
        let shelter=smoothstep(.60,.77,.74*pattern.x+.26*pattern.y
            +.19*max(land.damp,valley*flatland));
        let retention=woodland_retention(open_wood,site.desert,shelter);
        let lowland=flatland*(1.-smoothstep(800.,1700.,h))*(1.-farm)*(1.-riparian)
            *(1.-smoothstep(80.,125.,mpp))*(1.-land.snow)*smoothstep(.035,.27,land.forest);
        open_floor=lowland*open_wood*(1.-retention);
        let dense=moist_canopy(site.heat,site.moisture,land.forest,packing);
        crown_mass=mix(crown_mass,1.,.52*lowland*dense)*(1.-open_floor);
        // The mesh reserve limits work, not the amount of leaf shade.
        // Keep the deepest openings and ease back into the original
        // understory at a mixed edge. Only vary the forest pigment.
        if humid>0. {
            let interior=humid*smoothstep(.19,.41,pattern.x);
            let shelter_light=.48+.27*stand_edge+.12*(1.-shoulder);
            crown_mass=mix(crown_mass,1.,interior*shelter_light);
            canopy_lay=select(0.,interior,land.damp<=0.);
        }
    }
    let resolved_stand=(1.-smoothstep(102.,163.,mpp))*smoothstep(.035,.30,land.forest);
    let stand_gap=resolved_stand*(1.-crown_mass);
    let shade=mix(.24+.38*grove+.20*valley,crown_mass,resolved_stand);
    let openings=(1.-shade)*(.15+.19*flatland+.09*open_wood);
    let clearing=min(.87,.09+.13*flatland+.25*fringe+.13*shoulder+openings);
    let wood=mix(deep,herb,mix(clearing,.91,open_floor));
    let turf=herb*w.open.x+savanna*blade*w.open.y;
    // A contemporary built-cover cell is not a surveyed street in 1900.
    // Extend the valley palette through its mixed samples; the historical
    // town mask and its actual masonry are painted afterwards.
    let settled=flatland*smoothstep(.015,.45,land.urban+land.crop*.53);
    let plain=flatland*(1.-site.plateau)*(1.-site.desert)*(1.-land.snow);
    // Carry the same broad strokes through the fringe of the modern
    // built mask. Use the DEM hollow and damp cover already in this pass.
    let hollow=max(riparian,valley);
    let sweep_light=country+.81*sweep+.54*drift-.28*ridge;
    let low_green=smoothstep(-.28,.62,.83*sweep-.74*drift+.42*wet+.52*hollow);
    let ochre=mix(pasture,herb,.43)+vec3f(.068,.058,.037)*(country+sweep);
    let olive=mix(herb,vec3f(.337,.456,.237),.24+.17*hollow);
    let loam=mix(ochre,mix(pasture,olive,.09+.81*low_green)
        +vec3f(.123,.099,.067)*sweep_light+vec3f(.034,.029,.016)*fine,plain);
    let bedrock=mix(base,loam,(.80+.16*plain)*settled);
    let texture_relief=(.21*fine+.095*grit)*smoothstep(.045,.37,grade);
    let retain=1.-smoothstep(.22,.78,grade+texture_relief);
    let line=h+mix(drift*154.+fine*93.,country*120.+sweep*109.+drift*46.,flatland)
        -grade*345.-ridge*85.;
    let ice=max(land.snow,smoothstep(site.permanent-140.,site.permanent+260.,line));
    let snow=max(ice,smoothstep(site.snowline-230.,site.snowline+205.,line))*retain;
    farm_site.y=snow;
    let polar=smoothstep(59.,70.,abs(ll.y))*(1.-site.heat);
    let detail_gain=residency*(1.-smoothstep(80.,125.,mpp));
    let terrain=residency*(1.-farm)*(1.-polar)*(1.-smoothstep(.01,.22,max(snow,ice)))
        *(1.-smoothstep(.02,.44,land.urban));
    let dry_detail=detail_gain*(1.-farm)*(1.-polar)*(1.-smoothstep(.01,.22,max(snow,ice)))
        *(1.-smoothstep(.02,.44,land.urban+land.damp));
    let loose=site.desert*site.sand;
    // Hard ground can share a pixel with loose sand. Use its share of
    // the deposit before the distance and bare-cover fades are applied.
    let dry_scrub=(land.shrub+.42*land.grass)*(1.-smoothstep(.23,.49,site.moisture));
    let dry_face=terrain*slope_match*smoothstep(.08,.61,land.bare+dry_scrub)
        *(1.-smoothstep(.05,.54,loose))
        *(1.-smoothstep(.01,.18,land.forest+land.crop+land.damp+snow+ice));
    let exposed=max(land.bare,smoothstep(.15,.43,grade)*(1.-land.grass-land.shrub));
    let open_rock=1.-smoothstep(.05,.55,land.forest);
    let mineral=vec2f(1.-loose,loose)*exposed*dry_detail*open_rock;
    // At regional scale the fine scan is gone, but a measured bare plain
    // still takes a mineral brush. Keep the scan gain separate from it.
    let mineral_lay=terrain*land.bare*open_rock*(1.-smoothstep(.02,.44,land.urban+land.damp));
    // A sand-coloured slope can have a well-resolved aspect. Release
    // the long wind-aligned brush there, keeping the mineral pigment.
    let sand_slope=slope_match*dry_detail*open_rock;
    let mineral_paint=max(mineral,vec2f(1.-loose,loose)*mineral_lay)*vec2f(1.,1.-.68*sand_slope);
    var sand=sand_base;
    var sand_face=vec2f(0.);
    if w.open.z>.001 && mpp<119. {
        let drift_light=dune_light(world,mpp,drift,dry_detail,sweep,exposure,oil);
        let slope_light=clamp(2.8*exposure+.13*near_bend,-.14,.12);
        sand*=1.+mix(drift_light.x,slope_light,.77*sand_slope);
        if oil && alpine_view() {
            let other=land.grass+land.shrub+land.forest+land.damp+land.crop+land.urban+land.snow;
            let mobile=min(loose,w.open.z)*land.bare*dry_detail
                *(1.-smoothstep(.0,.12,other+snow+ice+farm))*(1.-smoothstep(71.,119.,mpp));
            // Give a resolved slope the entire turn. Suppress the phase
            // on broken ground even if the two measured slopes disagree.
            let resolved=smoothstep(.012,.052,max(grade,length(paint_slope)));
            let measured=-light_slope*6.4*slope_match;
            let turn=mix(.54*drift_light.yz,measured,resolved);
            sand_face=mobile*turn*inverseSqrt(1.+dot(turn,turn));
        }
    }
    // Exposed stone has less warm bounce than the neighbouring sand.
    // Let its measured aspect carry the cut, fading back on level soil.
    let shoulder_gain=mineral_lay*smoothstep(.007,.079,length(paint_slope));
    let stone_face=clamp(-dot(paint_slope,LANDSCAPE_SUN.xy)*3.8+.12*ridge,-.24,.24);
    let gravel=stone+shoulder_gain*(vec3f(-.048,.009,.038)
        +vec3f(.29,.24,.18)*stone_face);
    let upland=smoothstep(1400.,3400.,h);
    let stone_body=.76*country+.35*sweep+.49*drift;
    var pigment=turf+sand*w.open.z+gravel*w.open.w
        +high*w.upland.x+wood*w.upland.y+bedrock*w.soil;
    // As the slope eases, rock loses its cliff light but retains the
    // mineral colour of the same wall. Leave meadow and crop shares in
    // place, including in mixed cells. Keep part of the local soil scan.
    let talus=w.bare*vec2f(1.,.67*upland)*residency*(1.-polar)*(1.-farm);
    if talus.x+talus.y>0. {
        let stone_bed=mountain_stone(stone_body);
        pigment+=(stone_bed-high)*talus.x+(stone_bed-bedrock)*talus.y;
    }
    let sheet=flatland*ice;
    let ice_shade=smoothstep(.20,.59,-ridge)*ice*(1.-flatland);
    // Retain neutral occlusion in an ice hollow. The normal below
    // determines its sky colour, including on a sun-facing glacier.
    let snow_plane=detail_gain*(1.-polar)*(1.-farm)*(1.-sheet)
        *smoothstep(350.,1270.,h)*(1.-smoothstep(.01,.22,land.forest+land.urban+land.damp));
    let frost_bed=mix(vec3f(.912,.897,.858),vec3f(.77,.844,.889),ice);
    let fir=mix(smoothstep(.12,.8,land.forest),land.forest,flatland)*(1.-ice);
    let low_belt=1.-smoothstep(465.,1230.,h);
    // Restrict the shared dry pigment to contacts in the open lowlands.
    // Fade out before the seasonal snowline reaches the sample.
    let open_mix=select(0.,residency*close*flatland*low_belt*(1.-polar)
        *smoothstep(230.,345.,site.snowline-line),land.forest+land.damp+snow+ice<=0.);
    let open_cover=land.crop+land.grass+land.shrub;
    let low_floor=residency*close*flatland*low_belt*(1.-ice)*(1.-polar)
        *(1.-smoothstep(.02,.44,land.urban+land.bare));
    let fringe_floor=low_floor*(1.-.76*land.regional);
    // Quiet ice plains follow the DEM. Keep long changes of elevation
    // distinct from the small, cooler concavities on the same slope.
    // Only the shallow snow wash needs the filtered east derivative.
    // Escarpments and exposed rock keep the original measured normal.
    let level_snow=flatland*smoothstep(.72,1.,snow);
    let sheet_blanket=level_snow*(1.-land.forest);
    let weak_sheet=max(sheet,sheet_blanket)*(1.-smoothstep(.006,.035,grade));
    let sheet_exposure=mix(exposure,-dot(snow_light_frame.tilt,LANDSCAPE_SUN.xy),weak_sheet);
    // Only the unresolved component loses its grazing gain. A narrow
    // east baseline can coexist with a full north-south measurement.
    let unscaled=weak_sheet*snow_light_frame.unresolved;
    let grazing=(sheet_exposure-unscaled)/(.024-.010*weak_sheet+abs(sheet_exposure))+unscaled;
    let lit_ridge=mix(ridge,snow_light_frame.ridge,weak_sheet);
    let lit_valley=mix(valley,snow_light_frame.valley,weak_sheet);
    let plane_light=clamp(.82*grazing+(.54*lit_ridge-.22*lit_valley)*(1.-.65*weak_sheet),-1.,1.);
    var shelf=mix(vec3f(.630,.747,.817),vec3f(.804,.844,.887),smoothstep(0.,3650.,h))
        +vec3f(.115,.085,.046)*plane_light;
    if oil {
        // Broad ice planes carry soft changes in pigment. Only the DEM
        // supplies the grazing light and the shading of the hollows.
        let glaze=smoothstep(-.39,.43,country+.53*sweep+.18*drift)-.5;
        shelf+=vec3f(.044,.034,.022)*glaze+vec3f(.041,.033,.022)*plane_light
            -vec3f(.053,.051,.042)*polar*(1.-.41*plane_light);
    } else {
        // Broad variations in the reflectance of even snow. Leave the
        // sign of the relief light to the measured normal and curvature.
        let firn=.69*sweep+.53*country+.14*drift;
        let grain_band=smoothstep(-.14,.37,firn);
        let crystals=(.036*fine+.016*grit+.47*scan_light)*(.21+.79*grain_band);
        shelf+=vec3f(.071,.061,.039)*plane_light
            +vec3f(.057,.045,.032)*firn+vec3f(.87,.95,1.)*crystals;
    }
    // Where snow already blankets level ground, its surface also carries
    // light across changes in the underlying permanent-ice classification.
    // Keep the actual snow coverage and exposed substrate unchanged.
    // Carry the open snow pigment through resolved lowland gaps. Keep
    // the measured slope filter above independent of canopy packing.
    // Packing alone can darken the whole forest class even where only
    // a fraction carries crowns. Use the same support as the shadow below.
    let crown_cover=smoothstep(.14,.82,land.forest)*(1.-farm)*(1.-.46*open_wood*(1.-open_floor));
    let stand=crown_mass*resolved_stand*crown_cover*(1.-ice);
    let opening_share=resolved_stand*(1.-crown_mass*crown_cover);
    let near_floor=low_floor*(1.-smoothstep(80.,125.,mpp));
    let snow_gap=mix((.43+.54*low_floor)*stand_gap*(1.-farm),opening_share,near_floor);
    let gap_blanket=sheet_blanket+level_snow*land.forest*low_floor*snow_gap;
    let frost_tone=mix(mix(frost_bed,shelf,sheet),mix(SNOW_GROUND,shelf,.35),.64*gap_blanket);
    // The stand gets a separate shadow. Avoid stamping the same shadow
    // twice on seasonal snow at a lowland woodland margin.
    let fir_shade=fir*(1.-snow_gap)*(1.-.73*near_floor*stand);
    let glint=mix(frost_tone,vec3f(.494,.595,.559),(.68-.37*flatland)*fir_shade)
        -ice_shade*mix(vec3f(.21,.133,.069),vec3f(.048),snow_plane)
        +vec3f(.108,.093,.066)*(country+.79*sweep+.19*drift)*(1.-.91*sheet)*(1.-.46*polar*ice);
    var substrate=mix(bedrock,pigment,.87);
    // On a dry plain the desert weight rises before the sand weight.
    // This can put more red gravel in the mixed sample than on either
    // side. Return only that coat to the local soil and sand underpaint.
    let dry_contact=open_mix*min(1.,4.*land.bare*(land.urban+open_cover));
    if dry_contact*w.open.w>0. {
        let sandy_soil=mix(loam,sand_base,land.bare*smoothstep(0.,.31,site.sand));
        substrate+=.87*dry_contact*w.open.w*(sandy_soil-gravel);
    }
    // One legacy class per texel gives a dark, square floor even where
    // few crowns were accepted. Light only the open understory. Leave
    // fractional regional observations and the tree placement untouched.
    let sparse=flatland*(1.-land.regional)*(1.-resolved_stand*crown_mass)
        *smoothstep(.02,.42,land.forest)*dry_detail;
    let understory=mix(herb,loam,.31+.41*shoulder);
    substrate=mix(substrate,understory,sparse*(.22+.33*fringe)*select(1.,.64,oil));
    // Cool the exposed rock at the ice margin, leaving its recorded
    // fraction and the colour of the adjoining water untouched.
    let scree=vec3f(.49,.528,.549)+vec3f(.086,.072,.052)*(sweep+.49*drift+aspect);
    substrate=mix(substrate,scree,.77*polar*land.bare);
    // Only the unassigned part of a dry bank can carry the chart's
    // neutral placeholder. Give it the local mineral ground colour.
    // Neighbouring QPK pigment lends reflected light to this substrate,
    // never to the cover survey, snowline, retention or water mask.
    if bank_paint.x>.001 {
        let mineral_bed=mix(scree,ROCK_GROUND,.22+.32*(1.-flatland));
        let reflection=mix(mineral_bed,shelf,bank_paint.y*(.46+.46*flatland));
        substrate=mix(substrate,reflection,bank_paint.x*polar);
    }
    if oil {
        // Give the single-class pages a shared underpaint. Do not move
        // cover samples, shift the treeline or paint over packed crowns.
        let mosaic=clamp(land.grass+land.shrub+land.forest+.24*land.bare+land.crop,0.,1.);
        let common_soil=plain*mosaic*(1.-farm)*(1.-polar)*(1.-.76*land.regional)
            *(1.-.82*crown_mass*resolved_stand)*(1.-riparian);
        let swath=smoothstep(-.32,.34,sweep_light+.32*aspect+.25*hollow);
        let wash=loam+vec3f(.059,.047,.029)*(swath-.5);
        substrate=mix(substrate,wash,common_soil*(.32+.16*close));
        // Reuse the local relief, seasonal wetness and mapped low cover.
        // Dry shoulders catch a straw-coloured pass. Damp hollows keep
        // their darker ground even inside a single grassland sample.
        // Opposing height taps peak separately on DEM rows and columns.
        // For grass use the continuous near-field normal and mapped damp
        // cover. Leave the valley estimate out of both colour and pressure.
        let shoulder_light=clamp(-dot(paint_slope,LANDSCAPE_SUN.xy)*2.3,-.27,.27);
        let pasture_light=smoothstep(.08,.91,.49+shoulder_light+.28*sweep+.16*drift
            +.21*(.5-wet)-.22*riparian);
        let straw=mix(vec3f(-.048,-.029,.007),vec3f(.078,.041,-.008),pasture_light);
        let heath=mix(vec3f(-.033,-.043,-.021),vec3f(.066,.024,-.015),
            smoothstep(.18,.88,.73*pasture_light+.42*(1.-wet)+.26*grove));
        let wild=(1.-farm)*(1.-polar)*(1.-.74*site.desert)*(1.-.78*site.plateau);
        substrate+=(straw*land.grass+heath*land.shrub)*wild;
        substrate=mix(substrate,scree,.51*polar*flatland*land.bare);
    }
    // A wet sample in a dry basin changes both the biome weights and
    // the availability of the colour scan. Recover the climatic part
    // of habitat_at's moisture for the shared ground underneath both.
    // The measured wet share still controls the local tint and cover.
    let climate_moisture=site.moisture-.25*land.damp;
    let dry_basin=terrain*flatland*(1.-smoothstep(.24,.48,climate_moisture))
        *(1.-site.plateau)*(1.-smoothstep(.01,.22,land.crop));
    var earth_share=0.;
    if dry_basin>0. {
        let patches=vec4f(land.grass+land.shrub,land.bare,land.damp,land.forest);
        let mapped=dot(patches,vec4f(1.));
        // Cross-products peak where the chart already mixes materials.
        // A mobile sand sheet or packed stand keeps more of its colour.
        let contact=clamp(2.*(mapped*mapped-dot(patches,patches)),0.,1.);
        let core=max(loose,resolved_stand*crown_mass*land.forest)*(1.-contact);
        earth_share=dry_basin*min(1.,mapped)*(1.-.67*core);
        // Both herb and ochre pick up the local wet fraction. Carry
        // the unlit dry pigment beneath them so that the same sample
        // cannot turn all three layers green at the edge of a swale.
        let verge=smoothstep(-.105,.065,substrate.g-substrate.r);
        let bank=clamp(land.damp+land.forest+.61*verge,0.,1.);
        let shade_mix=smoothstep(-.27,.31,.47*sweep+.58*drift-.43*aspect-.21*ridge);
        let seep=clamp(.16*wet+(.19+.34*shade_mix)*land.damp+.13*land.forest
            +.13*sweep-.15*aspect-.11*ridge,0.,1.)*(1.-.64*contact);
        let silt=mix(stone,sand_base,.66+.13*shade_mix);
        let dry_ground=mix(ochre,sand_base,.29+.14*land.bare);
        let earth=mix(dry_ground,silt,bank*(.58+.32*contact));
        let alluvium=mix(earth,olive,seep);
        let surface=alluvium+vec3f(.084,.069,.042)*(.65*sweep+.49*drift+.32*country);
        let share=select(.41,.48,oil)+.20*contact+bank*(.29-.17*shade_mix);
        substrate=mix(substrate,surface,earth_share*share);
    }
    // Keep the legacy wash for snow and the dry basin. In open lowlands
    // include damp cover in the pigment sum before estimating excess
    // wood. A small grove on wet ground cannot occupy the whole cell.
    let excess_wood=max(0.,w.upland.y-land.forest)+land.forest*stand_gap;
    let verge_share=fringe_floor*(1.-farm)*(1.-earth_share)
        *min(1.,land.damp+.82*excess_wood)*(1.-resolved_stand*crown_mass);
    let mapped_wood=w.upland.y*(1.-w.marsh);
    // In sparse warm woodland, use the existing seasonal ground between
    // clumps even where the packing field would admit a denser stand.
    let open_lay=near_floor*(1.-.76*land.regional)*open_wood*(1.-riparian);
    let floor_gap=mix(stand_gap,opening_share,open_lay);
    let gap_bed=floor_gap*min(land.forest,mapped_wood)+max(0.,mapped_wood-land.forest);
    let verge=terrain*low_belt*flatland*(1.-earth_share)
        *(1.-smoothstep(.01,.30,land.bare+land.crop+land.urban));
    let sward=verge*(w.marsh+gap_bed);
    if verge_share>0. || sward>0. {
        let damp_light=.55*grove+.45*(1.-shoulder);
        let ground_mix=mix(pasture*blade,understory,.30+.38*damp_light);
        let bank_tone=mix(ground_mix,olive,land.damp*(.10+.21*damp_light));
        let fringe_tone=mix(substrate,bank_tone,verge_share*(.77-.24*damp_light));
        // Carry the meadow's seasonal underpaint through the opening.
        // Local moisture cools hollows separately from seasonal rainfall.
        // Both sides retain the same lay and signed exposure at Z6/Z7.
        let seasonal=smoothstep(.25,.79,site.climate_rain+.22*drift+.056*fine+.16*country);
        let straw=mix(vec3f(.728,.568,.301),vec3f(.411,.477,.224),seasonal);
        let bank_light=.41*country+.58*sweep+.49*drift+.46*aspect;
        let sedge=smoothstep(-.28,.46,.26*wet+.24*riparian+.17*stand_gap-bank_light);
        let sward_tone=mix(mix(grass,straw,site.heat)*blade,olive,.14+.44*sedge)
            +vec3f(.083,.059,.034)*bank_light;
        let earth=mix(sward_tone,loam,.16+.18*low_green);
        let opening=mix(substrate,earth,.92*w.marsh+.79*gap_bed);
        substrate=mix(fringe_tone,opening,verge);
    }
    // Damp cover includes moss and lichen as well as herbaceous wetland.
    // Climate can temper the stems but cannot establish inundation.
    let wet_meadow=land.damp*terrain*flatland*low_belt*(1.-earth_share)
        *(1.-smoothstep(80.,125.,mpp));
    var wet_lay=0.;
    if wet_meadow>.00025 {
        let damp=smoothstep(.18,.84,site.climate_rain+.21*land.damp-.23*aspect);
        // Hold the seasonal rain apart from the moisture bonus in
        // site.rain. Even a fully wet cell can carry dry, sunlit stems.
        let sun=aspect+.31*ridge+.29*sweep+.45*drift;
        let green=smoothstep(.14,.86,site.climate_rain+.16*riparian-.48*sun);
        let stems=mix(grass,vec3f(.721,.555,.293),.62+.21*site.heat);
        let sedges=mix(olive,vec3f(.204,.363,.225),.58);
        // Shade remains under the plants even in the dry month. Carry
        // the seasonal straw only on the exposed ends of existing pulls.
        let roots=mix(olive,sedges,.43+.49*riparian)*vec3f(.70,.80,.90);
        let ends=smoothstep(-.39,.52,sun+.74*fine+.39*grit);
        let humid_floor=smoothstep(.28,.68,site.climate_moisture)*riparian;
        // Valley already includes the damp fraction. Keep the measured
        // cross-slope rise separate even inside a fully mapped meadow.
        let shelter=smoothstep(.35,4.5,bank_rise);
        let humid=humid_floor*(.43+.57*damp);
        let seepage=humid*(.29+.71*shelter);
        let root_soil=mix(loam,sedges,.38+.33*damp)*vec3f(.58,.68,.78);
        let litter=mix(roots,root_soil,seepage*(.91-.44*ends));
        let tips=mix(stems,sedges,.84*green+(.27*humid_floor+.39*seepage)*(1.-green))*blade;
        // As the humid meadow recedes, lose contrast between the ends
        // and their shaded base before the close vegetation fades out.
        let reach=1.-.28*humid*smoothstep(32.,100.,mpp);
        let exposed_ends=.49+reach*(.73*ends-.33-.22*seepage);
        let blades=mix(litter,tips,max(.06,exposed_ends))
            +vec3f(.079,.068,.042)*(sun+.21*fine);
        var bed=blades;
        if land.bare>0. {
            let soil=mix(loam,stone,.28+.45*land.bare);
            let soil_share=min(1.,4.*land.damp*land.bare);
            let mud=mix(soil,olive,.23*green)*(.88-.21*damp+.10*aspect);
            bed=mix(blades,mud,soil_share*(.88-.29*ends));
        }
        // A resolved crown already masks its own ground. Keep the broad
        // forest exclusion in dry cover and under dense stands.
        let sparse_wood=1.-smoothstep(.30,.72,land.forest);
        let gap=humid_floor*sparse_wood*(1.-crown_mass);
        let occupied=land.crop+land.urban;
        let exclusion=mix(smoothstep(.01,.30,occupied+land.forest),
                          smoothstep(.01,.30,occupied),gap);
        let open_wet=(1.-stand)*(1.-exclusion);
        // Retain the same elevation limits while easing the falloff
        // on gently sloping, mapped wetlands above the lowland core.
        wet_lay=wet_meadow*(2.-low_belt)*open_wet;
        substrate=mix(substrate,bed,wet_lay*(.80+.13*land.grass));
    }
    let highland=upland*residency*(1.-polar)*(1.-farm)*(1.-smoothstep(.01,.36,land.forest+land.urban));
    let high_face=highland*smoothstep(.09,.37,grade);
    // The regional bend is a height difference over a wider footprint.
    // A short reversal can saturate it even with little net fall across
    // the stencil. Keep more contrast where the slope carries through.
    let mountain_side=highland*smoothstep(.062,.23,grade);
    let regional_turn=mountain_side*(.38+.58*smoothstep(32.,136.,mpp))*(1.-.79*face_support);
    let bend_gain=1.-.32*mountain_side-.63*regional_turn;
    // Opposite slopes can cancel at a narrow crest or gully. Only the
    // pigment and extra lighting share this support. Keep the actual
    // grade for habitat, snow retention, the surface normal and farms.
    var rock_turn=0.;
    if !oil && bend_support>0. {
        rock_turn=bend_support*terrain*smoothstep(1250.,2300.,h)
            *(1.-smoothstep(.06,.32,grade))
            *(1.-smoothstep(.01,.32,land.forest+land.crop+land.damp));
    }
    let slope_rock=smoothstep(.099,.47,grade+.04*drift)*smoothstep(270.,1590.,h);
    let outcrop=slope_rock+(1.-slope_rock)*rock_turn*(.39+.16*land.bare);
    if outcrop>.001 {
        // Elevation controls exposure of rock. Keep its colour continuous
        // down a wall instead of repeating bands at fixed height intervals.
        // Leave the finer folds to the normal. Otherwise the rock
        // pigment itself draws the same dark valley as the light pass.
        let granite=mountain_stone(stone_body+.56*ridge*bend_gain);
        substrate=mix(substrate,granite,outcrop*(.69-.27*regional_turn*(1.-land.bare)));
    }
    var field_light=0.;
    if farm>.001 {
        // Only open, gently graded historical farmland on dry pages
        // can carry the imprint. Do not infer fields from modern cover.
        // A trace of another class in the filtered footprint should
        // remove only its own share. Permanent ice remains excluded.
        let occupied=clamp(land.forest+land.damp+land.urban+land.bare,0.,1.);
        let field_support=residency*(1.-occupied)*(1.-ice)
            *(1.-smoothstep(.026,.086,max(grade,length(paint_slope))));
        let open_field=field_support*farm;
        // HYDE supplies the share of rice, not inundation or irrigation.
        // Dry months retain a muted field bed in humid lowlands only.
        let humid_field=smoothstep(.23,.57,site.climate_moisture);
        let bank_rain=smoothstep(.14,.72,site.climate_rain+.09*valley);
        let damp_bank=rice*field_support*humid_field*(.48+.52*bank_rain)*(.36+.64*site.heat);
        let rain=smoothstep(.14,.72,site.climate_rain);
        let damp_crop=field_support*humid_field*(.32+.68*rain)*(.78+.22*rice);
        let field_soil=mix(loam,olive,.56*damp_crop);
        let tilled=field_parcels(ll,world,drift,mpp,mix(pasture,field_soil,.51),slope,
            open_field,oil,damp_crop,damp_bank);
        let group=smoothstep(-.59,.21,.56*drift+sweep+.41*country);
        // Leave the holding visible in the quieter part of the wash.
        // Keep the same historical extent and let snow cover the dye.
        let plots=open_field*(1.-smoothstep(62.5,122.,mpp));
        let parcel_share=.22+.64*group+.33*plots*(1.-group);
        substrate=mix(substrate,mix(field_soil,tilled.rgb,parcel_share),.90*farm);
        // Keep the signed bank light legible after the winter wash.
        // The field pigment stays below the snow, including on fallow plots.
        let winter_lay=snow*(1.-ice)*low_belt;
        field_light=tilled.w*mix(.65+.35*group,.88+.57*group,winter_lay);
    }
    // Wet cover colours the exposed soil. Resolved stands shade the
    // snow here. The DEM lights both snow layers together below.
    var material=mix(substrate,glint,snow);
    // Separate the two pigments only on a resolved, mixed mountain
    // face. The original snow weight still drives every coverage pass.
    // Keep the snow highlight in the diffuse response. The exposed
    // stone takes the darker value, with a cooler recess on the lee.
    let mixed_face=high_face*detail_gain*(1.-sheet)
        *(1.-smoothstep(.01,.23,land.crop+land.forest+land.damp+land.urban));
    if mixed_face>0. && snow>0. && snow<1. {
        let overlap=4.*snow*(1.-snow)*mixed_face;
        let turn=clamp(.74*near_bend+.35*lit_ridge,-.5,.5);
        let stone_side=1.-smoothstep(.19,.80,snow);
        let recess=clamp(.48-.62*aspect-.43*turn,0.,1.);
        let contrast=max(glint-substrate,vec3f(0.));
        material-=overlap*stone_side*(contrast*(.12+.13*recess)
            +vec3f(.036,.021,.006)*recess);
    }
    var wash_snow=snow;
    if land.damp>0. && snow>0. && ice<=0. && flatland*low_belt*residency>0. {
        // Compare the same slope and season with the unmodified climate
        // sample. Local wetness can lower the winter line by more than
        // the entire snow ramp. Only that excess can reveal wet grass.
        let climate_line=snow_limits(ll.y,site.climate_moisture).y;
        let regional_snow=smoothstep(climate_line-230.,climate_line+205.,line)*retain;
        let excess_snow=max(0.,snow-regional_snow)*(1.-smoothstep(.08,.64,regional_snow));
        let rimed=.10+.14*smoothstep(-.29,.52,.53*sweep+.61*country+.38*drift+.23*land.damp);
        let exposed_grass=excess_snow*flatland*low_belt*residency*(1.-polar)*(1.-rimed)
            *(1.-smoothstep(.01,.32,land.urban+land.forest));
        let wet_floor=mix(substrate,mix(loam,olive,.31+.22*low_green),.73*riparian);
        material+=exposed_grass*(wet_floor-glint);
        // Carry the same pigment into the final valley wash. The snow
        // mask still controls reflectance, scans, trees and field cover.
        wash_snow-=exposed_grass;
    }
    var sheltered_snow=0.;
    if crown_mass>0. {
        sheltered_snow=low_floor*stand;
        let lit_edge=.62*shoulder+.38*stand_edge;
        let shade_leaf=deep*mix(.97,.79,stand_edge)+vec3f(.037,.051,.018)*lit_edge;
        let under=mix(shade_leaf,vec3f(.358,.453,.449)+vec3f(.076,.066,.044)*(lit_edge-.5),snow);
        material=mix(material,under,stand*mix(.56,.69,snow));
    }
    // Reserve space in the near scan for a stand or a swath of grass.
    // Keep the surveyed ground visible through crop and mineral mixtures.
    var plants=vec4f(0.);
    var stand_share=0.;
    if oil {
        plants.z=terrain*stand_gap;
        stand_share=smoothstep(.17,.78,land.forest)*(1.-.74*plants.z);
        plants.w=sward;
        let low=flatland*(land.grass+land.shrub)+sward;
        plants.x=terrain*clamp(stand_share+low,0.,1.)
            *(1.-smoothstep(.02,.46,land.bare+land.crop));
    }
    let visible=1.-smoothstep(32.,79.,mpp);
    if visible>0. {
        let steppe=(1.-site.heat)*(1.-smoothstep(.48,.68,site.moisture))
            *(1.-smoothstep(55.,66.,abs(ll.y)));
        let resolved=ground_variants(material,world,land,w,farm,snow,drift,fine,wet,steppe,
            select(terrain*(1.-.45*earth_share),0.,oil));
        let grain=select((1.-.44*earth_share)*(1.-.43*dry_face),(1.-.39*plain*(1.-.58*land.regional))
            *(1.-.66*max(plants.x,earth_share)),oil);
        let clear_sand=loose*mineral_lay*(1.-rubble);
        let frost_fade=select(.32+.32*broken_edge,.79,oil);
        let scan_gain=select(1.-.32*mountain_side*(1.-snow),1.,oil);
        material=mix(material,resolved,visible*grain*scan_gain*(1.-frost_fade*sheet)*(1.-.57*clear_sand));
    }
    // One continuous detail scale crosses the dry bank. In oil the
    // broader variation leaves the bristle relief to the final pass.
    material*=1.+earth_share*select(.084*fine+.047*grit,.044*fine,oil);
    // The biome weights divide by the sum of the available pigments.
    // A small stand can dominate that sum. Bound its extra coat by actual
    // forest cover and resolve packing only inside the mapped fraction.
    let woods=min(land.forest,w.upland.y);
    let moisture=clamp(.64*wet+.36*site.moisture+.43*riparian,0.,1.);
    let closure=land.forest*mix(1.,crown_mass*(.73+.27*stand_edge),resolved_stand);
    canopy_lay*=terrain*woods;
    var leaf_light=0.;
    if canopy_lay>0. {
        // Resolve a few exposed groups within a broader passage. A
        // gradient across every 292 m cell otherwise lights every rim.
        let face=-leaf_field.y*inverseSqrt(1.+1.8*leaf_field.y*leaf_field.y);
        let crown_light=.45*sweep+.52*drift+.37*(stand_edge-.5)+.48*(shoulder-.5);
        let loaded=smoothstep(-.04,.44,crown_light)*smoothstep(.22,.79,closure);
        let edge=(.10+.40*loaded)*(1.-.70*smoothstep(31.,74.,mpp));
        leaf_light=edge*face+.15*fine+.09*grit+.17*aspect+.18*crown_light;
        let shade_leaf=deep*(.86+.14*closure)+vec3f(.042,.052,.021)*shoulder;
        material=mix(material,shade_leaf,canopy_lay*(.32+.23*closure))
            +vec3f(.084,.098,.054)*canopy_lay*leaf_light;
        if oil && farm==0. && land.crop==0. {
            // Carry shade across the packed stand, including the spaces
            // between visible tree meshes. Open only the lit side of a
            // gap, following the same leaf gradient as the crown above.
            let shelter=smoothstep(.19,.86,closure+.16*valley-.21*aspect);
            let opening=smoothstep(-.23,.34,crown_light+.31*fine+.26*face
                +.37*(.48-closure)-.14*valley);
            let under=material*vec3f(.51,.65,.86)+vec3f(.003,.012,.029);
            let crown=material*vec3f(.84,.97,1.03)+vec3f(.012,.016,.023);
            let packed=mix(under,crown,opening*(1.-.38*shelter));
            let lift=smoothstep(-.07,.48,face+.37*aspect+.21*fine);
            let light=opening*lift*(.41+.59*loaded)*(1.-.52*smoothstep(48.,100.,mpp));
            let leaves=packed+vec3f(.111,.105,.037)*light;
            material=mix(material,leaves,canopy_lay*(.58+.37*shelter));
        }
    }
    let stand_light=.53*sweep+.38*country+.23*drift+.68*(shoulder-.5)
        +.10*(.5-moisture)+.14*(.5-closure);
    let margin=1.-smoothstep(.05,.35,abs(stand_light+.23*(stand_edge-.5)*resolved_stand));
    if terrain*woods>0. {
        // The soil already carries woodland, seasonal colour and shade
        // under accepted crowns. Retain that variation across a group.
        // Let the floor show through deciduous winter stands and gaps.
        let winter=s.w*(1.-max(conifers,site.heat));
        // The mapped fraction still limits the entire pass. In gaps
        // expose the same local floor on a bank as on adjacent turf.
        let opening=(1.-closure)*(.22+.29*flatland+.18*fringe+.11*open_wood);
        let floor_light=mix(understory,herb,.31+.38*moisture);
        let floor_share=mix(opening,.86,.68*stand_gap*(1.-outcrop))*(1.-.71*canopy_lay);
        let stand_tone=mix(wood,floor_light,mix(floor_share,.78,.66*winter));
        let share=select(.11,.18,oil)+.13*resolved_stand*(1.-closure)+.14*stand_gap*(1.-riparian);
        let plane=smoothstep(-.46,.44,stand_light);
        let canopy_tone=mix(vec3f(-.017,-.012,.003),vec3f(.041,.035,.018),plane);
        let twig=(fine+.33*grit)*resolved_stand*(.17+.83*margin);
        let leaves=canopy_tone*(1.-.45*plants.x)+vec3f(.080,.089,.062)*twig*select(1.,.39,oil);
        material+=terrain*woods*(share*(stand_tone-material)+leaves*(.66+.34*closure));
    }

    // A dry swath picks up warm straw. Damp ground takes a cooler, darker
    // layer. Keep these broad changes continuous through low cover and
    // reduce their strength where the short, scanned texture is visible.
    let grassland=flatland*clamp(land.grass+.81*land.shrub+.36*land.damp,0.,1.);
    let sunward=clamp(-dot(paint_slope,LANDSCAPE_SUN.xy)*4.,-.39,.39);
    let patch_light=.36*country+.66*sweep+.38*drift+sunward-.18*riparian;
    let light_patch=smoothstep(-.29,.37,patch_light);
    let stems=mix(vec3f(.101,.068,.036),vec3f(.041,.051,.029),moisture);
    let roots=mix(vec3f(.037,.036,.009),vec3f(.065,.050,-.002),moisture);
    material+=terrain*grassland*mix(-roots,stems,light_patch)*select(.76-.13*visible,.70-.36*plants.x,oil);
    var low_light=0.;
    if !oil {
        // The real surface takes detail from the original relief and scan.
        // Show small changes of exposure on rolling ground, fading back
        // to the existing rock lighting on an escarpment.
        let local_grade=length(paint_slope);
        let rolling=smoothstep(.002,.036,local_grade)*flatland;
        let facing=clamp(2.1*sunward+.17*ridge,-.20,.20);
        // At low grades the near normal still resolves small slopes.
        // The signed bend comes from its own cubic stencil, not from
        // a second set of axis-aligned samples around each pixel.
        let low=1.-smoothstep(.008,.055,local_grade);
        low_light=low*clamp(1.62*sunward*visible+.68*near_bend,-.081,.081);
        let seedbed=(.13*fine+.051*grit)*(.27+.73*abs(2.*light_patch-1.))*(1.-.58*dry_face);
        // Wet cover fades the colour scans. Reuse the existing PBR
        // normal light and the two filtered ground octaves in the gap.
        let blades=smoothstep(-.26,.25,.86*fine+.49*grit+.32*drift)-.5;
        let litter=sward*(1.-grassland)*(.14*blades+.085*grit+.57*scan_light);
        let undergrowth=grassland*seedbed+scan_light*(.31*woods+.43*grassland)+litter;
        // The measured normal shades this slope again below. Retain
        // shallow variations, then taper just the extra negative light.
        // At the turn the main normal still receives directional light.
        // Fade out the separate low-slope boost before it outlines the lip.
        let grazing_light=(rolling*facing+low_light)*(1.-.84*rock_turn);
        let overlap=max(0.,-.025-grazing_light);
        material*=1.+terrain*(grazing_light+overlap*overlap/(.11+overlap)+undergrowth);
    }
    // Where the field layer fades out, mixing separately shaded woodland
    // into each mixed urban texel draws a dark rim around every cell.
    // Join the two surfaces after the fine-grained pass. Keep mapped
    // stands, their positions and the historical land-use weights intact.
    let transition=plain*smoothstep(.008,.32,land.urban)*(1.-.63*farm);
    // Where the built and field masks taper together, keep the valley
    // floor continuous underneath. A mixed texel should not leave a
    // dark moat of woodland between dry loam and the last tilled strip.
    var floor_blend=transition;
    var floor_tone=loam;
    if land.urban>.001 && plain*close*residency>.001 && max(snow,ice)<.17 {
        let dry_floor=residency*close*plain*(1.-polar)*(1.-smoothstep(.01,.17,max(snow,ice)))
            *(1.-smoothstep(.11,.62,land.forest+land.damp+land.bare));
        let margin_floor=smoothstep(.001,.09,land.urban)*(1.-.63*farm);
        floor_blend=max(transition,.84*dry_floor*margin_floor);
        // Settled soil is already in bedrock. On open mixed pixels the
        // second pass used to reach most of its strength at 9% urban
        // cover, even over a full field. Respect the remaining dry area
        // and leave the surveyed fractions untouched.
        let contact=open_mix*smoothstep(0.,.19,open_cover+land.bare);
        let remainder=plain*land.urban*(1.-farm);
        floor_blend-=contact*max(0.,floor_blend-remainder);
        let damp_soil=smoothstep(.06,.78,.45*wet+.29*low_green+.41*hollow-.31*aspect);
        let turn=clamp(1.32*sunward+.61*near_bend+.33*sweep_light,-.56,.56);
        let till_light=.65*drift+.44*sweep+.26*country+.61*sunward;
        let granules=select(.066*fine+.037*grit+.31*scan_light+low_light*(1.-farm),.037*fine,oil);
        floor_tone+=dry_floor*(vec3f(.089,.063,.033)*till_light
            +vec3f(.094,.035,-.018)*(.52-damp_soil)+loam*granules);
        // The modern built fraction can span several kilometres beyond
        // historical roofs. Keep the existing soil there, but carry its
        // local exposure and moisture through the final oil wash.
        if oil && land.damp<=0. {
            let near_soil=dry_floor*(1.-smoothstep(80.,125.,mpp));
            let mixed=smoothstep(.01,.31,open_cover+land.forest);
            floor_blend-=near_soil*mixed*max(0.,floor_blend-.68*remainder);
            let light=.62*fine+.28*grit+.51*sunward+.35*drift;
            let hollow_soil=smoothstep(-.31,.42,damp_soil-.48-.67*light+.28*valley);
            let earth=mix(ochre,loam*vec3f(.73,.81,.89),hollow_soil);
            floor_tone=mix(floor_tone,earth,near_soil*.48)
                +near_soil*vec3f(.092,.083,.058)*light;
            // The modern built mask supplies no historical street or crop.
            // Continue the surrounding seasonal wash through its dry soil.
            let low_soil=near_soil*low_belt*(1.-smoothstep(0.,.24,land.forest+land.bare));
            // Limit the second coat even when a trace of trees disables
            // open_mix. Keep the underlying valley wash through the core.
            let soil_limit=remainder*(.68+.09*smoothstep(.32,.92,land.urban));
            floor_blend=mix(floor_blend,min(floor_blend,soil_limit),low_soil);
            let floor_share=low_soil*(1.-farm);
            let seep=smoothstep(.12,.80,.42*wet+.46*damp_soil+.34*valley
                +.21*low_green-.36*turn);
            let exposed=mix(ochre,pasture*blade,.44);
            let shaded=mix(olive,herb,.31)*vec3f(.77,.84,.91);
            let lay=mix(exposed,shaded,seep)+vec3f(.137,.119,.081)*turn;
            // Carry seasonal hue farther than value. Keep the signed
            // exposure and hollow light already present in the soil.
            let shift=lay-floor_tone;
            let value=dot(shift,OIL_LUMA);
            floor_tone+=floor_share*(.69*shift-vec3f(.47*value));
        }
        // Only a dry mixed footprint where the historical field is still
        // present can share a colour. Carry the slope light across the last
        // furrow without carrying its pattern onto the built side.
        let margin=open_mix*plain*(1.-smoothstep(62.5,122.,mpp))
            *smoothstep(.001,.20,land.urban)*smoothstep(0.,.24,land.crop)
            *smoothstep(0.,.34,farm)*(1.-smoothstep(0.,.09,land.bare));
        if margin>0. {
            let soil=mix(loam,olive,.22+.43*damp_soil)
                +vec3f(.137,.119,.081)*turn+loam*granules;
            material=mix(material,soil,.64*margin);
            floor_tone=mix(floor_tone,soil,.78*margin);
            field_light*=1.-.72*margin;
        }
    }
    let valley_snow=frost_tone+vec3f(.088,.073,.047)*sweep_light;
    // A thin winter cover should carry the valley's broad light through
    // isolated forest and built pixels. Keep the mapped undergrowth and
    // the alpine snowline; only reduce the colour jump on low ground.
    let low_snow=plain*low_belt*smoothstep(.08,.78,wash_snow)*(1.-sheet);
    let blanket=mix(vec3f(.739,.804,.821),valley_snow,.52+.28*sweep);
    let covered=mix(floor_tone,valley_snow,wash_snow);
    material=mix(material,covered,.91*floor_blend*(1.-.69*low_snow));
    // Retain the filtered grazing light on seasonal snow. A damp hollow
    // receives less light than an open gap. Keep the crown shadow separate
    // and retire these differences with the surveyed cover footprint.
    let seasonal_floor=low_snow*residency*(1.-ice)*(1.-polar)*(1.-.92*sheltered_snow);
    let veil=.54*low_snow*(1.-.92*sheltered_snow)-.18*seasonal_floor;
    material=mix(material,blanket,veil);
    if seasonal_floor>.001 {
        let hollow_shade=lit_valley*(.012+.025*land.damp)+.024*fir_shade;
        let incidence=.056*plane_light-hollow_shade;
        material+=seasonal_floor*(vec3f(1.,.94,.81)*incidence+
            vec3f(.051,.050,.047)*clamp(field_light,-.38,.38));
    }
    // Keep the same signed relief through the snow wash without lifting
    // the crop pigment through snow or changing the retention fraction.
    material+=field_light*mix(vec3f(.114,.092,.054),vec3f(.085,.084,.078),snow);
    let alpine=close*upland;
    let face_bend=lit_ridge*bend_gain;
    let sharp=alpine*smoothstep(.015,.54,abs(face_bend));
    let lit_slope=mix(light_slope,snow_light_frame.normal_slope,weak_sheet);
    // Keep the two components of the cubic gradient together. Only
    // steepen its lighting response where the wider slope agrees.
    // Squared curvature eases through an inflection with zero gain.
    var normal_gain=1.35+.78*sharp;
    if !oil && highland>0. && near_bend!=0. {
        let turn=near_bend*near_bend;
        let support=highland*face_support*(1.-weak_sheet)
            *(1.-smoothstep(.01,.36,land.crop+land.damp));
        normal_gain+=.66*support*(.66+.34*bend_support)*turn/(.052+turn);
    }
    let normal=normalize(vec3f(-lit_slope*normal_gain,1.));
    let local_light=dot(normal,LANDSCAPE_SUN)-LANDSCAPE_SUN.z;
    // Set the large face from the wide DEM. Keep the cubic normal's
    // signed change through the diffuse rolloff, even on a shaded wall.
    let face_mix=planes.support*select(.58,.85,oil);
    var light=mix(local_light,planes.wide+.46*planes.change+planes.recovery,face_mix);
    if any(planes.crest_delta!=vec2f(0.)) {
        // Correct diffuse incidence after grouping the two slope scales.
        // Snow retention, specular light and the mesh use the old normal.
        let shoulder=normalize(vec3f(-(lit_slope+planes.crest_delta)*normal_gain,1.));
        let shift=dot(shoulder-normal,LANDSCAPE_SUN);
        light+=(1.-weak_sheet)*shift*inverseSqrt(1.+shift*shift/.0225);
    }
    // The close scan already carries diffuse light on the same DEM.
    // Roll the back slope into skylight before the floor clips adjacent
    // normals to one tone. Keep the sunlit face and the texture relief.
    let back_slope=terrain*smoothstep(.023,.174,-light);
    // Carry more of the measured aspect through the middle tones on
    // sustained slopes. Keep the existing wall and snow rolloffs.
    let open_slope=max(dry_face,terrain*smoothstep(350.,1270.,h)
        *(1.-smoothstep(.01,.24,land.forest+land.damp+land.crop)));
    let plane_gain=detail_gain*open_slope*max(slope_match,face_support)
        *(1.-smoothstep(.19,.49,abs(light)));
    let sheltered=planes.shelter*(1.-weak_sheet);
    let incident=max(0.,light+LANDSCAPE_SUN.z);
    let direct=1.+light*(.86-.34*regional_turn+.31*plane_gain)
        +face_bend*(.162-.085*snow_plane*snow)-.33*sheltered.y*incident;
    let deficit=max(0.,.93-direct);
    let diffuse=direct+back_slope*deficit*deficit/(.47+deficit);
    // Fine and grit already modulate the stone colour. Reduce their
    // second impression in the diffuse pass only, after snow retention.
    let grain_gain=select((1.-.61*dry_face)*(1.-.45*mountain_side*(1.-snow)),1.,oil);
    // Bare walls above the snowline may retain no snow. Their direct
    // light can run below the diffuse floor over an entire shaded face.
    // Compress both extremes before clipping, keeping the normal's sign.
    // Carry part of the same rolloff through retained snow on the
    // steep face. Level snow keeps its original diffuse response.
    let wall=max(high_face,.83*rock_turn)*(1.-.57*snow);
    let wall_light=1.+(direct-1.)/(1.+abs(direct-1.)*select(1.57,2.14,direct>1.));
    let residual=.38*planes.change/(1.+1.8*abs(planes.change));
    let diffuse_face=mix(diffuse,wall_light,wall)+texture_relief*grain_gain*(1.-.56*high_face)
        +face_mix*residual;
    let ceiling=1.31-.206*snow;
    var shading=clamp(diffuse_face,.54,ceiling);
    if planes.support>0. {
        // Approach the original limits continuously. Neighbouring
        // bright facets retain different values below the snow cap.
        let high=max(0.,diffuse_face-ceiling+.16);
        let low=max(0.,.70-diffuse_face);
        let soft=diffuse_face-high*high/(.16+high)+low*low/(.16+low);
        shading=mix(shading,soft,planes.support);
    }
    let half_sun=normalize(LANDSCAPE_SUN+vec3f(0.,0.,1.));
    let spec=pow(max(0.,dot(normal,half_sun)),38.)*(.68+.54*fine);
    let frost=alpine*snow*(1.-sheet);
    let sky_fill=smoothstep(.03,.39,-light)*(.59+.41*snow)*(1.-.27*snow_plane*snow);
    // A screened floor receives less sky than an open back slope.
    // Limit the loss in deep shade and leave exposed ridges untouched.
    // Only the indirect wash receives the one-sided term. Fade it out
    // before deep shade instead of drawing a dark seam along a wall.
    let sky_screen=sheltered.x+sheltered.z*smoothstep(.035,.29,-light);
    let skylight=sky_screen*(.049+.102*sky_fill)*smoothstep(.42,.84,shading);
    // The scan already lit the original soil. Restore only the fraction
    // displaced by biome paint, retaining the measured aspect and crest.
    let relief=clamp(.13*ridge+.16*aspect,-.11,.11);
    let restored=select(dry_detail*.87*(1.-w.soil)*scan_light
        +relief*(mineral.x+.31*mineral.y),0.,oil);
    // Face light comes from the DEM normal, with crest and hollow relief
    // taken from the same footprint. Roll off deep shade before adding
    // contrast. On level ground there is no extra relief.
    let incline=smoothstep(.013,.14,length(paint_slope));
    // The pasture light reaches its limit on moderate slopes. On a
    // mountain wall use the unsaturated aspect to separate steepness
    // within the shade, without repeating a dark line at each bend.
    let facet_light=clamp(mix(sunward*.53,.36*exposure,mountain_side)+ridge*bend_gain*.17,-.19,.22);
    let relief_gain=terrain*incline*smoothstep(.51,.87,shading);
    // A continuous, low-angle measurement survives on dry plains.
    // At low grades the broad pigment must not substitute for a normal.
    let low_exposure=-dot(paint_slope,LANDSCAPE_SUN.xy);
    let dry_grazing=(5.7+2.1*site.desert)*low_exposure+(.56+.09*site.desert)*near_bend;
    let dry_limit=.085+.020*site.desert;
    let dry_light=mineral_lay*(1.-smoothstep(.013,.065,length(paint_slope)))
        *clamp(dry_grazing,-dry_limit,dry_limit);
    // Separate the two sides of an alpine ridge. The high part of the
    // curve rolls off before the snow clips. Keep flat ice out of it.
    let snow_face=snow*residency*(1.-land.forest)*(1.-farm)*smoothstep(.032,.23,grade);
    let split=clamp(.89*light+(.35*face_bend+.18*near_bend*bend_gain)*(1.-.79*snow_plane),-.36,.36);
    let facets=smoothstep(-.29,.29,split)-.5;
    // Use the measured turn into shade on gently rolling snow before
    // the steep-face term takes over. Leave level ice sheets untouched.
    let roll=highland*snow*smoothstep(.014,.068,grade)*(1.-smoothstep(.12,.26,grade));
    let hollow_light=clamp(.86*light+.23*lit_ridge+.12*near_bend,-.19,.054);
    let snow_light=snow_face*facets*smoothstep(.48,.84,shading)*select(.13,.21,oil)
        +roll*hollow_light*select(.72,.28,oil);
    let relief_light=relief_gain*facet_light*select(1.,.43,oil)
        +dry_light*select(.57-.04*site.desert,1.,oil)+snow_light;
    // A dark facet and a restored hollow describe the same face. Retain
    // their order without imposing a second full shadow on the scan.
    let secondary=.085*sharp*face_bend*(1.-.71*rock_turn)+restored
        +relief_light*(1.-.64*max(regional_turn,rock_turn));
    let shared_loss=max(0.,-secondary-.024);
    let coupled=max(0.,-sunward);
    let recovered=terrain*shared_loss*coupled/(.21+coupled);
    let lit=material*(shading+secondary+recovered-skylight)
        *mix(vec3f(1.),vec3f(.86,.979,1.17),sky_fill*(1.-.29*sky_screen));
    let detail=vec3f(.13,.142,.154)*spec*(1.-sheltered.y)-vec3f(.068,.053,.038);
    // Keep snow highlights below clipping before the shared daylight pass.
    // Scale all channels together to preserve the hue of a shaded face.
    // A dry QPK glacier already carries baked relief. Retain the live
    // shadow but limit a second positive light on its exposed pigment.
    let baked=bank_paint.z*(1.-snow);
    // Keep the sunward canopy from clipping to lime as the normal adds
    // light to the warm side of the leaf. Leave the shaded face intact.
    let excess_leaf=max(0.,lit.g-.51);
    let leaf_roll=terrain*woods*closure*excess_leaf*excess_leaf/(.22+excess_leaf);
    let face_color=lit+frost*detail-max(lit-material,vec3f(0.))*baked
        -vec3f(.24,.62,.07)*leaf_roll;
    let peak_light=max(face_color.x,max(face_color.y,face_color.z));
    let excess=max(0.,peak_light-.73);
    let rolloff=1.-(snow+baked)*excess*excess/((.18+excess)*max(.73,peak_light));
    // Keep the opposing-tap valley estimate off flat grassland. Crown
    // groups steer the brush only where the stand is actually resolved.
    var flow=vec4f(0.);
    if oil {
        let form_sign=clamp(2.65*ridge-.26*valley*smoothstep(.045,.16,grade),-1.,1.);
        // Distinguish opposite sides of a group even when both have
        // the same packing. Fade to the mapped fraction at distance.
        let stand_turn=.46*(1.-closure)+.32*stand_edge+.22*shoulder;
        let stand_rim=mix(max(fringe,.55*margin),stand_turn,resolved_stand);
        flow=vec4f(form_sign,stand_rim,moisture,riparian);
        // Hold the same light across adjacent pulls. Openings interrupt
        // the crown plane only where stand packing has been resolved.
        let crown=.84*stand_light+(.19*(.5-closure)+.24*(stand_edge-.5))*resolved_stand;
        let swale=patch_light+.21*(.5-moisture);
        // Keep the small lit shoulders in the underpaint. The oil pass
        // groups its highlights by stand instead of tracing them twice.
        plants.y=mix(mix(swale,crown,stand_share),.62*crown+.09*drift,canopy_lay);
    }
    return StrataPaint(clamp(face_color*rolloff,vec3f(0.),vec3f(.984)),site.climate_moisture,sheet,mineral_paint,dry_face,high_face,
        terrain,flow,plants,canopy_lay,wet_lay,sand_face,weak_sheet,vec3f(plane_light,country+.34*sweep,polar));
}

// Ground colour and cold forest placement share the field mask.
fn historical_fields(ll:vec2f, cover:LandCover, grade:f32, height:f32, mpp:f32) -> vec3f {
    // Use continuous historical cropland across isolated legacy cover
    // cells. Preserve urban, bare and permanent snow cover.
    var farm=0.;
    var rice=0.;
    var built_loss=0.;
    if mpp<145. && grade<.13 && height<2200. {
        // Keep historical acreage authoritative. In partially cultivated
        // districts, continuous crop cover softens the transition to pasture.
        let area=hyde_cover(ll);
        let arable=area.x;
        rice=area.z/max(.001,arable);
        let fields=max(smoothstep(.048,.33,arable),
            .67*smoothstep(.012,.16,arable)*smoothstep(.22,.81,cover.crop));
        let potential=fields*(1.-smoothstep(.03,.13,grade))
            *(1.-smoothstep(80.,145.,mpp))*(1.-smoothstep(1600.,2200.,height));
        farm=potential*(1.-smoothstep(.14,.56,cover.urban+cover.bare+cover.snow));
        // Only the loss attributable to modern built cover, never a
        // source of parcels, crop area or model placement.
        built_loss=potential*(1.-smoothstep(.14,.56,cover.bare+cover.snow))-farm;
    }
    return vec3f(farm,rice,built_loss);
}

fn historical_farm(ll:vec2f, cover:LandCover, grade:f32, height:f32, mpp:f32) -> f32 {
    return historical_fields(ll,cover,grade,height,mpp).x;
}

fn dry_glacier_pigment(rgb:vec3f)->f32 {
    let ice_rgb=vec3f(.89,.92,.91);
    let light_scale=clamp(dot(rgb,ice_rgb)/dot(ice_rgb,ice_rgb),.58,1.10);
    let error=distance(rgb,ice_rgb*light_scale);
    return (1.-smoothstep(.028,.064,error))*smoothstep(.49,.63,min(rgb.r,rgb.b));
}

fn bank_reflection(sample:vec4f)->f32 {
    let shelf=1.-smoothstep(.025,.065,distance(sample.rgb,QPK_SHELF));
    let glacier=dry_glacier_pigment(sample.rgb);
    return max(glacier*(1.-smoothstep(.005,.12,sample.a)),shelf*smoothstep(.90,.99,sample.a));
}

fn bank_surroundings(layers:LandscapeLayers,latitude_support:f32)->f32 {
    // Use only one resident detailed page. Fade its contribution to zero
    // at a level tie, before switching footprints. Coarse relief has no
    // measured shelf overlay. QPK's four-texel border includes the filter.
    let difference=layers.fine.weight-layers.regional.weight;
    if abs(difference)<=.001 {return 0.;}
    var source=layers.fine.page;
    if difference<0. {source=layers.regional.page;}
    if source.slot<0 {return 0.;}
    let page=NaturalPage(source.texel,source.slot,source.fade);
    let dx=vec2f(min(3.25,1.35/max(.01,latitude_support)),0.);
    let dy=vec2f(0.,1.35);
    let east=bank_reflection(natural_page_sample(page,dx));
    let west=bank_reflection(natural_page_sample(page,-dx));
    let north=bank_reflection(natural_page_sample(page,-dy));
    let south=bank_reflection(natural_page_sample(page,dy));
    return abs(difference)*smoothstep(0.,2.1,east+west+north+south);
}

// Only carry the seasonal extension below the permanent line. The close
// slope and damp-cover correction recede with their measured footprint.
fn winter_extension(limits:vec2f,h:f32,resolved:f32,local:f32)->f32 {
    let broad=smoothstep(limits.y-230.,limits.y+205.,h);
    let permanent=smoothstep(limits.x-140.,limits.x+260.,h);
    return mix(broad,resolved,local)*(1.-permanent)*smoothstep(0.,350.,limits.x-limits.y);
}

// The winter pass needs only a bilinear centre, always inside the four
// texel gutter. Gather at the common corner so coordinate rounding cannot
// change the quartet. Decode both byte planes before interpolating metres.
fn winter_elevation(page:LandscapePage)->f32 {
    let p=page.texel-.5;
    let corner=vec2f(page_origin(page.slot))+floor(p)+1.;
    let uv=corner/1056.;
    let layer=3*(page.slot>>4u);
    let low=round(textureGather(0,landscape_data,linear,uv,layer)*255.);
    let high=round(textureGather(0,landscape_data,linear,uv,layer+1)*255.);
    let metres=low+high*256.-32768.;
    // Gather order is bottom left, bottom right, top right, top left.
    let f=fract(p);
    return mix(mix(metres.w,metres.z,f.x),mix(metres.x,metres.y,f.x),f.y);
}

// Beyond the strata pass read just the centre elevation of the visible
// DEM. Follow colour opacity into the next resident page during a fade.
// Lower global levels have no measured height to place the snowline.
fn winter_height(ll:vec2f,first:u32,initial:vec2f)->vec2f {
    var mass=initial.y;
    var height=initial.x;
    for (var z=first;z>=3u;z--) {
        let opacity=natural_lod_weight(z);
        if opacity<=.001 {continue;}
        let page=landscape_page(ll,z,true);
        let contribution=(1.-mass)*opacity*page.fade;
        if page.slot<0 || contribution<=.001 {continue;}
        height+=winter_elevation(page)*contribution;
        mass+=contribution;
        if mass>=.999 {break;}
    }
    return vec2f(height,mass);
}

fn natural_relief(base: vec3f, ll: vec2f, world: vec3f, water: f32, mpp: f32,
                  unrecorded: f32, shelf: f32, missing_bank: f32, winter_land:bool,
                  winter:ptr<function,f32>) -> vec3f {
    let theme = map_theme();
    let oil = theme.realistic < .5 && view.road_layer.x != 4u;
    if water > .65 || all(base==vec3f(1.,0.,1.)) { return base; }
    if !oil && mpp>=LAND_MATERIAL_MPP {
        let orbit=orbital_ground(water,mpp);
        if orbit<=0. {return base;}
        let mineral=orbital_mineral(base);
        let shade=base*(1.76*mineral.y)+vec3f(-.024,-.005,.018)*mineral.z;
        return clamp(base+shade*(orbit*mineral.x),vec3f(0.),vec3f(1.));
    }
    let strength = ground_material_weight(water,mpp);
    let detailed_scale = mpp < LAND_MATERIAL_MPP && strength > .001;
    var layers:LandscapeLayers;
    if detailed_scale {layers=landscape_layers(ll);}
    let detailed = layers.fine.weight+layers.regional.weight;
    let weight = detailed+layers.parent.weight;
    var modern=0.;
    if detailed_scale {modern=1.-landscape_survey_mask(ll,mpp);}
    if oil && weight*modern<=.001 {return oil_macro(base,world,water,mpp,theme);}
    if !detailed_scale {return base;}
    let overview = smoothstep(110.,320.,mpp)*natural_lod_weight(5u);
    var fallback = base;
    if !oil && overview > .001 && weight*modern < .999 {
        fallback = mix(base,natural_overview_pbr(vec4f(base,water),ll,world,mpp),strength*overview);
    }
    if weight*modern <= .001 {return fallback;}
    // QPK parents carry relief and colour but no surveyed land classes.
    // Keep their albedo in the soil term until the cover pages arrive.
    var land=LandCover(0.,0.,0.,0.,0.,0.,0.,0.,0.);
    if detailed>.001 {
        land=mix_cover(land,blended_landcover(layers,detailed,mpp),detailed/weight);
    }
    // The filtered shelf can share a footprint with mapped snow. Keep its
    // full relief mask below, but assign only the unclassified cover here.
    land.snow+=min(shelf,max(0.,1.-classified_ground(land)));
    // QPK also contains a glaciated-area overlay on dry land. QSC only
    // stores the independent cover survey. Compare the ice palette after
    // removing the baked scalar relief light, only in its unassigned share.
    let unassigned_cover=max(0.,1.-classified_ground(land));
    let latitude_support=length(world.xz);
    var bank_paint=vec3f(0.);
    if unassigned_cover>.001 && water<=.001 {
        // water_surface has already restored the shelf part of a mixed
        // pixel. Match only the remaining colour, even on a partial shelf.
        let dry=(base-QPK_SHELF*shelf)/max(.001,1.-shelf);
        let glacier=unassigned_cover*dry_glacier_pigment(dry);
        land.snow+=glacier;
        bank_paint.z=glacier;
        // A filtered bank can hold both measured and unclassified pigment.
        // Keep the reflection within the remaining unsurveyed share.
        let absent=min(missing_bank,unassigned_cover);
        if absent*smoothstep(59.,70.,abs(ll.y))>.001 && view.road_layer.x!=4u {
            bank_paint.x=absent;
            bank_paint.y=bank_surroundings(layers,latitude_support);
        }
    }
    var slope = vec2f(0.);
    var height = 0.;
    var banks = 0.;
    var surrounding=0.;
    let polar_cap=latitude_support<.095;
    var reach=vec2f(0.);
    var opposite=vec2f(0.);
    let near=closeup_weight(mpp)*layers.fine.weight;
    let radius7=mix(.74,1.68,smoothstep(55.,290.,mpp));
    let reuse_cross=near>.001 && latitude_support>=.37 && radius7<1.;
    var fine_form:CloseupForm;
    var fine_height=0.;
    if near>.001 {
        // Consume the matrix here so the sixteen samples need not live
        // through the regional page loop or the rest of the paint pass.
        let page=layers.fine.page;
        let rows=height_stencil(page);
        let t=fract(page.texel-.5);
        let column=mix(vec4f(rows[0].y,rows[1].y,rows[2].y,rows[3].y),
            vec4f(rows[0].z,rows[1].z,rows[2].z,rows[3].z),t.x);
        fine_height=mix(column.y,column.z,t.y);
        if reuse_cross {
            let measured=close_cross(rows,page.texel,column,radius7,cos(radians(ll.y)))*layers.fine.weight;
            slope=measured.xy;
            banks=measured.z;
            surrounding=measured.w;
            height=fine_height*layers.fine.weight;
        }
        let dry_face_site=water<=.001 && shelf<=0. && missing_bank<=0.
            && (fine_height>350. || layers.fine.weight<1.);
        fine_form=closeup_form(rows,t,ll.y,dry_face_site);
    }
    for (var i=select(0u,1u,reuse_cross); i<3u; i+=1u) {
        var layer = layers.fine;
        if i == 1u { layer = layers.regional; }
        if i == 2u { layer = layers.parent; }
        if layer.weight <= .001 { continue; }
        let radius = max(.60,radius7/f32(1u<<i));
        let level=select(7u-i,layers.parent_level,i==2u);
        slope += landscape_slope(layer.page,ll.y,radius,level)*layer.weight;
        // In this cap landscape_slope always reaches the 3.5-texel gutter.
        if polar_cap {
            reach+=layer.weight*vec2f(3.5,radius)*(PI*EARTH/f32(256u<<level));
            opposite+=opposing_heights*layer.weight;
        }
        banks+=valley_height*layer.weight;
        surrounding+=surrounding_height*layer.weight;
        height += landscape_elevation(layer.page,vec2f(0.))*layer.weight;
    }
    // The shelf overlay did not replace the marine elevation frame. Keep
    // the measured height, but do not light its submerged gradient and
    // curvature as the exposed face of floating ice.
    var relief_share=1.;
    if shelf>0. && height<0. {
        relief_share-=shelf*smoothstep(0.,8.*weight,-height);
        slope*=relief_share;
        banks=mix(height,banks,relief_share);
        surrounding=mix(height,surrounding,relief_share);
    }
    var unresolved=vec2f(0.);
    var snow_north=vec2f(0.,1.);
    var cap_light=mat2x2f(vec2f(1.,0.),vec2f(0.,1.));
    if polar_cap {
        // Use the same tangent frame as the brush lips on either cap.
        // A longitude step can become smaller than a screen pixel even
        // at the largest available gutter radius. Fade its unreliable
        // directional light, without changing the measured terrain grade.
        let turn=1.-smoothstep(.014,.095,latitude_support);
        let span=reach.x*latitude_support/weight;
        let resolved=smoothstep(0.,mpp,span);
        let axis=vec2f(world.z,sign(world.y)*world.x)/max(.000001,latitude_support);
        let key=mix(vec2f(1.,0.),axis*resolved,turn);
        cap_light=mat2x2f(key,vec2f(-key.y,key.x));
        // A north-south pair that straddles the pole cannot define a
        // meridian slope. Fade it in over the next actual DEM radius.
        let radius=max(1.,reach.y/weight);
        let meridian=smoothstep(radius,2.*radius,EARTH*asin(latitude_support));
        let north_key=mix(vec2f(1.,0.),axis*meridian,turn);
        snow_north=vec2f(-north_key.y,north_key.x);
        unresolved=turn*(1.-vec2f(resolved,meridian));
    }
    let cover = rural_cover(land,length(slope)/weight,height/weight,0.0);
    let grade=length(slope)/weight;
    let bank_rise=(banks-height)/weight;
    let valley=max(cover.damp,smoothstep(1.5,14.,bank_rise));
    let ground_gain = strength*modern*weight;
    // At regional scale the top-three close materials are subpixel. Blend
    // out their texture reads before applying the shared biome and relief.
    let cultivation=historical_fields(ll,cover,grade,height/weight,mpp);
    let farm=cultivation.x;
    // Avoid three full material samples under the alpine rock/ice layer
    // and field interiors. Ease them back in at the regional transition.
    let alpine=smoothstep(3200.,4400.,height/weight)*(1.-smoothstep(90.,190.,mpp));
    // At 2 km the BC7 colours replace the legacy PBR scans, including
    // their ambient occlusion and steep-face selection.
    let detail_gain=smoothstep(32.,79.,mpp)*(1.-smoothstep(90.,210.,mpp))*detailed/weight
        *min(1.,classified_ground(cover))
        *(1.-max(farm,alpine)*ground_gain);
    // Reuse the mesh's cubic basis in the alpine pass too. Differencing
    // bilinear heights for curvature otherwise lights entire DEM rows.
    var form=vec3f(slope/weight,0.);
    var mountain_form=0.;
    var slope_gain=0.;
    var crest_delta=vec2f(0.);
    var crest_axis=vec3f(0.);
    var paint_valley=valley;
    if near>.001 {
        // Leave the lowlands, shores and polar footprint on the wider
        // estimate. On upland slopes follow the cubic mesh throughout
        // the turn, including a crest where the wide gradient cancels.
        let upland=smoothstep(350.,1270.,height/weight)*smoothstep(.12,.37,latitude_support)
            *(1.-smoothstep(.01,.22,cover.damp+farm+cover.urban));
        let fine=fine_form;
        let relief=max(max(length(fine.slope),grade),.42*abs(fine.bend));
        mountain_form=select(0.,upland*smoothstep(.04,.16,relief),
            water<=.001 && shelf<=0. && missing_bank<=0.);
        slope_gain=fine.light_gain;
        crest_delta=fine.crest_delta*mountain_form*near;
        crest_axis=fine.spine;
        let normal=mix(fine.slope*relief_share,slope/weight,.19*(1.-mountain_form));
        form=vec3f(normal,mix(fine.bend,fine.mountain_bend,mountain_form)*relief_share);
        paint_valley=mix(valley,max(cover.damp,smoothstep(1.5,14.,fine.hollow)),near*mountain_form);
    }
    var motif=base;
    var scan_light=0.;
    if detail_gain>.001 || view.road_layer.x==4u {
        let close=ground_motif(base,ll,world,cover,slope/weight,height/weight,form,layers.fine,water,
            mpp,unrecorded,ground_gain);
        motif=mix(base,close.rgb,select(detail_gain,1.,view.road_layer.x==4u));
        scan_light=close.w*detail_gain;
    }
    var ground=motif;
    var ice_plane=0.;
    var sheet_lay=vec3f(0.);
    var snow_paint=0.;
    var bare_paint=vec2f(0.);
    var dry_face=0.;
    var high_face=0.;
    var cliff=0.;
    var wall=0.;
    var alpine_lay=0.;
    var terrain=0.;
    var brush_flow=vec4f(0.);
    var plant_paint=vec4f(0.);
    var canopy_lay=0.;
    var wet_lay=0.;
    let paint_grade=mix(slope/weight,form.xy,near)*ground_gain;
    var tilt=cap_light*paint_grade;
    var planes:MountainLight;
    if view.road_layer.x!=4u && mpp<1250. {
        let ridge=clamp((height-surrounding)/(weight*95.),-1.,1.);
        let mountain=near*max(mountain_form,smoothstep(.05,.19,grade));
        let normal_slope=mix(slope/weight,form.xy,mountain);
        let crest=mix(ridge,clamp(form.z,-1.,1.),mountain);
        let local=select(0.,detailed/weight*(1.-smoothstep(250.,580.,mpp)),
            view.settings.y<.5 && water<=.001);
        // A metre step in a narrow Z7 column can dominate the grazing
        // light on a level sheet. Reuse landscape_slope's wider east
        // baseline before rotating the two axes into the polar frame.
        var sheet_grade=paint_grade;
        if near>0. && latitude_support<.37 {
            let column=latitude_support*(PI*EARTH/f32(256u<<7u));
            let resolved=smoothstep(.12,.37,latitude_support)*smoothstep(.7*mpp,1.75*mpp,column);
            sheet_grade.x=mix(slope.x/weight*ground_gain,paint_grade.x,resolved);
        }
        let light_slope=cap_light*normal_slope;
        var sheet=SheetLight(cap_light*sheet_grade,light_slope,crest,valley,0.);
        if polar_cap && dot(normal_slope,normal_slope)<.035*.035 {
            let frame=mat2x2f(cap_light[0],snow_north);
            sheet.tilt=frame*sheet_grade;
            sheet.normal_slope=frame*normal_slope;
            sheet.unresolved=-dot(frame*(unresolved*sheet_grade),LANDSCAPE_SUN.xy);
            // Remove the centre height before applying the confidence.
            // An unresolved pair contributes zero curvature, not a
            // second copy of the surviving axis. Preserve shelf masking.
            let residual=(opposite-vec2f(height))*(relief_share/weight)*(1.-unresolved);
            sheet.ridge=clamp(-.5*(residual.x+residual.y)/95.,-1.,1.);
            sheet.valley=max(cover.damp,smoothstep(1.5,14.,max(residual.x,residual.y)));
        }
        // Resolve a shoulder only where both footprints see a slope
        // facing the same way. A crest straddled by the wider stencil
        // keeps its own relief instead of borrowing the opposite face.
        let local_grade=length(paint_grade);
        let agreement=dot(slope/weight,paint_grade)/max(.0001,grade*local_grade);
        let slope_match=smoothstep(.032,.074,min(grade,local_grade))
            *(1.-smoothstep(.22,.43,max(grade,local_grade)))*smoothstep(.22,.86,agreement);
        // Unlike the dry-scrub cut, broad face support persists on a
        // steep wall. Where the near stencil fades, only the wider
        // measured grade is available to distinguish a sustained face.
        let face_support=smoothstep(.11,.52,grade)*mix(1.,smoothstep(.12,.87,agreement),near);
        // Compare the wider centre-minus-neighbours residual with the
        // cubic bend before blending them. A flat bench or opposite
        // signs at the two footprints cannot establish a rock turn.
        let bend_support=near*smoothstep(.005,.079,ridge*form.z);
        // Require two resolved slopes on the same side of the crest.
        // Compare unit normals at equal gain so changing steepness also
        // breaks a long brush passage on an otherwise constant bearing.
        let plane_support=near*mountain_form*local*smoothstep(.05,.17,min(grade,local_grade))
            *smoothstep(.08,.64,agreement)*(1.-smoothstep(.01,.23,cover.forest+cover.crop));
        if plane_support>0. {
            let wide=normalize(vec3f(-1.35*(cap_light*(slope/weight)),1.));
            let tangent=-1.35*(cap_light*form.xy);
            let fine=normalize(vec3f(tangent,1.));
            let delta=fine-wide;
            // Keep the measured normal difference and brush direction
            // unchanged. Only sustained, agreeing faces get the bounded
            // light difference, before the snow and wall rolloffs.
            let confidence=near*smoothstep(.52,.91,agreement)
                *(1.-smoothstep(.045,.19,dot(delta,delta)));
            let sharpened=normalize(vec3f(tangent*(1.+slope_gain),1.));
            let shift=dot(sharpened-fine,LANDSCAPE_SUN);
            let recovery=confidence*shift*inverseSqrt(1.+shift*shift/.0049);
            planes=MountainLight(dot(wide,LANDSCAPE_SUN)-LANDSCAPE_SUN.z,
                dot(delta,LANDSCAPE_SUN),plane_support,plane_support*(1.-smoothstep(.0025,.058,dot(delta,delta))),
                recovery,vec2f(0.),vec3f(0.));
        }
        // Keep the broader footprint independent of gradient agreement:
        // the two local slopes cancel at the bottom of a narrow valley.
        let relief_support=near*mountain_form*local*smoothstep(.37,.52,latitude_support)
            *(1.-smoothstep(.01,.23,cover.forest+cover.crop));
        if reuse_cross && relief_support>.001 {
            planes.shelter=relief_support*mountain_shelter(layers.fine.page,fine_height,latitude_support,fine_form.slope);
        }
        planes.crest_delta=(cap_light*crest_delta)*local*(1.-smoothstep(.01,.23,cover.forest+cover.crop));
        let strata=natural_strata(motif,ll,world,cover,normal_slope,height/weight,crest,paint_valley,mpp,
            farm,cultivation.y,oil,tilt,local,scan_light,bank_rise,bank_paint,light_slope,form.z*near,sheet,slope_match,face_support,
            bend_support,planes);
        let strata_gain=ground_gain*(1.-smoothstep(660.,1250.,mpp));
        if oil && alpine_view() && shelf<=0. && missing_bank<=0. && water<=0. {
            alpine_normal=strata.sand_face*(strata_gain*(1.-mountain_form));
        }
        if winter_land {
            // The strata colour goes through two blends. Supply only
            // the missing share, reusing the filtered height and climate.
            let limits=snow_limits(ll.y,strata.climate_moisture);
            let resolved=1.-smoothstep(660.,1250.,mpp);
            var sample_height=vec2f(height,weight);
            if weight<.999 && layers.parent_level>3u && layers.parent.weight>.001 {
                // The full slope pass stops at its first parent. During a
                // crossfade retain the visible part of the next height too.
                sample_height=winter_height(ll,layers.parent_level-1u,sample_height);
            }
            let snow=winter_extension(limits,sample_height.x/sample_height.y,farm_site.y,resolved);
            let open_ground=(1.-.53*cover.forest*resolved)*(1.-max(0.,cover.snow-bank_paint.z));
            *winter=snow*open_ground*modern*sample_height.y*(1.-ground_gain*strata_gain);
        }
        if polar_cap {tilt=mix(tilt,sheet.tilt,strata.weak_sheet*strata_gain);}
        ground=mix(motif,strata.color,strata_gain);
        ice_plane=strata.sheet*strata_gain;
        sheet_lay=strata.sheet_lay;
        snow_paint=local*strata_gain*max(strata.sheet,farm_site.y)*(1.-farm)
            *(1.-smoothstep(.03,.54,cover.forest+cover.urban));
        bare_paint=strata.mineral*strata_gain;
        dry_face=strata.dry_face*strata_gain;
        high_face=strata.high_face*strata_gain;
        if oil && near>0. {
            // The lowland terrain mask excludes snow. Use the same
            // resident mountain footprint on both sides of the snowline.
            alpine_lay=near*mountain_form*local*strata_gain*(1.-ice_plane)
                *(1.-smoothstep(59.,70.,abs(ll.y)))
                *(1.-smoothstep(0.,.13,cover.forest+cover.crop+cover.urban+cover.damp+farm));
            // Both footprints must see the same slope. Keep the lay
            // across lit and shaded rock and let it pass more lightly
            // through resolved gaps between crowns on a sloping stand.
            let support=smoothstep(.28,.87,agreement)*smoothstep(.052,.17,min(grade,local_grade));
            cliff=max(high_face,.52*strata.plants.z*strata_gain)*near*support;
            // Let the same broad heel cross the change from rock to snow.
            // Keep the separate treeline and wet ground strokes in gaps.
            wall=near*support*smoothstep(.014,.32,high_face)*local
                *(1.-smoothstep(.01,.21,cover.forest+cover.crop+cover.urban+cover.damp+farm));
        }
        terrain=strata.terrain*strata_gain;
        brush_flow=strata.flow;
        canopy_lay=strata.canopy_lay*strata_gain;
        wet_lay=strata.wet_lay*strata_gain;
        plant_paint=strata.plants*vec4f(strata_gain,1.,strata_gain,strata_gain);
    }
    if mpp<145. {
        let suitable=(1.-smoothstep(.04,.135+valley*.04,grade))
            *(1.-smoothstep(.12,.60,cover.forest+cover.snow))
            *(1.-smoothstep(.30,.72,cover.bare))
            *(1.-smoothstep(.01,.32,water));
        var wash=mix(suitable,.21,farm);
        if cultivation.z>0. && abs(ll.y)>=23.5 {
            // Match the winter component of fields_1900. Losing a parcel
            // to the modern mask must not replace its exposed substrate
            // with a stronger fallow wash in either rendering style.
            let winter_weight=1.-smoothstep(.20,.80,abs(local_season(ll.y)-3.));
            let lowland=(1.-smoothstep(465.,1230.,height/weight))*(1.-smoothstep(.035,.13,grade));
            let dry=1.-smoothstep(0.,.12,cover.forest+cover.damp+cover.snow+farm_site.y+cover.bare);
            wash-=max(0.,suitable-.21)*cultivation.z*winter_weight*lowland*dry;
        }
        farm_site.x=wash*ground_gain;
    }
    let lit=ground_temperature(ground,world,water,mpp,cover.damp,smoothstep(.015,.28,grade));
    var painted=mix(fallback,lit,ground_gain);
    if oil {
        let canopy=smoothstep(.17,.78,cover.forest)*(1.-.68*farm_site.y)*(1.-.74*plant_paint.z);
        let mineral=max(smoothstep(.056,.36,grade),max(cover.snow,farm_site.y));
        // Open the broad face of the same fixed brush on an ice plain.
        // Keep the narrow chisel on a steep mineral face.
        let brush=vec3f(canopy,min(1.,mineral)*(1.-.79*ice_plane),0.);
        // Give the existing low brush access to the exposed floor only.
        // Leave packed crowns, surveyed fields and the cover data intact.
        let sward=plant_paint.w;
        let bank_lay=sward*max(0.,1.-cover.grass-cover.shrub);
        let low_cover=clamp(vec2f(cover.grass+bank_lay,cover.shrub),vec2f(0.),vec2f(1.))
            *(1.-farm)*(1.-mineral);
        let meadow=clamp(low_cover.x+low_cover.y,0.,1.)*(1.-smoothstep(.03,.13,grade));
        let steeper=smoothstep(.026,.156,length(paint_grade));
        // Parent pages carry DEM and ice pigment but no detailed cover.
        // Retain the existing dry sheet through the page handoff. Do not
        // extend this treatment to seasonal snow, shelf or bank mixtures.
        let ice_wash=select(0.,ice_plane*smoothstep(.78,.99,farm_site.y)*smoothstep(0.,35.,height/weight)
            *(1.-smoothstep(.014,.074,max(grade,length(tilt))))
            *(1.-smoothstep(0.,.14,cover.forest+cover.urban+cover.damp+farm)),
            view.settings.y<.5 && water<=0. && shelf<=0. && missing_bank<=0.);
        // Require a slope in both DEM footprints. A single high texel
        // in flat pasture cannot turn the entire wash into knife work.
        let base_flank=terrain*smoothstep(.032,.109,grade)*smoothstep(.022,.084,length(paint_grade))
            *(1.-smoothstep(0.,.09,bare_paint.y+ice_plane+farm_site.y+cover.snow))
            *(1.-.82*brush_flow.w)*(1.-.64*plant_paint.x*canopy);
        // The exposed part of a cliff can lie above the climatic ice
        // line. Carry one brush direction across the retained snow edge.
        let flank=max(max(base_flank,dry_face),high_face*(1.-farm_site.y));
        let snow_cut=high_face*farm_site.y;
        // Require both DEM footprints to be level. A bank or escarpment
        // resolved by either footprint keeps its original relief and knife.
        let level_ground=1.-smoothstep(.007,.032,max(grade,length(paint_grade)));
        // A modern crop fraction can share the lay of an open plain.
        // Keep the historical field mask separate so the parcel cuts,
        // planting and fallow colours remain visible.
        let flat_wash=terrain*level_ground*(1.-.44*bare_paint.x)*(1.-.13*cover.crop)
            *(1.-smoothstep(.025,.37,cover.forest*(1.-sward*plant_paint.z)+farm+bare_paint.y+cover.snow+farm_site.y));
        // Group neighbouring strokes before drawing the individual tips.
        // A bank of snow and exposed rock on the same face share a lay.
        // Keep the lowland wash and the level ice brush separate.
        let plane=ground_field(world.zxy*(EARTH/17300.));
        let slip=ground_field(world.yzx*(EARTH/3290.)+.7*plane)*(1.-smoothstep(230.,930.,mpp));
        // Preserve the ordinary wash on seasonal snow and where the dry
        // page lacks snow pigment. Use the filtered sheet light, including
        // its polar confidence, rather than normalizing a weak gradient.
        var sheet_support=0.;
        var drag_load=0.;
        var sheet_drag=0.;
        if ice_wash*sheet_lay.z>0. {
            sheet_support=sheet_lay.z*smoothstep(.38,.93,cover.snow);
            drag_load=smoothstep(-.27,.29,sheet_lay.y-.64*plane+.38*slip);
            sheet_drag=ice_wash*sheet_support*(.34+.66*drag_load);
        }
        let snow_brush=vec4f(snow_paint*vec2f(1.-steeper,steeper),ice_wash,sheet_drag);
        let sustained=smoothstep(.078,.226,min(grade,length(paint_grade)))
            *smoothstep(350.,1270.,height/weight)
            *(1.-smoothstep(.01,.22,cover.forest+cover.urban+cover.damp+farm));
        // The two gradients can cancel right on the crest. Keep the
        // curved shoulder in the same paint pass as its adjacent faces.
        let shoulder_lay=alpine_lay*crest_axis.z*smoothstep(.056,.24,form.z);
        let mountain_lay=max(shoulder_lay,max(wall,max(high_face,sustained*max(flank,snow_brush.y))));
        let cluster=smoothstep(.10,.42,abs(.87*slip-.63*plane));
        let shared_pull=max(wall,min(cliff,max(flank,mountain_lay)));
        let lay_slope=mix(paint_grade,slope/weight*ground_gain,
            max(.34*dry_face,mountain_lay*(.47-.23*shared_pull)));
        // Where the two gradients disagree, release the radial bevel
        // even if the saddle or summit has no stable long axis.
        let sweep_weight=near*mountain_form*max(mountain_lay,flank);
        let agreement=smoothstep(.001,.017,dot(paint_grade,slope/weight));
        let bevel_fade=sweep_weight*max(.84*crest_axis.z,.76-.52*agreement);
        let spine=vec4f(crest_axis*(.84*sweep_weight),bevel_fade);
        let steady=planes.steady*mountain_lay;
        var trim=vec2f(0.);
        var turning=0.;
        var relief_light=0.;
        if alpine_lay*mountain_lay>0. {
            // The transverse correction is already in diffuse incidence.
            let local_normal=normalize(vec3f(-1.35*(cap_light*form.xy),1.));
            let broad_normal=normalize(vec3f(-1.35*(cap_light*(slope/weight)),1.));
            let delta=local_normal-broad_normal;
            turning=max(smoothstep(.0006,.018,dot(delta,delta)),smoothstep(.055,.32,abs(form.z)));
            if alpine_view() {
                // Keep magnitude through the zero crossing of a crest. These
                // are east/north axes throughout alpine_lay's latitude band.
                let face_xy=broad_normal.xy+delta.xy*(.60+.27*turning);
                let ice=max(land.snow,cover.snow)+ice_plane+shelf;
                let exposed=(1.-smoothstep(0.,.10,ice))
                    *(1.-smoothstep(.01,.21,cover.grass+cover.shrub+cover.damp));
                let rock_snow=max(max(high_face,wall),max(bare_paint.x,farm_site.y));
                alpine_normal+=face_xy*(alpine_lay*mountain_lay*exposed
                    *smoothstep(.01,.24,rock_snow)*smoothstep(450.,1450.,height/weight));
            }
            let mixed=4.*farm_site.y*(1.-farm_site.y);
            trim=alpine_lay*mountain_lay*vec2f(.23*wall+.18*turning+.12*mixed,
                .07*wall+.16*turning+.14*mixed);
            // Keep the signed turn of the actual surface. Neither the
            // snow fraction nor a brush edge can generate a bright rim.
            let shift=dot(delta,LANDSCAPE_SUN);
            relief_light=.063*shift/(.105+abs(shift));
        }
        var mark=oil_stroke_field(world,lay_slope,spine,steady,trim,mpp,brush,vec4f(low_cover,1.,max(terrain,mountain_lay)),
            bare_paint,brush_flow,snow_brush,max(flank,mountain_lay),flat_wash,shared_pull,wall,canopy_lay);
        // Limit the raised edge before the ordinary snow underpaint and
        // the mountain knife split. Keep the pigment and stroke body.
        // An open crest can carry a tip even where opposite slopes cancel.
        if alpine_lay*farm_site.y>0. {
            let enclosed=max(planes.shelter.x,planes.shelter.y);
            let unsteady=(1.-.86*crest_axis.z)*(1.-agreement);
            let rest=alpine_lay*farm_site.y*max(enclosed,.82*unsteady);
            mark.ridge*=1.-.72*rest;
            mark.plant_lip*=1.-.79*rest;
        }
        // The open snow brush excludes forest. On wooded snow slopes
        // ease the raised underpaint, keeping the DEM light and crest.
        var base_mark=mark;
        if near*farm_site.y>0. && cover.forest>.22 && water<=0. && shelf<=0.
            && missing_bank<=0. && view.settings.y<.5 {
            let snow_wood=near*smoothstep(.22,.78,farm_site.y)*smoothstep(.22,.72,cover.forest)
                *(1.-smoothstep(.01,.22,cover.crop+cover.urban+cover.damp+farm))
                *(1.-smoothstep(1400.,2600.,height/weight))*(1.-ice_plane)*(1.-mountain_lay);
            let support=steeper*smoothstep(.026,.108,grade)*(.60+.40*agreement);
            let crest=crest_axis.z*smoothstep(.04,.31,form.z);
            let rest=snow_wood*support*(1.-.64*crest);
            base_mark.ridge*=1.-.79*rest;
            base_mark.stroke*=1.-.32*rest;
        }
        let paint=oil_paint(lit,tilt,base_mark,oil_zoom_weights(mpp),brush,oil_overlay_gain(mpp),theme);
        // Lay the impasto in grouped passes, leaving broad planes between
        // them. Keep the cut of a steep face strong all the way to its crest.
        let face=smoothstep(.022,.168,grade);
        let rake=clamp(-dot(tilt,LANDSCAPE_SUN.xy)*4.,-.32,.32);
        let swath=plane+.62*slip-.14*mix(valley,cover.damp,meadow)+rake;
        // A thin pass still carries colour on the quiet side of a plain.
        // Individual loaded strokes can cut across the larger swath.
        let pressure=smoothstep(-.21,.43,swath+.22*abs(mark.stroke));
        // Pick up paint in groups, with rests on both lit and shaded
        // planes. A damp meadow keeps a broad wash at the water's edge.
        let group=smoothstep(.04,.56,abs(slip-.54*plane)+.14*abs(mark.stroke));
        let clearing=mix(.12,.68,group)*mix(1.,.37,smoothstep(.05,.53,cover.damp));
        let open=mix(mix(.30,.84,pressure),clearing,meadow)
            *(1.-.44*mineral)*(1.-.42*farm_site.y)*(1.-.27*canopy);
        let ice_load=mix(.16,.55,pressure);
        let rock=mix(.37,1.,pressure)+.29*(1.-pressure)*smoothstep(.17,.42,grade);
        // Let the parcel strokes and banks carry the foreground. Keep
        // the sky wash on snow and the unworked sides of the district.
        let plots=farm*(1.-farm_site.y)*(1.-smoothstep(62.5,122.,mpp))
            *(1.-clamp(cover.forest+cover.damp+cover.urban+cover.bare,0.,1.));
        let load=oil_dry(water)*(1.-.48*cover.urban)*(1.-.39*farm-.39*plots);
        // Reserve broad unbroken washes between loaded passages. Rock
        // holds its cut on a slope while sand takes much sparser strokes.
        let bed=mix(mix(open,ice_load,ice_plane),rock,face);
        let broken=mix(.12,.84,group)+.14*face;
        let laid=mix(mix(bed,broken,bare_paint.x),.08+.53*group*pressure,bare_paint.y);
        let stroke=smoothstep(-.36,.28,swath)-.5;
        let lip=smoothstep(.12,.28,swath)*(1.-smoothstep(.28,.49,swath));
        let low_paint=vec3f(.033,.022,-.009)*low_cover.x+vec3f(.020,.034,.012)*low_cover.y;
        let mineral_paint=vec3f(.062,.025,-.014)*bare_paint.x+vec3f(.041,.048,.029)*bare_paint.y;
        let broad=(vec3f(.062,.046,.023)+low_paint+mineral_paint)*stroke+vec3f(.019,.016,.010)*lip;
        // Group the short accents on the margins of the broad wash.
        // Its interior carries the local ground pigment. At regional
        // scale leave wider rests between groups to keep rivers legible.
        let fill=max(meadow,canopy)*(1.-face);
        let foliage=terrain*fill;
        let distant=smoothstep(76.,224.,mpp);
        let edge=abs(.78*plane+.47*slip+rake-.14*cover.damp);
        let accents=(1.-smoothstep(.07,.36,edge))*smoothstep(.09,.43,abs(slip-.64*plane));
        let passage=(.17+.54*accents+.13*pressure)*(1.-.31*distant);
        // On a broad sheet or mineral plain, leave the interior of a
        // wash intact. A few grouped pulls straddle its broken boundary.
        // Uphill the actual slope takes precedence over this spacing.
        let bare_plane=(bare_paint.x+bare_paint.y)*(1.-steeper);
        let flat_load=max(bare_plane,snow_brush.x);
        let scrape=smoothstep(.12,.53,abs(plane-.82*slip))
            *(1.-smoothstep(.07,.36,abs(.83*plane+.56*slip+.36*rake)));
        let thin=.052+.16*group+.49*scrape;
        var pigment=mix(mix(laid,passage,foliage),thin,flat_load);
        let lift=clamp(dot(mark.ridge,LANDSCAPE_SUN.xy),-.48,.51);
        let shoulder=vec3f(.087,.079,.051)*(lift+.34*mark.stroke)*face;
        let daub=mix(vec3f(.057,.041,.026),vec3f(.038,.055,.037),canopy)*mark.stroke*fill;
        let blade=vec3f(.081,.084,.093)*(lift+.45*mark.stroke);
        let impasto=terrain*(shoulder*(.18+.82*group)+daub*accents*(1.-.53*distant)*(1.-plant_paint.x))
            +blade*(.77*flat_load*scrape+snow_brush.y*(.32+.53*group));
        let undercoat=mix(broad,vec3f(.058,.054,.036)*stroke+vec3f(.013,.012,.009)*lip,foliage);
        let wash_tint=mix(vec3f(.090,.064,.039),vec3f(.067,.071,.079),snow_brush.x);
        var wash=mix(undercoat,wash_tint*(stroke+.49*lip*group),flat_load);
        var raised=vec3f(0.);
        if plant_paint.x>0. {
            // Two shoulders on one continuous wash. A loaded tip can
            // break across the join without outlining the whole stand.
            let moisture=brush_flow.z;
            let wet=brush_flow.w*(1.-.51*sward);
            let rest=distant*(1.-canopy)*(1.-wet)*(1.-face);
            let dab=mark.stroke*(1.-.42*rest)*(1.-.53*canopy_lay);
            // Group crown strokes on the stand's broad side. Let short
            // pulls turn the fold locally without splitting its interior.
            let key=plant_paint.y+(.23*dab+.13*slip)*(1.-.37*canopy);
            let plant_plane=smoothstep(-.29,-.07,key)+smoothstep(.06,.27,key)-1.;
            let straw_tint=mix(vec3f(.068,.046,.018),vec3f(.041,.051,.029),moisture);
            let tint=mix(straw_tint,vec3f(.046,.046,.034),canopy);
            // Crown shade is already in the substrate. Keep the grouped
            // brushwork without shading the whole stand a second time.
            let crown_plane=plant_plane-.39*canopy*min(0.,plant_plane);
            let laid_tone=tint*(crown_plane+(.32+.15*canopy)*dab)*(1.-.56*wet);
            wash=mix(wash,laid_tone,plant_paint.x);
            // A few exposed groups take a loaded edge. Use the same
            // filtered stand light for the pigment and the signed lip.
            let break_light=smoothstep(-.04,.32,key+.36*rake+.12*brush_flow.y)
                *(1.-smoothstep(.33,.67,key))*(1.-.57*distant);
            let press=mix(.21+.79*group,.17+(.38+.63*group)*break_light,canopy);
            let rim=(mark.plant_lip+.26*lift)*press*(1.-.37*distant)*(1.-.76*wet);
            let paste=mix(vec3f(.181,.139,.082),vec3f(.119,.122,.097),canopy);
            raised=plant_paint.x*paste*rim*(1.-canopy_lay*(.80-.38*group));
            let layer=mix(.31+.32*group,.17+.48*press,canopy);
            pigment=mix(pigment,layer*(1.-.52*wet)*(1.-.38*rest),plant_paint.x);
        }
        var color=mix(lit,paint,load*pigment)+load*(wash*ground_gain*(1.-.52*ice_plane)+impasto+raised);
        if ice_wash>0. {
            // Keep the measured sheet light under a broad wash. Open
            // stretches carry its tint alone. The same two fixed fields
            // gather the shorter cuts around turns in the long stroke.
            let turn=.84*plane+.41*slip+.54*rake;
            let bank=smoothstep(-.45,-.06,turn)+smoothstep(.07,.47,turn)-1.;
            let veil=vec3f(.034,.032,.026)*bank+vec3f(.018,.012,.003)*slip;
            let charge=.12+.37*group+.55*scrape;
            let side=clamp(.72*mark.stroke+.52*lift,-.67,.67);
            let tip=smoothstep(.085,.38,abs(side))*scrape;
            let cut=vec3f(.095,.098,.106)*side*(charge+.71*tip);
            var deposit=veil+cut+(paint-lit)*(.08+.31*charge);
            if sheet_support>0. {
                // Two offset passes take their colour from the same sheet.
                // Let the heel interrupt the join, keeping the interiors
                // broad even when the fine brush changes at a level handoff.
                let sheet_pass=.76*plane+.61*sheet_lay.y+.48*sheet_lay.x;
                let heel=.13*mark.stroke*(.42+.58*drag_load);
                let first=smoothstep(-.33,.09,sheet_pass+heel)-.5;
                let second=smoothstep(-.04,.31,sheet_pass+.29*slip-.17*sheet_lay.y-heel)-.5;
                let body=vec3f(.078,.063,.039)*first+vec3f(.063,.061,.054)*second
                    +vec3f(.053,.046,.035)*sheet_lay.x;
                // Keep the signed brush lip on a few loaded shoulders.
                // Avoid stacking a second dark dab over every short cut.
                let shoulder_load=1.-smoothstep(.09,.39,abs(sheet_pass-.24*slip+.05));
                let carry=shoulder_load*(.21+.79*drag_load);
                let edge_light=clamp(lift+.28*mark.stroke,-.27,.46);
                let lip_light=smoothstep(.08,.34,edge_light)*carry;
                let paste=vec3f(.082,.083,.087)*edge_light*(.23+.86*carry)
                    +vec3f(.096,.087,.066)*lip_light+(.09+.17*carry)*(paint-lit);
                deposit=mix(deposit,body+paste,sheet_support);
            }
            color=mix(color,lit+load*deposit,ice_wash);
        }
        if flat_wash>0. {
            // Stain the lit substrate without adding a second relief light.
            // Let the same broad stroke cross mixtures of grass and damp
            // soil. Change its pigment and drag with the measured cover.
            let damp=max(brush_flow.w,cover.damp);
            let margin=4.*cover.damp*(1.-cover.damp);
            let field=mix(vec3f(.069,.047,.026),vec3f(.071,.065,.033),meadow);
            let earth=mix(field,vec3f(.080,.048,.036),cover.bare);
            let moisture=max(brush_flow.z,damp);
            let tint=mix(earth,vec3f(.040,.057,.047),moisture);
            // Carry warm and cool colour over several brush lengths.
            // Use the broad plant wash rather than the relief or the
            // individual stroke to place the transition between them.
            let open_ground=clamp(meadow+cover.bare+.68*cover.crop,0.,1.)*(1.-damp*(1.-.58*sward));
            let key=.92*plane+.29*slip+.24*plant_paint.y*meadow;
            let hue=mix(vec3f(.047,.011,-.018),vec3f(.029,.003,-.027),moisture);
            let stain=tint*(.84*stroke+.21*plant_paint.y*meadow)
                +hue*open_ground*(smoothstep(-.32,.29,key)-.5);
            // Leave the substrate exposed between groups. A narrower
            // passage within each group carries the thick, signed edge.
            let density=mix(.26+.57*cluster+.13*margin,.13+.91*cluster,open_ground);
            let body=smoothstep(-.39,-.06,mark.stroke)+smoothstep(.055,.36,mark.stroke)-1.;
            let layer=(.72*body+.42*mark.stroke)*density*(1.-.28*distant);
            let loaded=cluster*(.43+.57*smoothstep(.04,.33,abs(mark.stroke)));
            let drag=mark.plant_lip*(.24+loaded*(.76+.64*open_ground+.49*sward))*(1.-.59*distant);
            // Keep the lower wet meadow visible between long oil pulls.
            let coat=stain*ground_gain*(1.-.43*wet_lay)+tint*layer*(1.-.42*wet_lay)
                +mix(tint,field,.42)*1.92*drag*(1.-.20*wet_lay);
            let shade=mix(.39,1.,smoothstep(.04,.24,dot(lit,OIL_LUMA)));
            color=mix(color,lit+load*shade*coat,flat_wash);
        }
        if flank>0. && mountain_lay<1. {
            // Measured aspect and curvature set the shared light. Keep
            // individual planes visible even on the shaded side of a ridge.
            let convex=brush_flow.x;
            let margin=canopy*brush_flow.y;
            let recess=smoothstep(.035,.31,-convex-.44*rake);
            let run=smoothstep(-.24,.51,.41*convex+.38*rake+.46*group+.13*margin+.23*mark.stroke-.16);
            let charge=(.31+.69*run)*(1.-.49*recess);
            let panel_key=.78*rake+.38*convex+.22*slip+.14*plane+.25*mark.stroke;
            let panel=smoothstep(-.27,-.04,panel_key)+smoothstep(.04,.25,panel_key)-1.;
            let body=vec3f(.045,.044,.042)+.052*lit;
            let plane_tone=panel*(.66-.37*recess)+.48*mark.stroke+.23*lift;
            // The short lip fades first. Limit only the extra light from
            // this coat together with the sheen already present in paint.
            let broken_tip=smoothstep(.047,.28,mark.plant_lip)*smoothstep(-.13,.26,lift);
            let edge_light=vec3f(.078,.078,.073)*broken_tip*charge*(1.-.72*distant);
            var deposit=(paint-lit)*(.25+.24*charge)+body*plane_tone+edge_light;
            if dry_face>0. {
                // The broad side turns with the measured slope. The lip
                // belongs to one loaded tip, never to a whole contour.
                let facing=clamp(-dot(lay_slope,LANDSCAPE_SUN.xy)*3.7,-.41,.41);
                let fold_key=.71*facing+.34*convex+.32*mark.stroke+.18*lift;
                let fold=smoothstep(-.23,-.04,fold_key)+smoothstep(.04,.23,fold_key)-1.;
                let ochre=mix(vec3f(.039,.043,.045),vec3f(.068,.052,.031),.5+facing);
                let pull=ochre*(.62*fold+.51*mark.stroke+.24*lift);
                let cut=mark.plant_lip*(.41+.59*run)*(1.-.58*distant);
                let stone=pull+vec3f(.107,.084,.059)*cut+.26*(paint-lit);
                deposit=mix(deposit,stone,dry_face);
            }
            let gain=dot(deposit,OIL_LUMA);
            let excess=max(0.,gain-mix(.069,.029,smoothstep(.32,.66,max(lit.r,lit.g))));
            let facets=lit+load*deposit*(1.-excess*excess/(max(.01,gain)*(.045+excess)));
            color=mix(color,facets,flank);
        }
        if mountain_lay>0. {
            // Keep the grouped values at a crest. Across a sustained
            // slope carry the continuous change in normal into the wash.
            let facing=-dot(lay_slope,LANDSCAPE_SUN.xy);
            let aspect=clamp(facing*1.67,-.49,.49);
            let shoulder_key=.58*facing/(.31+abs(facing))+.23*brush_flow.x;
            let turn=mix(.69*aspect+.29*rake+.105*brush_flow.x,shoulder_key,shared_pull)
                +(.21*plane+.17*slip)*(1.-.66*sweep_weight);
            let grouped=smoothstep(-.33,-.075,turn)+smoothstep(.052,.30,turn)-1.;
            let measured=planes.wide+.73*planes.change;
            let panel=mix(grouped,measured/(.24+abs(measured)),.84*planes.support);
            let tint=mix(vec3f(.053,.049,.042),vec3f(.057,.052,.043),farm_site.y);
            let wash_side=tint*((.54+.37*shared_pull)*panel+.36*stroke);
            // A dark wall keeps one broad value between groups. Push
            // paint along the shoulder without snapping each loaded
            // corner independently to full light or full shadow.
            let press=.76*mark.stroke+.44*lift;
            let hard_fold=smoothstep(-.27,-.05,press)+smoothstep(.043,.25,press)-1.;
            // Group adjacent heels with the same bend and loaded wash.
            // The long face changes value before the narrower blade does.
            let plane_load=press+.17*slip+.12*brush_flow.x;
            let loaded_plane=smoothstep(-.31,.34,plane_load)-.5;
            let fold=mix(mix(hard_fold,1.49*press,max(shared_pull,bevel_fade)),1.57*loaded_plane+.27*press,wall);
            let break_lay=smoothstep(-.13,.39,.61*brush_flow.x+.47*slip-.31*plane+.34*turn);
            let charge=(.18+.48*cluster+shared_pull*(.12+.38*break_lay)
                +wall*(.24-.15*break_lay-.09*cluster))*(1.-.52*distant);
            let key=dot(lit,OIL_LUMA);
            let room=1.-smoothstep(.56,.91,key);
            let shade=smoothstep(.085,.37,key);
            let side=fold*mix(shade,room,smoothstep(-.045,.045,fold));
            let tip=smoothstep(.055,.32+.21*wall,mark.plant_lip)
                *smoothstep(-.04-.19*shared_pull-.14*wall,.26,lift+.21*aspect+.16*shared_pull);
            let opening=mix(cluster*(.28+.72*smoothstep(-.14,.29,turn+.19*brush_flow.x)),
                break_lay*(.31+.69*cluster),shared_pull);
            let lip_load=room*tip*mix(opening,.19+.49*break_lay+.28*cluster,wall)*(1.-.78*distant)
                *(1.-.57*bevel_fade)*(1.-.62*steady);
            let body=mix(vec3f(.052,.051,.047),vec3f(.053,.063,.077),farm_site.y);
            // The shaded side picks up sky light over the width of the
            // loaded plane. The warm knife turns with the measured slope.
            let sunward=smoothstep(-.38,.29,shoulder_key);
            let blade=mix(vec3f(.084,.103,.135),vec3f(.146,.112,.076),sunward);
            let bounce=wall*(1.-shade)*(.18+.47*(loaded_plane+.5))*(1.-.65*sunward);
            let coat=mix(body,blade,.84*wall)*(.88*side+.36*press+bounce)
                +(.31-.16*shared_pull)*(paint-lit);
            let wash_light=wash_side*mix(shade,room,smoothstep(-.17,.16,turn));
            let strokes=charge*coat*(1.-.39*steady)+mix(vec3f(.101,.103,.108),blade,wall)*lip_load*(1.+.42*shared_pull);
            var deposit=wash_light+strokes;
            if alpine_lay>0. {
                // Keep the warm and cool pigments of the brush. Its fold,
                // sheen and tip share one luminance allowance, with more
                // room where the measured face changes direction.
                let value=dot(strokes,OIL_LUMA);
                // Retain more of the signed stroke where a steep face
                // turns through partial snow. Keep the same peak rolloff.
                let overlap=4.*farm_site.y*(1.-farm_site.y);
                let contact=overlap*steeper*(1.-smoothstep(80.,125.,mpp));
                let allowance=mix(shade,room,smoothstep(-.028,.028,value));
                let gain=.29+.39*turning+contact*(.08+.14*turning)*allowance;
                let dab=value*gain*inverseSqrt(1.+value*value/.011);
                let headroom=mix(shade,room,smoothstep(-.028,.028,relief_light));
                deposit+=vec3f(alpine_lay*(dab-value+headroom*relief_light));
                // Separate the two sides of a turning slope by incidence,
                // independently of the position of the painted brush lip.
                // Leave mapped permanent snow and ice on their own wash.
                let exposed=1.-smoothstep(0.,.12,cover.snow+ice_plane+cover.forest);
                let incidence_turn=aspect+.42*relief_light;
                let split=incidence_turn/(.22+abs(incidence_turn));
                let light_side=vec3f(.113,.098,.075)*max(0.,split)*room;
                let lee_side=vec3f(.097,.075,.039)*min(0.,split)*shade;
                deposit+=(light_side+lee_side)*(alpine_lay*contact*turning*exposed);
            }
            color=mix(color,lit+load*deposit,mountain_lay);
        }
        // A loaded tip can press through a dark wash. Limit only the
        // lost luminance on a shaded slope, keeping the pigment's hue
        // and leaving the bright lip and flat ground untouched.
        let base_light=dot(lit,OIL_LUMA);
        let loss=max(0.,base_light-dot(color,OIL_LUMA));
        let shaded=max(terrain*max(face,steeper),plant_paint.x*canopy)
            *(1.-smoothstep(.16,.38,base_light));
        color=mix(color,lit,shaded*loss/(.27*max(.045,base_light)+loss));
        // Keep the pale side of a green wash closer to the colour of
        // the understory. Leave deep shade and the mineral faces alone.
        let straw=smoothstep(.12,.34,min(color.r,color.g)-color.b)*smoothstep(.34,.61,color.g);
        color=mix(color,vec3f(dot(color,OIL_LUMA)),.24*foliage*straw);
        // Leave headroom for the subsequent paper and daylight passes.
        // Roll the brightest paint off together to retain the snow's hue.
        let snow_load=max(max(ice_plane,snow_cut),farm_site.y*ground_gain*smoothstep(59.,70.,abs(ll.y)));
        if snow_load>.001 {
            let peak=max(color.r,max(color.g,color.b));
            let high=max(0.,peak-.76);
            color*=1.-snow_load*high*high/((.15+high)*max(.76,peak));
        }
        painted=clamp(color,vec3f(0.),vec3f(1.));
    }
    // Reserve headroom for land_pigment's chroma gain on bright grass
    // slopes. Preserve luminance and leave yellow stubble in season.
    let grass_lay=near*terrain*(cover.grass+cover.shrub);
    if grass_lay>.001 {
        let green=smoothstep(.014,.125,painted.g-max(painted.r,painted.b));
        let bright=smoothstep(.37,.67,painted.g);
        let shoulder=smoothstep(.013,.094,min(grade,length(paint_grade)))
            *(1.-smoothstep(.02,.34,cover.damp+cover.forest+cover.crop));
        let light=smoothstep(-.06,.13,-dot(paint_grade,LANDSCAPE_SUN.xy));
        let roll=.34+shoulder*(.14+.16*light);
        painted=mix(painted,vec3f(dot(painted,OIL_LUMA)),roll*grass_lay*green*bright);
    }
    return painted;
}

struct HistoricSurfacePage {
    uv: vec2f,
    metres: vec2f,
    side: u32,
    first: u32,
    weight: f32,
    paris: bool,
}

fn historic_surface_page(ll:vec2f,mpp:f32) -> HistoricSurfacePage {
    let empty=HistoricSurfacePage(vec2f(0.),vec2f(0.),0u,0u,0.,false);
    if mpp>=115. || view.map_style.y<=.5 || view.selection.y>.5 {return empty;}
    let base=city_water[arrayLength(&city_water)-2u];
    for (var site=0u;site<city_water[base];site+=1u) {
        let header=base+1u+6u*site;
        let low=vec2f(bitcast<f32>(city_water[header]),bitcast<f32>(city_water[header+1u]));
        let high=vec2f(bitcast<f32>(city_water[header+2u]),bitcast<f32>(city_water[header+3u]));
        if any(ll<low) || any(ll>=high) {continue;}
        let span=high-low;
        let uv=vec2f(ll.x-low.x,high.y-ll.y)/span;
        let metres=span*111195.*vec2f(cos(radians((low.y+high.y)*.5)),1.);
        let border=min(uv,1.-uv)*metres;
        // LOD handoff to the existing overview. The short margin only
        // handles the rectangular limit of this source, not settlement edges.
        let weight=(1.-smoothstep(77.,115.,mpp))*smoothstep(0.,680.,min(border.x,border.y));
        return HistoricSurfacePage(uv,metres,city_water[header+4u],base+city_water[header+5u],weight,site==1u);
    }
    return empty;
}

struct HistoricUse {
    built: vec3f, // roofs, courtyards, work yards
    open: vec3f, // grass / open plots, woods, street footprint
    garden: f32, // garden use inferred from the recorded landscape
}

fn historic_surface_texel(at:u32) -> HistoricUse {
    let base=city_water[arrayLength(&city_water)-2u];
    let table=base+1u+6u*city_water[base];
    let local=at-table;
    let word=city_water[table+city_water[table+(local>>3u)]+(local&7u)];
    let shifts=vec3u(0u,5u,10u);
    return HistoricUse(vec3f((vec3u(word)>>shifts)&vec3u(31u))/31.,
        vec3f((vec3u(word)>>(shifts+15u))&vec3u(31u))/31.,f32(word>>30u)/3.);
}

fn interpolate_use(a:HistoricUse,b:HistoricUse,t:f32) -> HistoricUse {
    return HistoricUse(mix(a.built,b.built,t),mix(a.open,b.open,t),mix(a.garden,b.garden,t));
}

fn historic_surface_level(page:HistoricSurfacePage,level:u32) -> HistoricUse {
    let width=page.side>>level;
    let first=page.first+4u*(page.side*page.side-width*width)/3u;
    let point=clamp(page.uv*f32(width)-.5,vec2f(0.),vec2f(f32(width-1u)));
    let low=vec2u(point);
    let high=min(low+1u,vec2u(width-1u));
    let a=interpolate_use(historic_surface_texel(first+low.y*width+low.x),
        historic_surface_texel(first+low.y*width+high.x),fract(point.x));
    let b=interpolate_use(historic_surface_texel(first+high.y*width+low.x),
        historic_surface_texel(first+high.y*width+high.x),fract(point.x));
    return interpolate_use(a,b,fract(point.y));
}

fn historic_surface_use(page:HistoricSurfacePage,mpp:f32) -> HistoricUse {
    let spacing=min(page.metres.x,page.metres.y)/f32(page.side);
    let mip=clamp(log2(mpp/spacing),0.,log2(f32(page.side)));
    let level=u32(mip);
    let land=historic_surface_level(page,level);
    if fract(mip)<=.001 {return land;}
    return interpolate_use(land,historic_surface_level(page,level+1u),fract(mip));
}

fn historic_street_weight(mpp:f32,paris:bool) -> f32 {
    return select(smoothstep(9.,18.,mpp),smoothstep(5.,13.,mpp),paris);
}

fn paris_core_weight(ll: vec2f) -> f32 {
    // Extent of the detailed PTM street and block survey (STREETS_GROUP).
    let border = min(ll-vec2f(2.251,48.815),vec2f(2.417,48.903)-ll);
    return smoothstep(0.,.0025,min(border.x,border.y));
}

fn landscape_relief(base:vec3f,ll:vec2f,world:vec3f,water:f32,mpp:f32,survey_streets:bool,
                    shelf:f32,missing_bank:f32,dry_bank:vec4f) -> vec3f {
    farm_site=vec2f(0.);
    let page=historic_surface_page(ll,mpp);
    // Keep a single call site for the full terrain shader. Empty pages
    // have no texels, so they must not enter the survey sampling code.
    let surveyed=page.weight>.001 && water<.65 && !all(base==vec3f(1.,0.,1.));
    var land:HistoricUse;
    var park=vec4f(0.);
    if surveyed {
        land=historic_surface_use(page,mpp);
        park=park_layout(ll,mpp);
    }
    let support=select(0.,page.weight*(1.-smoothstep(.04,.65,water)),surveyed);
    // The surveyed park plan takes its area first. All other paints receive
    // disjoint shares of the dry ground; unclassified area keeps the QPK.
    let share=support*(1.-park.a)/max(1.,dot(land.built+land.open,vec3f(1.)));
    let built=land.built*share;
    let open=land.open*share;
    let surveyed_street=select(0.,open.z*historic_street_weight(mpp,page.paris),survey_streets);
    var legacy_street=0.;
    var street_ground=0.;
    if surveyed_street>.001 {
        let fallback=road_raster_fraction(ll);
        legacy_street=surveyed_street*fallback;
        // A mineral bed belongs only to streets inside the adjoining
        // built fabric. Rural centrelines must leave no painted footprint.
        let fabric=historic_surface_use(page,max(32.,mpp));
        street_ground=surveyed_street*(1.-fallback)*smoothstep(.17,.48,fabric.built.x+fabric.built.y);
    }
    let street=legacy_street+street_ground;
    let unassigned=max(0.,1.-dot(built+vec3f(open.xy,street),vec3f(1.))-park.a*support);
    let garden=min(unassigned,land.garden*share);
    let natural=unassigned-garden;
    // Zero outside the survey, including empty pages where support is zero.
    survey_share=1.-natural;
    var color=vec3f(0.);
    var reflected=vec3f(0.);
    let fringe=select(0.,1.-paris_core_weight(ll),surveyed && page.paris);
    if natural>.001 {
        // A resident mixed pixel has an independent dry pigment. Below
        // 820 m/px bank_relief already passed it here with zero water and
        // will apply the dry fraction itself. Missing pages supply no bank.
        let mixed_bank=water>0. && dry_bank.a>0.;
        // A trace of filtered QPK water can survive the regional handoff
        // without a separate dry sample. Fade only the seasonal wash.
        var winter_share=select(0.,1.,water==0. || mixed_bank);
        if water>0. && water<.05 && !mixed_bank && !surveyed && shelf==0. && missing_bank==0.
            && mpp>1250. && mpp<5200. && view.settings.y<.5 && view.map_style.y>.5 {
            let trace_limit=max(.000001,.05*smoothstep(1250.,2600.,mpp));
            winter_share=1.-smoothstep(0.,trace_limit,water);
        }
        let winter_land=mpp>390. && mpp<5200. && abs(ll.y)>20. && view.map_style.z>=3.
            && winter_share>0. && shelf<=.001 && missing_bank<=.001 && view.settings.y<.5
            && view.road_layer.x==0u && view.chart_origin.w<=.5 && !all(base==vec3f(1.,0.,1.));
        var winter=0.;
        var surface=natural_relief(base,ll,world,water,mpp,fringe,shelf,missing_bank,winter_land,&winter);
        if winter_land {
            if mpp>=1250. {
                let limits=snow_limits(ll.y,climate_at(ll).x);
                if limits.x-limits.y>.001 {
                    let sample_height=winter_height(ll,min(7u,u32(view.map_style.z)),vec2f(0.));
                    if sample_height.y>.001 {
                        winter=sample_height.y*winter_extension(limits,sample_height.x/sample_height.y,0.,0.);
                    }
                }
            }
            if winter>.001 {
                // Retain the QPK hillshade and dark canopy values even
                // when the parent no longer has a forest survey.
                let ground=select(base,dry_bank.rgb,mixed_bank);
                let light=dot(ground,OIL_LUMA);
                let snow=vec3f(.81,.85,.87)*clamp(.52+.84*light,.55,1.06);
                let dry=(1.-dry_glacier_pigment(ground))*(1.-smoothstep(.63,.83,light));
                let reach=smoothstep(390.,810.,mpp)*(1.-smoothstep(2100.,5200.,mpp));
                let wash=.64*winter*dry*reach;
                if mixed_bank {
                    let share=(1.-water)*(1.-smoothstep(.48,.65,water));
                    surface+=(snow-ground)*(wash*share);
                } else {
                    surface=mix(surface,snow,wash*winter_share);
                }
            }
        }
        color=surface*natural;
        if surveyed && water<=.001 && view.settings.y<.5 && view.road_layer.x==0u && view.chart_origin.w<=.5 {
            // Only a source sample with room for natural ground can
            // reflect it into the yard. Count all surveyed streets, even
            // when a different pass draws them. Page fade is not a gap.
            let ground_room=1.-dot(land.built+land.open,vec3f(1.))-land.garden;
            let contact=smoothstep(.002,.39,ground_room)*(1.-park.a);
            // Reuse the seasonal floor, including the resolved brush or
            // scan. Snow already on that floor returns more diffuse light.
            let bounce=clamp(surface-vec3f(.50,.49,.43),vec3f(-.13),vec3f(.30));
            reflected=bounce*contact*(.26+.36*farm_site.y);
        }
    }
    if !surveyed {return color;}
    if park.a>.001 {color+=park_pigment(park,world,mpp)*support;}
    farm_site.x*=natural;
    if garden>.001 {color+=fields_1900(GRASS_GROUND,ll,world,mpp,0.,1.)*garden;}
    var meadow=vec3f(0.);
    if built.x+built.y>.001 || open.x>.001 {
        meadow=vec3f(.490,.522,.361)*(1.+material_grain(world,mpp,GRASS,23.,6.)*.36);
    }
    if built.x+built.y>.001 {
        let court=select(vec3f(.554,.523,.468),vec3f(.625,.610,.568),page.paris)
            *(1.+material_grain(world,mpp,SETTS,21.,10.)*.36);
        // Mesh roofs take over at street scale. Their footprint remains
        // urban ground even when the detailed roof is drawn in the model pass.
        let roof_detail=select(smoothstep(3.6,9.,mpp),smoothstep(5.,19.,mpp),page.paris);
        let roof=mix(court,city_roof(page.paris),roof_detail);
        // Outside mapped built blocks the street-scale model already
        // supplies the opaque roof. Do not enlarge it with a light patch
        // from the filtered ground texel.
        let surveyed_court=smoothstep(.06,.36,land.built.y);
        let near_roof=mix(1.,mix(surveyed_court,1.,smoothstep(4.,15.,mpp)),fringe);
        color+=mix(meadow,roof,near_roof)*built.x+(court+reflected)*built.y;
    }
    if built.z>.001 {
        let ballast=select(vec3f(.507,.475,.423),vec3f(.533,.521,.481),page.paris);
        let yard=ballast*(1.+material_grain(world,mpp,GRAVEL,34.,12.)*.5);
        color+=(yard+.76*reflected)*built.z;
    }
    if open.x>.001 {
        let season=local_season(ll.y);
        let growing=1.-smoothstep(.34,1.16,abs(season-.73));
        let stubble=mix(vec3f(.549,.512,.324),vec3f(.373,.545,.264),growing);
        color+=(mix(meadow,stubble,.63)+reflected)*open.x;
    }
    if open.y>.001 {
        let foliage=woodland_ground(world,ll.y,mpp,land.open.y);
        color+=foliage*vec3f(.86,.95,.86)*open.y;
    }
    if street>.001 {
        let mineral=select(vec3f(.554,.523,.468),vec3f(.625,.610,.568),page.paris);
        let legacy=mix(city_road(page.paris,.2),vec3f(.682,.661,.615),smoothstep(6.,18.,mpp));
        color+=(mineral*street_ground+legacy*legacy_street)*(1.+material_grain(world,mpp,SETTS,9.,7.)*.39);
    }
    return color;
}

const LANDSCAPE_INSTANCES: u32 = 65536u;
const LANDSCAPE_VISIBLE: u32 = 1728u;
const LANDSCAPE_INSTANCE_FADE_SECONDS: f32 = 0.18;

struct LandscapeInstance {
    cell_x: u32,
    cell_y: u32,
    style: u32,    // longitude count, mesh kind, field-edge bearing, cover weight
    terrain: u32,  // signed metres and two quantized surface gradients
    appeared: f32, // elapsed real seconds when the site was first built
};

struct LandscapeDraw {
    indices: u32,
    count: atomic<u32>,
    first_index: u32,
    base_vertex: i32,
    first_instance: u32,
};

@group(1) @binding(5) var<storage, read> landscape_chunks: array<vec4u>;
@group(1) @binding(6) var<storage, read_write> landscape_instances: array<LandscapeInstance>;
@group(1) @binding(7) var<storage, read_write> landscape_draws: array<LandscapeDraw, 5>;
@group(1) @binding(8) var<storage, read_write> landscape_cache: array<LandscapeInstance>;

fn landscape_seed(cell: vec2u) -> u32 {
    return cell.x * 116831u + cell.y * 24571u;
}

fn landscape_coordinates(cell: vec2u, columns: u32) -> vec2f {
    let seed = landscape_seed(cell);
    let jitter = .32 + .36 * vec2f(landscape_random(seed),landscape_random(seed+5221u));
    return (vec2f(cell)+jitter) / vec2f(f32(columns),98304.) * vec2f(360.,-180.) + vec2f(-180.,90.);
}

fn landscape_world(ll: vec2f) -> vec3f {
    let angle = radians(ll);
    let latitude = cos(angle.y);
    return vec3f(sin(angle.x)*latitude,sin(angle.y),cos(angle.x)*latitude);
}

fn landscape_pixels(world: vec3f) -> vec2f {
    let xy = vec2f(dot(world,view.chart_east.xyz),dot(world,view.chart_north.xyz));
    let z = dot(world,view.chart_forward.xyz);
    let radius = length(xy);
    let arc = atan2(radius,z);
    let scale = mix(1.,select(1.,arc/max(radius,.00000001),radius>.00000001),view.viewport.w);
    return view.chart_origin.xy + xy*scale/view.viewport.z*vec2f(1.,-view.chart_origin.z);
}

fn landscape_model_weight(footprint: f32) -> f32 {
    return 1.-smoothstep(12.,23.5,footprint);
}

fn landscape_local_index(id: vec3u, chunk: vec4u) -> u32 {
    return ((chunk.w & 0x7fffffffu) >> 6u)*256u + id.y*16u + id.x;
}

fn farm_ground(cover: LandCover) -> f32 {
    // Sparse settled patches inside cultivated country can support an
    // inferred farmyard. Unclassified land and continuous towns cannot.
    return smoothstep(.34,.52,cover.crop)*smoothstep(.065,.14,cover.urban)
        *(1.-smoothstep(.25,.37,cover.urban))*(1.-smoothstep(.13,.26,cover.forest));
}

struct LandscapeHabitat {
    wood: vec2f,
    unassigned: f32,
}

fn landscape_habitat(cover: LandCover, historic: HistoricSurfacePage) -> LandscapeHabitat {
    let wood = vec2f(cover.forest,cover.shrub);
    if historic.weight <= .001 { return LandscapeHabitat(wood,1.); }
    let land = historic_surface_use(historic,0.);
    let assigned = min(1.,dot(land.built+land.open,vec3f(1.))+land.garden);
    let unassigned = 1.-assigned*historic.weight;
    return LandscapeHabitat(wood*unassigned+vec2f(land.open.y*historic.weight,0.),unassigned);
}

fn verge_habitat(cover: LandCover, road: FieldRoad) -> f32 {
    let farmland = smoothstep(.39,.72,cover.crop+cover.grass)*smoothstep(.11,.29,cover.crop);
    let boundary = smoothstep(3.,10.,road.clearance)*(1.-smoothstep(12.,25.,road.clearance));
    return farmland*boundary*(1.-smoothstep(.08,.27,cover.urban))
        *(1.-smoothstep(.13,.39,cover.forest));
}

@compute @workgroup_size(8,8,1)
fn landscape_build(@builtin(global_invocation_id) id: vec3u) {
    let chunk = landscape_chunks[LANDSCAPE_VISIBLE+id.z];
    let cache_index = landscape_local_index(id,chunk);
    let cell = chunk.xy+id.xy;
    let columns = chunk.z;
    let ll = landscape_coordinates(cell,columns);
    let page = landscape_page(ll,7u,false);
    let keep_sites = (chunk.w & 0x80000000u) != 0u;
    if page.fade <= 0. {
        if !keep_sites {landscape_cache[cache_index].style = 0u;}
        return;
    }
    let previous = landscape_cache[cache_index];
    landscape_cache[cache_index].style = 0u;
    if landscape_coverage(page) >= .20 { return; }
    let height = landscape_elevation(page,vec2f(0.));
    let slope = landscape_slope(page,ll.y,.83,7u);
    let cover = rural_cover(landscape_material(page,1.,1.,false),length(slope),height,1.);
    let historic = historic_surface_page(ll,0.);
    let habitat = landscape_habitat(cover,historic);
    let closure = woodland_structure(landscape_world(ll));
    let wood = habitat.wood*vec2f(mix(.80,1.03,closure),mix(.31,.45,closure));
    let share = rock_share(cover,length(slope),height);
    let rock = (share.x+(cover.grass+cover.shrub)*share.y)*.78*habitat.unassigned;
    let seed = landscape_seed(cell);
    let choice = landscape_random(seed+1951u);
    let density = wood.x+wood.y+rock;
    var verge = 0.;
    var road = FieldRoad(26.,0.,0.,vec2f(0.));
    if choice>=density && cover.crop>.11 && cover.urban<.27 && length(slope)<.19 {
        road = field_road(ll,26.);
        verge = verge_habitat(cover,road)*habitat.unassigned;
    }
    let planted = verge*(.35+closure*.65) > .24;
    let farm = choice>=density && landscape_random(seed+3739u)<farm_ground(cover)*.22*habitat.unassigned
        && !planted && length(slope)<.17 && cover.regional>.5 && abs(ll.y)<65.;
    if choice >= density && !farm && !planted { return; }

    // Adjacent cells share a habitat. The stable site seed keeps some mixing
    // where both crown forms are plausible.
    let conifers = clamp(landscape_conifers(ll.y,height)+(closure-.5)*.36,0.,1.);
    let tree = select(0u,1u,landscape_random(seed+691u)<conifers);
    let species = select(select(2u,3u,choice<wood.x+wood.y),tree,choice<wood.x);
    let kind = select(select(species,3u,planted),4u,farm);
    var hedgerow = 0u;
    if planted {
        hedgerow = u32(round(fract(atan2(road.along.y,road.along.x)/PI)*7.))%7u+1u;
    } else if kind < 4u && kind != 2u && cover.regional > .5 && cover.crop > .22 && cover.forest < .65 {
        // Align planting at field margins with the reconstructed cover edge.
        let west = reconstructed_forest(page,vec2f(-.7,0.));
        let east = reconstructed_forest(page,vec2f(.7,0.));
        let south = reconstructed_forest(page,vec2f(0.,.7));
        let north = reconstructed_forest(page,vec2f(0.,-.7));
        let gradient = vec2f(east-west,north-south);
        if length(gradient) > .14 {
            let turns = atan2(gradient.x,-gradient.y)/PI;
            hedgerow = u32(round(fract(turns)*7.))%7u+1u;
        }
    }

    let packed_slope = vec2u(round(clamp(slope,-vec2f(1.),vec2f(1.))*127.+128.));
    let packed_height = u32(clamp(round(height)+32768.,0.,65535.));
    let packed_terrain = packed_height | (packed_slope.x<<16u) | (packed_slope.y<<24u);
    let shrub = max(habitat.wood.y,verge*select(0.,.80,planted));
    let local_cover = select(select(select(habitat.wood.x,shrub,kind==3u),rock,kind==2u),1.,farm);
    let strength = u32(round(clamp(local_cover,0.,1.)*127.));
    let packed_style = columns | (kind<<18u) | (hedgerow<<21u) | (strength<<24u);
    // Another page can rebuild this chunk without changing its existing sites.
    let appeared = select(view.chart_east.w,previous.appeared,keep_sites && previous.style != 0u);
    landscape_cache[cache_index] = LandscapeInstance(cell.x,cell.y,packed_style,packed_terrain,appeared);
}

@compute @workgroup_size(8,8,1)
fn landscape_collect(@builtin(global_invocation_id) id: vec3u) {
    let chunk = landscape_chunks[id.z];
    let item = landscape_cache[landscape_local_index(id,chunk)];
    if item.style == 0u { return; }
    let kind = (item.style>>18u)&7u;
    let instance = atomicAdd(&landscape_draws[kind].count,1u);
    if instance < LANDSCAPE_INSTANCES {
        landscape_instances[kind*LANDSCAPE_INSTANCES+instance] = item;
    }
}

@compute @workgroup_size(5)
fn landscape_limit_draws(@builtin(local_invocation_index) kind: u32) {
    atomicMin(&landscape_draws[kind].count,LANDSCAPE_INSTANCES);
}

struct LandscapeVertex {
    @builtin(position) clip: vec4f,
    @location(0) site: vec3f,
    @location(1) color: vec4f,
    @location(2) edge: f32,
    @location(3) @interpolate(flat) kind: u32,
    @location(4) @interpolate(flat) lod: f32,
    @location(5) @interpolate(flat) tree: u32,
    @location(6) ground_offset: f32,
    @location(7) @interpolate(flat) grade: f32,
};

@vertex
fn landscape_vertex(
    @location(0) offset: vec3f, @location(1) normal: vec3f, @location(2) tone: f32, @location(3) edge: f32,
    @location(4) crown: f32, @location(5) item: vec4u, @location(6) appeared: f32,
) -> LandscapeVertex {
    let columns = item.z & 262143u;
    let kind = (item.z>>18u)&7u;
    let hedgerow = (item.z>>21u)&7u;
    let density = f32((item.z>>24u)&127u)/127.;
    let mpp = view.viewport.z*EARTH;
    let tree = crown > 0.;
    let understory = crown == -1.;
    let grove = crown <= -2.;
    let trunk = tone < 0.;
    let stand = kind == 0u || kind == 1u || kind == 3u;
    let stand_mix = smoothstep(5.5,15.5,mpp);
    let core = smoothstep(.35,.86,density);
    let undergrowth = mix(core*.26,.28,stand_mix)*smoothstep(2.7,7.5,mpp);
    let structure = select(stand_mix*mix(.29,.48,core),undergrowth,understory);
    let arrival = smoothstep(0.,LANDSCAPE_INSTANCE_FADE_SECONDS,view.chart_east.w-appeared);
    let trunk_visibility = select(1.,1.-smoothstep(2.8,6.0,mpp),trunk);
    let farm = kind==4u;
    let farm_visibility = select(1.,1.-smoothstep(5.,10.,mpp),farm);
    let representation = select(1.,select(structure,1.-stand_mix,tree),stand)*arrival*trunk_visibility*farm_visibility;
    if representation <= .012 {
        return LandscapeVertex(vec4f(2.,2.,0.,1.),vec3f(0.),vec4f(0.),0.,kind,0.,0u,0.,0.);
    }
    let ll = landscape_coordinates(item.xy,columns);
    let height = f32(item.w&65535u)-32768.;
    let grade = (vec2f(f32((item.w>>16u)&255u),f32(item.w>>24u))-128.)/127.;
    let seed = landscape_seed(item.xy);
    let index = u32(max(crown-1.,0.));
    let grove_index = select(u32(max(-crown-2.,0.)),index/4u,tree);
    let variation = seed+u32(abs(crown))*8461u;
    let site_shape = landscape_random(seed+6371u);
    let site_hue = landscape_random(seed+8733u);
    let hue = landscape_random(variation+8733u);
    let shape = landscape_random(variation+6371u);
    let group_seed = seed+grove_index*2917u;
    let closure = landscape_random(group_seed+2183u);
    if (grove || tree) && closure>mix(.67,.98,core) && grove_index!=3u {
        return LandscapeVertex(vec4f(2.,2.,0.,1.),vec3f(0.),vec4f(0.),0.,kind,0.,0u,0.,0.);
    }
    var bearing = landscape_random(seed+3191u)*(2.*PI);
    var radius = mix(91.,154.,site_shape)*mix(.84,1.16,density);
    var form = vec3f(radius,radius*mix(.77,1.11,site_hue),mix(11.,24.,site_shape));
    var tree_center = vec2f(0.);
    var ground_grade = grade*.93;
    let tropical = (1.-smoothstep(14.,29.,abs(ll.y)))*(1.-smoothstep(600.,1700.,height));
    if kind == 1u {
        form *= vec3f(.85,.85,1.03);
    } else if kind == 2u {
        radius = mix(55.,164.,shape)*mix(.74,1.18,clamp(length(grade),0.,1.));
        form = vec3f(radius,radius*mix(.25,.60,hue),mix(12.,44.,shape));
        bearing = atan2(grade.y,grade.x)+PI*.5+(hue-.5)*.7;
        ground_grade = grade;
    } else if kind == 3u {
        form *= vec3f(.66,.73,.28);
    } else if farm {
        form = vec3f(mix(11.,18.,shape),mix(10.,15.,shape),mix(4.7,7.8,hue));
        bearing = select(bearing,atan2(grade.y,grade.x)+PI*.5,length(grade)>.012);
    }
    if hedgerow != 0u {
        bearing = f32(hedgerow-1u)*PI/7.;
        form *= vec3f(select(vec2f(.83,.24),vec2f(.32,.095),kind==3u),1.);
    }
    if grove || tree {
        let anchors = array<vec2f,7>(vec2f(-.70,.14),vec2f(-.35,-.56),vec2f(-.37,.58),
            vec2f(.08,.17),vec2f(.50,-.48),vec2f(.66,.16),vec2f(.37,.62));
        let drift = vec2f(landscape_random(group_seed+613u),landscape_random(group_seed+1009u))-.5;
        tree_center = (anchors[grove_index]*(.64+.45*closure)+drift*.49)*form.xy;
        if grove {
            form *= vec3f(mix(.55,1.14,closure),mix(.59,1.25,shape),mix(.63,1.18,closure));
        }
    }
    if tree {
        let azimuth = (f32(index%4u)+landscape_random(group_seed+691u))*(PI*.5);
        let spread = mix(9.,31.,landscape_random(variation+399u))*form.x/124.;
        tree_center += vec2f(cos(azimuth),sin(azimuth)*select(1.,.42,hedgerow!=0u))*spread;
        let r = mix(3.8,14.4,shape)*mix(.75,1.16,closure);
        form = vec3f(r,r*mix(.68,1.16,hue),mix(7.5,27.,shape)*(1.+tropical*.17));
        if kind == 1u { form *= vec3f(.78,.78,1.17); }
        if kind == 3u { form *= vec3f(.52,.52,.29); }
    }
    let c = cos(bearing);
    let s = sin(bearing);
    let rotate = mat2x2f(c,s,-s,c);
    let apparent = min(form.x,form.y)*2./mpp;
    // Give subpixel crowns raster coverage while preserving their projected area.
    let filter_width = select(1.,max(1.,1.4/apparent),tree);
    let xy = rotate*(offset.xy*form.xy*filter_width+tree_center);
    let altitude = offset.z*form.z;
    let ground = dot(xy,ground_grade);
    let site = ll+degrees(xy/(EARTH*vec2f(max(.012,cos(radians(ll.y))),1.)));
    var pixels = landscape_pixels(landscape_world(site));
    let pitch = sqrt(max(0.,1.-view.chart_origin.z*view.chart_origin.z));
    let footprint = mpp*max(1.,sqrt(view.viewport.x*view.viewport.y/2073600.));
    let lod = landscape_model_weight(footprint);
    let visibility = representation*select(smoothstep(2.,4.5,apparent),1./(filter_width*filter_width),tree);
    let ground_offset=altitude*pitch/mpp;
    pixels.y -= ground_offset;
    let z = height+ground+altitude;
    let depth = clamp(.56-(z+(pixels.y-view.viewport.y*.5)*mpp*pitch)/440000.,.002,.998);
    let clip = vec4f(pixels/view.viewport.xy*vec2f(2.,-2.)+vec2f(-1.,1.),depth,1.);
    let bases = array<vec3f,5>(woodland_palette(0.),woodland_palette(1.),
        ROCK_GROUND,SHRUB_GROUND-vec3f(.065,.047,.037),vec3f(0.));
    let foliage = bases[kind]+vec3f(-.017,.008,-.010)*tropical*select(1.,0.,kind==2u);
    let pigment = vec3f(.086,.092,.061)*(hue-.5);
    let flat = rotate*(normal.xy/form.xy);
    let vertical = normal.z/form.z;
    let facing = normalize(vec3f(flat-ground_grade*vertical,vertical));
    let sunlight = max(0.,dot(facing,LANDSCAPE_SUN));
    let light = select(.85+.30*sunlight,.88+.26*sunlight,kind==2u);
    let canopy_light = select(vec3f(0.),vec3f(.012,.018,.009),tree);
    let bark = vec3f(.184,.154,.111)+vec3f(.047)*(hue-.5);
    var color = clamp(select((foliage+pigment+canopy_light)*mix(1.,tone,.70),bark,trunk)*light,
        vec3f(0.),vec3f(1.));
    if stand && !trunk && view.settings.y<.5 {
        // At this scale a grove stands for many crowns. Its flattened
        // ground footprint would otherwise light the whole top uniformly.
        // Keep its actual aspect, adding the rounded local crown normal.
        let cap=dot(rotate*normal.xy,LANDSCAPE_SUN.xy)+normal.z*LANDSCAPE_SUN.z;
        let face=mix(sunlight,cap,select(.42,.72,grove));
        let oil=clamp(1.-view.settings.w,0.,1.);
        let high=mix(clamp(face,0.,1.),smoothstep(.26,.86,face),oil);
        let lower=select(1.,.28,understory);
        let warm=vec3f(.154,.124,.032)*high*lower;
        let shade=vec3f(.062,.067,.028)*(1.-high*lower);
        let seasonal=(1.-tropical)*select(1.,.23,kind==1u);
        let autumn=1.-smoothstep(.12,.95,abs(local_season(ll.y)-2.));
        let leaf=vec3f(.083,-.032,-.047)*(autumn*seasonal);
        color=clamp(color+warm-shade+leaf-vec3f(.012,.007,.039),vec3f(0.),vec3f(1.));
    }
    if farm {
        let slate = field_region(ll,vec2f(-5.,54.),vec2f(13.,7.));
        let roof = mix(vec3f(.438,.334,.270),vec3f(.310,.342,.345),slate)+pigment;
        color = select(vec3f(.593,.542,.443)+pigment,roof,tone>.9)*light;
    }
    let flags = select(0u,1u,tree) | select(0u,2u,kind==3u && hedgerow!=0u);
    return LandscapeVertex(clip,vec3f(site,z),vec4f(color,visibility),edge,kind,lod,flags,ground_offset,length(grade));
}

fn landscape_object_mask(page: LandscapePage, historic: HistoricSurfacePage, input: LandscapeVertex,
        sample: u32, road: FieldRoad) -> f32 {
    var land = 1.;
    if water_weight(sample)<.999 {
        land = 1.-smoothstep(.10,.44,water_coverage(sample,landscape_coverage(page)));
    }
    let height = landscape_elevation(page,vec2f(0.));
    let clearance = input.site.z-height;
    let cover = rural_cover(landscape_material(page,1.,1.,false),input.grade,height,1.);
    let habitat = landscape_habitat(cover,historic);
    if input.kind==4u {
        return land*habitat.unassigned*farm_ground(cover)*smoothstep(-4.,0.,clearance);
    }
    var vegetation = select(habitat.wood.x,habitat.wood.y,input.kind==3u);
    if (input.tree&2u)!=0u {
        vegetation = max(vegetation,verge_habitat(cover,road)*habitat.unassigned*.68);
    }
    let exposed = (cover.bare+cover.shrub+cover.grass)*habitat.unassigned;
    return land*smoothstep(-4.,0.,clearance)*select(vegetation,exposed,input.kind==2u);
}

@fragment
fn landscape_fragment(input: LandscapeVertex) -> @location(0) vec4f {
    let rim = fwidth(input.edge)*select(.59,.68,input.kind==2u);
    // A subpixel crown spans several short triangles. Keep the rim filter
    // inside those triangles; the vertex shader already filters projected area.
    let edge = smoothstep(0.,max(select(rim,min(rim,.55),(input.tree&1u)!=0u),.001),input.edge);
    if input.color.a*input.lod <= .012 { discard; }
    let ground_pixel=input.clip.xy+vec2f(0.,input.ground_offset);
    var sample=screen_water(ground_pixel);
    if any(ground_pixel<vec2f(0.)) || any(ground_pixel>=view.viewport.xy) {
        sample=water_area(input.site.xy);
    }
    if (sample&3u)>1u && water_weight(sample)>=.999 { discard; }
    let mpp = view.viewport.z*EARTH;
    let page = landscape_page(input.site.xy,7u,true);
    let fine = natural_lod_weight(7u)*page.fade;
    if fine <= .001 { discard; }
    let historic = historic_surface_page(input.site.xy,0.);
    let road = field_road(input.site.xy,select(12.,26.,(input.tree&2u)!=0u));
    let verge = smoothstep(.5,3.5,road.clearance);
    let strength = fine*input.lod*landscape_object_mask(page,historic,input,sample,road)*verge;
    if strength <= .001 { discard; }
    let modern = 1.-landscape_survey_mask(input.site.xy,mpp);
    var occupancy=park_coverage(input.site.xy,mpp).a;
    if historic.weight>.001 {
        let planned=park_layout(input.site.xy,mpp).a;
        occupancy=mix(occupancy,planned,historic.weight);
    }
    let opacity = input.color.a*edge*modern*strength*(1.-occupancy);
    if opacity <= .012 { discard; }
    return vec4f(input.color.rgb,opacity);
}
