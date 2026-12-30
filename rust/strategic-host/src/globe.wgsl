struct View {
    east: vec4f,
    north: vec4f,
    forward: vec4f, // xyz camera, w lunar phase in radians
    viewport: vec4f, // dimensions, radians / pixel, regional chart flag
    chart_east: vec4f, // axis and elapsed real seconds
    chart_north: vec4f,
    chart_forward: vec4f,
    chart_origin: vec4f,
    settings: vec4f, // seasonal day, mode, politics available, theme
    selection: vec4f, // polity number, land changes, administrative index, France index
    map_style: vec4f, // terrain catalogue zoom (y), selected terrain zoom (z), military grid step (w)
    edits: array<LandEdit, 12>,
    natural_lod: array<vec4f, 2>, // opacity indexed by Z, or -1 for per-page blending
    close_sample: vec3f, // detail weight, streamed, historical survey
    water_clock: u32,
    road_layer: vec4u, // isolation, lobby, previous flag mpp bits, unprinted political ground
    military_selected: MilitaryMark,
    military_hover: MilitaryMark,
    military_legacy: vec4f, // stored Lambert-93 parent, in grid indices
    military_chart: vec4f, // longitude width, Earth radius, latitude limit, last band
    administration: vec4u, // fixed theme, historical selection owner, fixed selection, first land-piece row
    military_edge_v2: vec4u, // x = isolated EdgeV2 geometry; unused lanes stay zero
    sky: vec4f, // world sun direction, cloud rotation in radians
    weather_drift: vec4f, // local cloud drift, belt shear
    weather_cells: vec4f, // whole 100-cell blocks, continuous calendar month
    scene_flags: vec4u, // x: close geographic housing under the current sky
};
struct MilitaryMark {
    cell: vec4f, // easting index, northing index, step metres, active
    band: vec4u, // longitude band, legacy flag
};
struct LandEdit { area: vec4f, state: vec4f };
struct Tile {
    extent: vec4f,
    core: vec4f,
    region: vec4f,
    options: vec4f, // opacity, material facts, city facts, is world
    edges: vec4f,
    edge_ready: vec4f,
    administration: vec4u, // political pixel encoding
};
@group(0) @binding(0) var<uniform> view: View;
@group(0) @binding(1) var linear: sampler;
@group(0) @binding(2) var world_sampler: sampler;
@group(0) @binding(3) var<storage,read> palette: array<vec4u>;
@group(0) @binding(4) var layouts: texture_2d_array<f32>;
@group(0) @binding(5) var flags: texture_2d<f32>;
@group(0) @binding(6) var flag_poses: texture_2d<f32>;
@group(0) @binding(7) var galactic_chart: texture_2d<f32>;
@group(0) @binding(8) var ocean_material: texture_2d<f32>;
@group(0) @binding(10) var terrain_world: texture_2d_array<f32>;
@group(0) @binding(11) var terrain_detail: texture_2d_array<f32>;
@group(0) @binding(12) var terrain_index: texture_2d<u32>;
@group(3) @binding(0) var terrain_pbr: texture_2d_array<f32>;
@group(3) @binding(1) var land_repeat: sampler;
@group(3) @binding(2) var landscape_data: texture_2d_array<f32>;
@group(3) @binding(3) var<storage,read> water_geometry: array<u32>;
@group(3) @binding(4) var<storage,read> water_pixels: array<u32>;
@group(3) @binding(5) var<storage,read_write> water_output: array<u32>;
@group(3) @binding(6) var surface_art: texture_2d_array<f32>;
@group(3) @binding(7) var<storage,read> city_water: array<u32>;
@group(3) @binding(8) var regional_cover: texture_2d_array<f32>;
@group(2) @binding(0) var close_surface: texture_2d<f32>;
@group(2) @binding(1) var<uniform> close_extent: vec4f;
@group(1) @binding(0) var<uniform> tile: Tile;
@group(1) @binding(1) var terrain_data: texture_2d<f32>;
@group(1) @binding(2) var material_data: texture_2d<f32>;
@group(1) @binding(3) var city_data: texture_2d<f32>;
@group(1) @binding(4) var owners: texture_2d<u32>;

const PI: f32 = 3.14159265358979;
const EARTH: f32 = 6371008.8;
const LAND_DETAIL_MPP: f32 = 1180.;
const LAND_MATERIAL_MPP: f32 = 3650.;
const CITY_INK_MPP: f32 = 180.;
struct MapTriangle {
    @builtin(position) pos: vec4f,
    @location(0) @interpolate(flat) replacement: u32,
}
// The second stencil pass omits surveyed streets, with the same map shader.
@vertex fn map_triangle(@builtin(vertex_index) i:u32, @builtin(instance_index) instance:u32) -> MapTriangle {
    return MapTriangle(triangle_position(i),instance);
}
@vertex fn triangle(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    return triangle_position(i);
}
fn triangle_position(i:u32) -> vec4f {
    let p = array<vec2f,3>(vec2f(-1.,-1.),vec2f(3.,-1.),vec2f(-1.,3.));
    return vec4f(p[i],0.,1.);
}
fn hash(p: vec2f) -> f32 {
    let q=fract(vec3f(p.xyx)*0.1031);
    let d=q+dot(q,q.yzx+33.33);
    return fract((d.x+d.y)*d.z);
}
fn noise(p: vec2f) -> f32 {
    let i=floor(p);
    let f=fract(p);
    let u=f*f*(3.-2.*f);
    return mix(mix(hash(i),hash(i+vec2f(1.,0.)),u.x),
               mix(hash(i+vec2f(0.,1.)),hash(i+1.),u.x),u.y);
}
// Interpret the shared simulation hour at the prime meridian. Positive x
// points east and z crosses Greenwich. Rotation is independent of the camera.
fn sun_world()->vec3f {
    return view.sky.xyz;
}

fn sun_view()->vec3f {
    let sun=sun_world();
    return vec3f(dot(sun,view.east.xyz),dot(sun,view.north.xyz),dot(sun,view.forward.xyz));
}

fn solar_ground(ink:vec3f, normal:vec3f, water:f32)->vec3f {
    // The twilight and night wash follows the model pass so it also reaches
    // forests and cities, including those drawn over reprojected terrain.
    let incidence=dot(normal,sun_view());
    let warm=1.-smoothstep(.02,.35,abs(incidence-.08));
    let lit=ink*(1.+.12*max(incidence,0.))*mix(vec3f(1.),vec3f(1.09,.99,.88),warm);
    let distant=(1.-view.viewport.w)*smoothstep(4000.,11000.,view.viewport.z*EARTH);
    if view.settings.y>=.5 || distant<=0. {return lit;}
    // Reuse the surface coverage already resolved by the ground pass.
    // Keep the night sea cooler than land under the shared sky wash.
    let day=smoothstep(-.19,.14,incidence);
    let sea=mix(vec3f(.55,.77,1.04),vec3f(.89,1.045,1.085),day);
    var land=mix(vec3f(.91,1.03,1.17),vec3f(.982,.99,1.01),day);
    if view.settings.w>.5 && view.map_style.y>.5 && water<=0. {
        // Broad daylight on the sphere only. Retain the source page's
        // local contrasts and leave the night wash to the atmosphere.
        let facing=smoothstep(.04,.92,normal.z);
        let light=smoothstep(.03,.87,incidence);
        land*=1.+day*(.106*light+.079*facing-.143);
    }
    if view.map_style.y>.5 && incidence < -.19 && water<.5 {
        // The atmospheric wash compresses the shaded terrain's midtones.
        // Expand them about a fixed grey, tapering off at both ends so
        // dark forests and bright snow retain their original limits.
        let value=dot(ink,vec3f(.2126,.7152,.0722));
        let mid=smoothstep(.15,.37,value)*(1.-smoothstep(.57,.90,value));
        let contrast=(smoothstep(.27,.59,value)-.42)*mid;
        let night=(1.-smoothstep(-.55,-.19,incidence))*smoothstep(.08,.44,normal.z);
        land*=1.+.40*contrast*night*(1.-smoothstep(0.,.50,water));
    }
    let ground=lit*mix(vec3f(1.),mix(land,sea,water),distant);
    if water<=0. && incidence>.12 && view.map_style.y>.5
        && view.road_layer.x==0u && view.chart_origin.w==0. {
        // Reserve headroom beneath the cloud pass on sunlit, pale ground.
        // Select the neutral or cool substrate before the warm solar wash.
        // A shared reduction preserves its hue and the folds in the page.
        let pale=smoothstep(.60,.85,min(ink.r,min(ink.g,ink.b)))
            *(1.-smoothstep(.036,.13,ink.r-ink.b));
        let peak=max(ground.r,max(ground.g,ground.b));
        // Start beyond the last QWG bank / shelf reconstruction.
        let orbit=(1.-view.viewport.w)*smoothstep(4200.,11000.,view.viewport.z*EARTH);
        let reduction=.086+.49*max(0.,peak-.93);
        let reserve=orbit*smoothstep(.12,.36,incidence)*pale*reduction;
        return ground*(1.-reserve/max(.60,peak));
    }
    return ground;
}

struct MapThemeParams {
    realistic: f32,
    saturation: f32,
    warmth: vec3f,
    paper_grain: f32,
    normal_strength: f32,
    fresnel_strength: f32,
    sun_glint_strength: f32,
    ocean_tint: vec3f,
    contrast: f32,
    sun_warmth: vec3f,
    shadow_cool: vec3f,
    field_contrast: f32,
    coast_ink: f32,
};

fn map_theme() -> MapThemeParams {
    let id = clamp(i32(round(view.settings.w)), 0, 1);
    var table = array<MapThemeParams, 2>(
        // 0: OilAtlas (refined Victoria 3 / 1900 classic hand-painted topographic atlas)
        MapThemeParams(
            0.0,
            1.09,
            vec3f(1.02, 1.00, .96),
            0.0,
            .18,
            .82,
            .78,
            vec3f(.89, .97, .98),
            1.03,
            vec3f(1.06, 1.02, .94),
            vec3f(.84, .89, .99),
            .85,
            .73,
        ),
        // 1: RealisticNatural (raw scanned PBR textures & natural daylight)
        MapThemeParams(
            1.0,
            1.00,
            vec3f(1.00, 1.00, 1.00),
            0.0,
            1.18,
            1.10,
            1.14,
            vec3f(.95, 1.01, 1.06),
            1.02,
            vec3f(1.01, 1.00, .99),
            vec3f(.96, .98, 1.01),
            .30,
            0.0,
        ),
    );
    return table[id];
}

fn theme_grade_color(color: vec3f, world: vec3f, water: f32) -> vec3f {
    let theme = map_theme();
    let luma = dot(color, vec3f(.2126, .7152, .0722));
    var pigment = mix(vec3f(luma), color, theme.saturation);
    pigment *= mix(theme.warmth, theme.ocean_tint, water);
    pigment = clamp((pigment - vec3f(.45)) * theme.contrast + vec3f(.45), vec3f(0.), vec3f(1.));
    if theme.paper_grain == 0. { return pigment; }

    let period = 1800.;
    let resolved = 1. - smoothstep(period / 10., period / 4., view.viewport.z * EARTH);
    let paper = theme.paper_grain * (1. - water) * resolved;
    if paper <= 0. { return pigment; }
    let sizing = ground_field(world * (EARTH / period) + vec3f(17.3,9.1,3.7));
    return clamp(pigment * (1. + sizing * paper),vec3f(0.),vec3f(1.));
}

fn oil_s(a: f32, b: f32, x: f32) -> f32 {
    return smoothstep(log2(a),log2(b),log2(max(1.,x)));
}

// The 768 m normal tile is only 30 pixels across at minimum mpp. Its chop
// (18-96 cycles per tile) is above Nyquist even before mip filtering.
// Cross-fade to resolved crests; zoom never enters their spatial phase.
fn close_wave_share(mpp:f32) -> f32 {
    return 1. - smoothstep(30., 62.5, mpp);
}

// xy is the projected slope. z carries the broad face of a marine swell.
fn close_wave_slope(earth:vec3f, marine:bool) -> vec3f {
    // Orthonormal directions in Earth space: no UV seam or polar singularity.
    // Broad modulating packets bend each crest without another texture tap.
    let axes = mat3x3f(vec3f(.8,.48,.36), vec3f(-.6,.64,.48), vec3f(0.,-.6,.8));
    let p = (earth * axes) * EARTH;
    let t = view.east.w;
    let tau = 2. * PI;
    let wind=ground_field(p/1740.+vec3f(.001,-.004,.002)*t);
    let gust=ground_field(p.zxy/618.+vec3f(-.008,.003,.004)*t);
    let packet = sin(tau * (fract(p / vec3f(1277.,1861.,1531.)) + fract(t * vec3f(.011,-.017,.013)))
        +vec3f(3.*wind,2.*gust,wind-gust));
    let phase = fract(p / vec3f(273.,213.,337.)) + fract(t * vec3f(.071,-.083,.053));
    let crests = cos(tau * phase + packet.yzx * 1.35 + packet.zxy * .72
        + vec3f(4.2*wind+2.5*gust,3.6*gust-2.*wind,2.6*wind-2.*gust));
    let drive=wind+.56*gust;
    let heading=gust-.53*wind+.16*packet.z;
    var energy:vec3f;
    var gain:f32;
    var shoulder=vec3f(0.);
    var front=0.;
    if marine {
        // Wind sets the broad quiet stretches. The periodic packet
        // fields bend the crests but no longer tile the energy envelope.
        let swell=smoothstep(-.09,.46,wind+.34*gust);
        let cross_sea=smoothstep(-.26,.30,heading);
        let along=1.-cross_sea;
        // Let the oblique crest interrupt either train. The gust varies
        // the length of a run independently of the spacing of its peaks.
        let run=smoothstep(.03,.71,.34*packet.y-.27*packet.x-.73*gust+.22*crests.z);
        let flank=smoothstep(.06,.68,.37*packet.x+.24*packet.z+.62*gust-.24*crests.z);
        energy=vec3f(.003+.121*along*along*run,.004+.108*cross_sea*cross_sea*flank,
            .006+.021*along*cross_sea);
        gain=.14+1.06*swell;
        shoulder=vec3f(.034,.037,.021)*packet+vec3f(.045*gust,.057*wind,.029*drive);
        front=clamp(.87*wind+.33*gust+.27*(swell-.5),-.68,.68);
    } else {
        let strength=smoothstep(-.25,.45,drive);
        let cross_sea=smoothstep(-.44,.48,heading);
        energy=mix(vec3f(.145,.028,.034),vec3f(.037,.128,.051),cross_sea);
        gain=.19+1.23*strength;
    }
    let slope = axes * (crests * energy+shoulder)*gain;
    return vec3f(dot(slope,view.chart_east.xyz), dot(slope,view.chart_north.xyz),front);
}

fn chart_ocean(ll:vec2f,earth:vec3f,normal:vec3f)->vec3f {
    let regional = clamp(view.viewport.w,0.,1.);
    var ink = vec3f(.12,.20,.23);
    if regional > 0. {
        let close = close_wave_share(view.viewport.z * EARTH);
        if close > 0. {
            let unfrozen = 1. - smoothstep(.91355,.99452,abs(earth.y));
            ink *= 1. + dot(close_wave_slope(earth,false).xy,vec2f(.23,.47)) * close * unfrozen;
        }
        if regional >= 1. { return ink; }
    }
    let theme=map_theme();
    let uv=vec2f(ll.x/360.+.5,clamp(.5-ll.y/180.,.03125,.96875));
    let detail=textureSampleLevel(ocean_material,world_sampler,uv,0.).r;
    let wave=stochastic_surface(ocean_material,uv*vec2f(14.,7.)+vec2f(.004,.003)*view.east.w,1.).gb-.5;
    let variation=clamp((detail-.28)*2.2,-.18,.18)*(1.-smoothstep(.86,.98,abs(earth.y)));
    var base=mix(vec3f(.12,.20,.23),vec3f(.055,.20,.29),.75)*(1.+variation);
    base+=vec3f(-.010,.012,.020)*variation;
    let polar=select(smoothstep(.91355,.97815,-earth.y)*.46,smoothstep(.95106,.99452,earth.y)*.82,earth.y>0.);
    var ice=0.;
    if polar>0. {
        let floe=stochastic_surface(ocean_material,earth.xz*2.2+.5,0.).a;
        ice=polar*mix(.93,1.,floe);
    }
    base*=mix(theme.ocean_tint,vec3f(1.),ice);
    base=mix(base,vec3f(.61,.73,.78),ice);
    let n=normalize(vec3f(normal.xy+wave*(.12*(1.-ice)),max(.02,normal.z)));
    let sun=sun_view();
    let half_vector=oil_unit(sun+vec3f(0.,0.,1.));
    let incidence=max(dot(n,sun),0.);
    let glint=pow(max(dot(n,half_vector),0.),320.)*incidence*(1.-.88*ice)*theme.sun_glint_strength;
    let grazing=1.-clamp(n.z,0.,1.);
    let rim=pow(grazing,4.2)*mix(.25,1.,smoothstep(0.,.6,incidence))*theme.fresnel_strength;
    let lit=solar_ground(base,n,1.-ice)*mix(.94,1.06,grazing)+vec3f(.16,.20,.19)*glint
        +vec3f(.042,.095,.135)*rim*(1.-ice*.65);
    return mix(lit,ink,regional);
}
fn lunar_basin(q:vec2f,centre:vec2f,radius:f32,light:vec2f)->f32 {
    let d=(q-centre)/radius;
    let r=length(d);
    let wall=smoothstep(.60,.94,r)*(1.-smoothstep(.94,1.21,r));
    let inner=smoothstep(.23,.59,r)*(1.-smoothstep(.59,.94,r));
    let raking=dot(light,d);
    return wall*(.108+.31*raking)-inner*(.052+.19*raking)-.14*(1.-smoothstep(.42,.91,r));
}

fn sky(p: vec2f) -> vec3f {
    let size=vec2f(textureDimensions(galactic_chart));
    let fit=max(view.viewport.x/size.x,view.viewport.y/size.y);
    let chart=textureSampleLevel(galactic_chart,linear,(p-view.viewport.xy*.5)/(size*fit)+.5,0.).rgb;
    // Grade the released chart in place. Preserve the faint band and
    // the chromatic differences between stars with a single lookup.
    let value=dot(chart,vec3f(.26,.61,.13));
    let bright=smoothstep(.064,.29,value);
    let wash=mix(vec3f(.75,.82,.95),vec3f(.94,1.07,1.17),smoothstep(.036,.112,value));
    let base=chart*mix(wash,vec3f(1.58,1.52,1.45),bright)/(1.+.78*max(0.,value-.32));
    let radius=1./view.viewport.z;
    let room=1.-smoothstep(.418,.516,radius/view.viewport.y);
    if room<=0. {return base;}
    let moon=.158*radius;
    let center=view.chart_origin.xy+vec2f(1.26,-.58)*radius;
    let q=(p-center)/moon;
    let r=dot(q,q);
    if r>=1. { return base; }
    let n=vec3f(q.x,-q.y,sqrt(1.-r));
    // A decorative satellite with a synodic light cycle. Its chart position
    // and the painted basins are illustrative, not an ephemeris or a survey.
    let phase=view.forward.w;
    let cycle=normalize(vec3f(.92*sin(phase),.29,-cos(phase)));
    // Rotate the original phase about the viewing axis. Its axial
    // component fixes the illuminated fraction of the disk.
    let projected=sun_view().xy;
    let span=length(projected);
    let alignment=smoothstep(.01,.12,span);
    let key=vec3f(projected*(length(cycle.xy)/max(.01,span)),cycle.z);
    let incidence=dot(n,key);
    let grain=.64*ground_field(n*16.)+.36*ground_field(n.yzx*32.);
    let low=ground_field(n*4.3)+.33*ground_field(n.zxy*9.1);
    let coast=q+vec2f(.12*low,.11*grain);
    let west=length((coast-vec2f(-.41,-.17))*vec2f(.89,.64));
    let east=length((coast-vec2f(.37,-.26))*vec2f(.81,1.));
    let maria=1.-smoothstep(.18,.43,min(west,east+.057)+.11*grain+.14*low);
    let rays=q-vec2f(-.14,.58);
    let ejecta=.061*smoothstep(.53,.97,sin(27.*atan2(rays.y,rays.x)+3.*low))
        *(1.-smoothstep(.08,.53,length(rays)))*smoothstep(6.,14.,length(rays)*moon);
    // Basin coordinates follow pixels down, while the normal faces north.
    let rake=mix(cycle.xy,key.xy,alignment)*vec2f(1.,-1.);
    let craters=lunar_basin(q,vec2f(-.14,.58),.073,rake)
        +lunar_basin(q,vec2f(.55,-.06),.110,rake)
        +lunar_basin(q,vec2f(-.44,-.21),.083,rake)
        +lunar_basin(q,vec2f(.26,.34),.047,rake)
        +lunar_basin(q,vec2f(.68,.24),.045,rake);
    let bank=smoothstep(-.25,.31,low+.23*grain);
    let highland=mix(vec3f(.658,.667,.687),vec3f(.868,.815,.724),bank);
    let basalt=mix(vec3f(.376,.407,.472),vec3f(.547,.541,.518),bank);
    let rim=maria*(1.-maria)*(.24+.16*low);
    // Changing the terrestrial map layer must leave the same lunar disk.
    let rock=mix(highland,basalt,maria);
    let grey=dot(rock,vec3f(.26,.61,.13));
    let stone=mix(rock,vec3f(.175+.75*grey),.78);
    var direct=sqrt(max(0.,incidence));
    var glow=smoothstep(-.09,.08,incidence+.072*grain);
    if alignment<1. {
        // At conjunction the projected direction vanishes. Blend two
        // equal-phase masks rather than normalizing opposing directions.
        let fallback=dot(n,cycle);
        direct=mix(sqrt(max(0.,fallback)),direct,alignment);
        glow=mix(smoothstep(-.09,.08,fallback+.072*grain),glow,alignment);
    }
    let light=(.29+.84*direct)*(.82+.18*n.z);
    let fringe=.42*pow(1.-n.z,3.);
    let albedo=stone*(1.+.13*grain+.069*low+craters+ejecta+rim);
    let lit=albedo*mix(vec3f(.125,.175,.25),vec3f(light),glow)
        +vec3f(.094,.137,.18)*fringe;
    let peak=max(lit.r,max(lit.g,lit.b));
    let high=max(0.,peak-.75);
    let surface=lit*(1.-high*high/((.23+high)*max(.75,peak)));
    // Keep the faint sky wash during zoom, but roll stellar highlights
    // down to its level inside the disc. Restore them continuously as
    // the moon leaves view. Apply pixel coverage only once at the limb.
    let excess=max(0.,value-.026);
    let sky_wash=chart*wash*(1.-excess*excess/((.009+excess)*max(.026,value)));
    let behind=mix(base,sky_wash,smoothstep(0.,.24,room));
    let coverage=1.-smoothstep(1.-2./moon,1.,r);
    return mix(base,mix(behind,surface,room),coverage);
}
fn raw(uv: vec2f) -> vec4f {
    if tile.options.w>.5 { return textureSampleLevel(terrain_data,world_sampler,uv,0.); }
    return textureSampleLevel(terrain_data,linear,uv,0.);
}
fn height(p: vec4f) -> f32 { return p.r*255.+p.g*65280.-32768.; }
// Keep logical dimensions independent of the packed upload. The physical
// texture is shorter only for wide, block-compressed administrative pages.
fn owner_word(i:u32, width:u32) -> u32 {
    let row=i/4u;
    return textureLoad(owners,vec2i(i32(row%width),i32(row/width)),0)[i%4u];
}
fn political_texel(at:vec2i) -> vec4u {
    let dims=textureDimensions(owners);
    if dims.x*4u==tile.administration.z {
        let p=vec2u(at);
        var ref_id=owner_word((p.y/4u)*dims.x+p.x/4u,dims.x);
        if (ref_id&0x80000000u)!=0u {
            var offset=ref_id&0x3fffffffu;
            var slot=(p.y%4u)*4u+p.x%4u;
            if (ref_id&0x40000000u)!=0u {
                slot=(owner_word(offset,dims.x)>>(2u*slot))&3u;
                offset+=1u;
            }
            ref_id=owner_word(offset+slot,dims.x);
        }
        let pos=ref_id&0x3fffffu;
        let a=owner_word(pos,dims.x);
        let b=owner_word(pos+1u,dims.x);
        let high=(vec4u(ref_id)>>vec4u(22u,24u,26u,28u))&vec4u(3u);
        return vec4u(a&65535u,a>>16u,b&65535u,b>>16u)|(high<<vec4u(16u));
    }
    if dims.x*2u==tile.administration.z {
        let p=vec2u(at);
        let block=p.y/4u*(tile.administration.z/4u)+p.x/4u;
        let row=block/4u;
        let tag=textureLoad(owners,vec2i(i32(row%dims.x),i32(row/dims.x)),0)[block%4u];
        var slot=0u;
        if (tag&0x80000000u)!=0u {slot=(p.y%4u)*4u+p.x%4u;}
        if (tag&0x40000000u)!=0u {slot=u32(round(textureLoad(terrain_data,at,0).x*7.));}
        var pos=tag&0x3fffffffu;
        if (tag&0xc0000000u)!=0u {
            let at_word=pos+slot/4u;
            pos=textureLoad(owners,vec2i(i32(at_word%dims.x),i32(at_word/dims.x)),0)[slot%4u];
        }
        return textureLoad(owners,vec2i(i32(pos%dims.x),i32(pos/dims.x)),0);
    }
    if dims.y>=tile.administration.w { return textureLoad(owners,at,0); }
    let p=vec2u(at);
    let header=(p.y/4u)*((dims.x+3u)/4u)+p.x/4u;
    let word=textureLoad(owners,vec2i(i32(header%dims.x),i32(header/dims.x)),0);
    if (word.x&0x80000000u)==0u {return word;}
    let slot=(p.y%4u)*4u+p.x%4u;
    let index=(word.x&0x3fffffffu)+select(slot,(word.y>>(2u*slot))&3u,(word.x&0x40000000u)!=0u);
    return textureLoad(owners,vec2i(i32(index%dims.x),i32(index/dims.x)),0);
}
fn political_dimensions(fixed: bool) -> vec2i {
    let dimensions=vec2i(tile.administration.zw);
    if tile.administration.x!=3u {return dimensions;}
    return vec2i(dimensions.x,i32(tile.administration.y))*select(1,4,fixed);
}
// Keep the array inside a struct. Naga's HLSL output drops the array
// dimension on a bare return type, so DXC expects a single uint4.
struct AdjacentIds {
    pixels: array<vec4u,4>,
}
fn adjacent_ids(at:vec2i, dims:vec2i, radius:i32) -> AdjacentIds {
    let offsets=array(vec2i(1,0),vec2i(0,1),vec2i(-1,0),vec2i(0,-1));
    var result:AdjacentIds;
    for (var i=0;i<4;i++) { result.pixels[i]=ids(at+offsets[i]*radius,dims); }
    return result;
}

fn ids(p: vec2i, size: vec2i) -> vec4u {
    // The resolved layer is a screen-sized byte-packed ID texture. Its neighbours
    // must not be addressed as packed geographic atlas cells.
    if tile.administration.x==4u {
        let q=clamp(p,vec2i(0),vec2i(view.viewport.xy)-vec2i(1));
        return vec4u(0u,0u,resolved_land_piece(q),0u);
    }
    var x=clamp(p.x,0,size.x-1);
    // Neighbour taps only need a wrap on the antimeridian.
    if tile.options.w>.5 && x!=p.x {x=((p.x%size.x)+size.x)%size.x;}
    let at=vec2i(x,clamp(p.y,0,size.y-1));
    if tile.administration.x!=3u {return political_texel(at);}
    let physical=tile.administration.zw;
    let refined=u32(size.x)!=physical.x;
    let coarse=political_texel(select(at,at/4,refined));
    var fixed=coarse.y;
    if refined {
        let pointer=coarse.z|(coarse.w<<16u);
        let base_height=tile.administration.y;
        let capacity=(physical.y-base_height)*physical.x/4u;
        if pointer>0u && pointer<=capacity {
            let texel=(pointer-1u)*4u+u32(at.y%4);
            let subcells=political_texel(vec2i(i32(texel%physical.x),i32(base_height+texel/physical.x)));
            fixed=subcells[u32(at.x%4)];
        } else if pointer>capacity {
            fixed=0u;
        }
    }
    return vec4u(coarse.x&255u,coarse.x>>8u,fixed,0u);
}
fn historical_admin_id(pixel:vec4u) -> u32 {
    return select(pixel.y,0u,tile.administration.x==1u);
}
fn land_piece(pixel:vec4u) -> u32 {
    switch tile.administration.x {
        case 1u: {return pixel.y;}
        case 2u, 3u, 4u: {return pixel.z;}
        default: {return 0u;}
    }
}
fn piece_row(piece:u32) -> u32 { return view.administration.w + 2u*piece; }
fn fixed_admin_id(pixel:vec4u) -> u32 {
    let piece=land_piece(pixel);
    if piece==0u { return 0u; }
    return palette[piece_row(piece)].x;
}
fn administrative_edge(a:vec4u,b:vec4u) -> bool {
    let x=historical_admin_id(a);
    let y=historical_admin_id(b);
    return a.x!=0u && a.x==b.x && x!=0u && y!=0u && x!=y;
}
fn fixed_admin_row(id:u32) -> u32 {
    return 128u+id;
}
fn fixed_admin_state(id:u32) -> vec4u {
    let row=fixed_admin_row(id);
    if id==0u || row>=view.administration.w {return vec4u(0u);}
    return palette[row];
}
fn country_ink(id:u32) -> vec4f {
    return unpack4x8unorm(palette[id/4u][id%4u]);
}
fn control_boundary(state:vec4u,neighbor:u32) -> bool {
    let other=fixed_admin_state(neighbor);
    let legal=state.x&65535u;
    let other_legal=other.x&65535u;
    return (legal!=0u && other_legal!=0u && legal!=other_legal)
        || (state.z!=0u && other.z!=0u && state.z!=other.z);
}
fn flag_weight(mpp: f32) -> f32 {
    if mpp <= 300. { return 0.; }
    let scale=log(mpp);
    if mpp <= 650. { return .18*smoothstep(log(300.),log(650.),scale); }
    if mpp <= 1200. { return mix(.18,.52,smoothstep(log(650.),log(1200.),scale)); }
    if mpp <= 3000. { return mix(.52,.92,smoothstep(log(1200.),log(3000.),scale)); }
    return mix(.92,1.,smoothstep(log(3000.),log(5500.),scale));
}
fn flag_slot(pose:vec4f) -> u32 {
    return u32(pose.z);
}
fn political_flag(slot:u32, uv:vec2f) -> vec4f {
    if slot==0u || slot>255u { return vec4f(0.); }
    if any(uv<vec2f(0.)) || any(uv>vec2f(1.)) {return vec4f(0.);}
    let size=vec2f(textureDimensions(flags));
    let span=vec2f(size.x/16.,size.x/32.);
    let cell=vec2f(f32(slot%16u),f32(slot/16u))*span;
    let point=cell+uv*(span-1.);
    return textureSampleLevel(flags,linear,(point+.5)/size,0.);
}
fn flag_backing(display:u32,ground:vec3f) -> vec3f {
    let polity=country_ink(display);
    return select(ground,polity.rgb,display!=0u && polity.a>0.);
}
fn admin_wrapped_point(bounds:vec4f, ll:vec2f) -> vec3f {
    let east=bounds.z+select(0.,360.,bounds.z<bounds.x);
    let middle=(bounds.x+east)*.5;
    let lon=ll.x+360.*round((middle-ll.x)/360.);
    return vec3f(lon,ll.y,east);
}
// XY is an east/south offset in flag heights, Z the short span in pixels.
// Both projections use one physical scale. Rotate before converting to atlas UV.
fn flag_plane(bounds:vec4f,center:vec2f,ll:vec2f,mpp:f32,aspect:f32) -> vec3f {
    let east=bounds.z+select(0.,360.,bounds.z<bounds.x);
    let metric=vec2f(max(.035,cos(radians(center.y))),1.);
    // Measure both sides from the land anchor, including wrapped territories.
    let lon=center.x+360.*round((.5*(east+bounds.x)-center.x)/360.);
    let anchor=vec2f(lon,center.y);
    let physical=2.*max(anchor-bounds.xy,vec2f(east,bounds.w)-anchor)*metric;
    let fit=min(physical.y,physical.x/aspect);
    let cover=max(physical.y,physical.x/aspect);
    let height=max(.000001,min(cover,1.5*fit));
    let delta=ll.x-center.x;
    let offset=vec2f(delta-360.*round(delta/360.),center.y-ll.y)*metric;
    return vec3f(offset/height,min(physical.x,physical.y)*111195./mpp);
}
fn flag_aspect() -> f32 {
    return 2.; // The uncompressed flag atlas is always 2:1.
}
fn flag_uv_from_plane(offset:vec2f,aspect:f32) -> vec2f {
    return .5+offset/vec2f(aspect,1.);
}
// Apply the fade once to the composed political layer. The 80 px
// ruler reads 50 km throughout this transition. SVG ink stays active at 100 km+.
fn political_opacity(mpp:f32) -> f32 {
    // Names start at the first 50 km tick. Keep visible ink on
    // that entire tick, and no overlay on the preceding 20 km tick.
    return select(0.,.36+.64*smoothstep(625.,1250.,mpp),mpp>=625.);
}
fn flag_visibility(span:f32,viewport:vec2f) -> f32 {
    // Keep the print geographically anchored. Fade into the country ink as
    // the flag outgrows the viewport, without rescaling it on every zoom tick.
    let screen=max(1.,min(viewport.x,viewport.y));
    return smoothstep(12.,48.,span)
        *mix(1.,.35,smoothstep(.85,1.8,span/screen));
}
// A single metric scale covers both full axes. The half-texel inset is
// applied only at atlas sampling, never to the geographic projection.
fn cover_uv(bounds:vec4f,center:vec2f,ll:vec2f) -> vec2f {
    let east=bounds.z+select(0.,360.,bounds.z<bounds.x);
    let metric=vec2f(max(.001,cos(radians(center.y))),1.);
    let extent=vec2f(east-bounds.x,bounds.w-bounds.y)*metric;
    let aspect=flag_aspect();
    let height=max(max(extent.y,extent.x/aspect),.000001);
    let dl=ll.x-center.x;
    let offset=vec2f(dl-360.*round(dl/360.),center.y-ll.y)*metric;
    return .5+offset/(height*vec2f(aspect,1.));
}
// Poses use 16 words per country on both the compact and full textures.
fn flag_word(x:i32,row:i32) -> u32 {
    let width=i32(textureDimensions(flag_poses).x);
    let i=row*16+x;
    return pack4x8unorm(textureLoad(flag_poses,vec2i(i%width,i/width),0));
}
fn directory_word(i:u32) -> u32 {
    return pack4x8unorm(textureLoad(flag_poses,vec2i(i32(i%2048u),2+i32(i/2048u)),0));
}
fn flag_pose(column:i32,row:i32) -> vec4f {
    let x=column*4;
    return bitcast<vec4f>(vec4u(flag_word(x,row),flag_word(x+1,row),flag_word(x+2,row),flag_word(x+3,row)));
}
fn flag_at(i:u32) -> vec4f {
    return textureLoad(flag_poses,vec2i(i32(i%2048u),36+i32(i/2048u)),0);
}
// The directory encodes a 1 KiB offset and a dense-page bit. Decode the
// original premultiplied colours before applying bilinear filtering.
fn flag_color(page:u32,p:vec2u) -> vec4f {
    let base=(page&0x7fffffu)*256u;
    let q=p/2u;
    let lane=(p.y%2u)*2u+p.x%2u;
    if (page&0x800000u)!=0u {
        let quad=flag_at(base+q.y*64u+q.x);
        return flag_at(base+4096u+u32(round(quad[lane]*255.)));
    }
    let tag=pack4x8unorm(flag_at(base+256u+(p.y/8u)*16u+p.x/8u));
    if tag<256u {return flag_at(base+tag);}
    let quad=flag_at(base+tag+(q.y%4u)*4u+q.x%4u);
    return flag_at(base+u32(round(quad[lane]*255.)));
}
// A negative alpha denotes a missing page. Zero alpha is valid SVG ink.
fn flag_page(row:i32,count:u32,level:u32,unit:vec2f,aspect:f32) -> vec4f {
    let scale=exp2(f32(level)*.25);
    let last=max(vec2f(.5),floor(vec2f(aspect,1.)*scale)-.5);
    let point=clamp(unit*scale,vec2f(.5),last);
    let cell=vec2u(point)/126u;
    let key=(level<<18u)|(cell.y<<9u)|cell.x;
    if count==0u {return vec4f(0.,0.,0.,-1.);}
    let dir=u32(row)*258u;
    let first=directory_word(dir+1u);
    var index=directory_word(dir+2u+(cell.y%16u)*16u+cell.x%16u);
    if index==0u || index>count || directory_word(first+2u*(index-1u))!=key {
        var a=1u;
        var b=1u+count;
        loop {
            if a>=b {return vec4f(0.,0.,0.,-1.);}
            index=(a+b)>>1u;
            let entry=directory_word(first+2u*(index-1u));
            if entry==key {break;}
            if entry<key {a=index+1u;} else {b=index;}
        }
    }
    let page=directory_word(first+2u*index-1u);
    if (page>>24u)==255u {return unpack4x8unorm(page);}
    let local=point-vec2f(cell*126u)+.5;
    let base=page;
    let p=vec2u(local);
    let f=fract(local);
    let a=mix(flag_color(base,p),flag_color(base,p+vec2u(1,0)),f.x);
    let b=mix(flag_color(base,p+vec2u(0,1)),flag_color(base,p+vec2u(1,1)),f.x);
    return mix(a,b,f.y);
}
struct FlagImprint {
    color:vec4f,
    // Only precomposited artwork needs a separate share. Straight alpha
    // is already applied once when the flag is printed on the district.
    artwork:f32,
}
fn fixed_flag(controller:u32,bounds:vec4f,center:vec2f,ll:vec2f,mpp:f32,regional:f32) -> FlagImprint {
    let source=flag_pose(3,i32(controller));
    let slot=flag_slot(flag_pose(2,i32(controller)));
    if source.x>0. {
        let east=bounds.z+select(0.,360.,bounds.z<bounds.x);
        var anchor=center;
        var span=vec2f(east,bounds.w)-bounds.xy;
        // Match the authored home-field transform used by flag_pages.
        let placement=flag_pose(1,i32(controller));
        if all(placement.xy>vec2f(1.)) {
            let home=flag_pose(0,i32(controller));
            let size=(home.zw-home.xy)/placement.xy;
            let focus=(home.xy+home.zw)*.5+vec2f(-placement.z,placement.w)*size;
            if all(focus>=bounds.xy) && all(focus<=vec2f(east,bounds.w)) {
                anchor=focus;
                span=size;
            }
        }
        let metric=max(.001,cos(radians(anchor.y)));
        let extent=vec2f(span.x*metric/source.y,span.y);
        let pennant=source.z>0.;
        // Fit the complete colour sequence of plain stripes to the land.
        // Other artwork retains its original aspect and cover placement.
        var cover=max(extent.x,extent.y);
        if source.w>0. {cover=extent.x;}
        if source.w<0. {cover=extent.y;}
        let h=max(select(cover,.32*min(extent.x,extent.y),pennant),.000001);
        let d=ll.x-anchor.x;
        let mid=anchor.y-select(0.,.05*extent.y,pennant);
        let unit=vec2f((d-360.*round(d/360.))*metric,mid-ll.y)/h+vec2f(source.y,1.)*.5;
        let backing=country_ink(controller).rgb;
        if pennant && (any(unit<vec2f(0.)) || any(unit>vec2f(source.y,1.))) {
            return FlagImprint(vec4f(backing,1.),0.);
        }
        let row=i32(source.x);
        var header=0u;
        if textureDimensions(flag_poses).x>16u {header=directory_word(u32(row)*258u);}
        // Match the Rust cache. Reuse the finest scale on each side of the fade midpoint.
        let band=select(625.,937.5,mpp>=937.5);
        let ink_mpp=select(mpp,band,view.viewport.w==1. && mpp<1250. && view.administration.x!=0u);
        let level=u32(max(0.,min(63.,ceil(log2(h*111195./ink_mpp)*4.))-f32(header>>16u)));
        let count=header&65535u;
        // Reuse a cached exact level on the return trip. Don't magnify a
        // small globe fragment past the resolution of the resident atlas.
        var texel=flag_page(row,count,level,unit,source.y);
        if texel.a<0. && view.road_layer.z!=0u {
            let prior=bitcast<f32>(view.road_layer.z);
            let previous=u32(clamp(ceil(log2(h*111195./prior)*4.),0.,63.));
            if previous!=level && exp2(f32(previous)*.25)>=f32(textureDimensions(flags).y)/16. {
                texel=flag_page(row,count,previous,unit,source.y);
            }
        }
        if texel.a>=0. {
            if pennant {return FlagImprint(vec4f(texel.rgb+backing*(1.-texel.a),1.),texel.a);}
            return FlagImprint(vec4f(texel.rgb/max(texel.a,1./255.),texel.a),1.);
        }
        // The resident mip has centred, aspect-fitted artwork in 2:1 cells.
        let fit=min(vec2f(1.),vec2f(source.y*.5,2./source.y));
        let uv=clamp(unit/vec2f(source.y,1.),vec2f(0.),vec2f(1.));
        let mip=political_flag(slot,vec2f(.5)+(uv-.5)*fit);
        return FlagImprint(vec4f(mix(backing,mip.rgb,mip.a),1.),mip.a);
    }
    let flag=political_flag(slot,cover_uv(bounds,center,ll));
    return FlagImprint(flag,1.);
}
// Preserve the source hue. Relief changes only the brightness.
fn terrain_print(ground:vec3f, pigment:vec3f) -> vec3f {
    let paper=clamp(ground,vec3f(0.),vec3f(1.));
    let light=dot(paper,vec3f(.2126,.7152,.0722));
    // Leave headroom in white ink and retain terrain relief in black ink.
    let high=max(pigment.r,max(pigment.g,pigment.b));
    let low=min(pigment.r,min(pigment.g,pigment.b));
    let printed=pigment*(.62+.48*light);
    let white=mix(printed,pigment*(.59+.41*light),smoothstep(.8,1.,low));
    return mix(vec3f(.075+.16*light),white,smoothstep(0.,.22,high));
}
// Reserved occupation bits 18..21 select read-only thematic ink.
// The legal/control fields and the national display slot in bits 24..31 stay intact.
fn thematic_admin_color(base:vec3f,ll:vec2f,edge:bool,state_edge:bool,paper_side:bool,state:vec4u,
                        mpp:f32,regional:f32,relief:f32,width:f32) -> vec3f {
    var color=base;
    if (state.x&1048576u)!=0u {
        let heat=unpack4x8unorm(state.w);
        let atlas=(state.x&2097152u)!=0u;
        let form=mix(1.,relief,select(.22,.15,atlas)*regional);
        if !atlas && view.settings.y==1. && heat.a>0. {
            // Political unrest only. The five bands and explicit no-data
            // grey have distinct hues. Do not turn the low band into a
            // red or white reading by changing how much flag shows through.
            let luma=dot(color,vec3f(.2126,.7152,.0722));
            let under=mix(vec3f(luma),color,.40);
            color=mix(under,heat.rgb*form,.92);
        } else {
            color=mix(color,heat.rgb*form,heat.a*select(.86,.96,atlas));
        }
    }
    let crisis=(state.x&524288u)!=0u;
    if crisis {
        let stripe=(ll.x*max(.035,cos(radians(ll.y)))+ll.y)*111195.;
        let pitch=max(2200.,mpp*14.);
        let hatch=1.-smoothstep(.12,.30,abs(fract(stripe/pitch)-.5));
        color=mix(color,vec3f(.43,.12,.14),.26*hatch);
    }
    if edge {
        // The two incident districts carry opposite inks. A change of
        // heat band or a relief shadow cannot reverse their roles.
        let rule=select(vec3f(.083,.062,.050),vec3f(.978,.888,.687),paper_side);
        let boundary=select(rule,vec3f(.73,.18,.19),crisis);
        color=mix(color,boundary,width*select(select(.30,.79,state_edge),.92,crisis));
    }
    return color;
}
fn home_admin_lines(owner:u32,home:u32)->bool { return home!=0u && owner==home; }
// The high bit marks an overview estimate. Prefer a direct observation
// in the fully composited screen grid within one coarse cell. Never use
// another estimate as a seed, including across a water pixel.
fn resolved_land_piece(pixel:vec2i) -> u32 {
    let value=pack4x8unorm(textureLoad(material_data,pixel,0));
    if (value&0x80000000u)==0u {return value;}
    var piece=value&0x7fffffffu;
    var best=26;
    for(var y=-5;y<=5;y++) {
        if y*y>=best {continue;}
        for(var x=-5;x<=5;x++) {
            let d=x*x+y*y;
            if d==0 || d>=best {continue;}
            let p=pixel+vec2i(x,y);
            if any(p<vec2i(0)) || any(p>=vec2i(view.viewport.xy)) {continue;}
            let other=pack4x8unorm(textureLoad(material_data,p,0));
            if other!=0u && (other&0x80000000u)==0u {
                best=d;
                piece=other;
            }
        }
    }
    return piece;
}
fn admin_color(base:vec3f,ll:vec2f,at:vec2i,dims:vec2i,pixel:vec4u,mpp:f32,
               home:u32,regional:f32,relief:f32,width:f32,shore:Shore) -> vec3f {
    let exact=fixed_admin_id(pixel);
    var id=exact;
    if view.settings.y<1.5 && (fixed_admin_state(exact).x&0xff02ffffu)==0u && fixed_admin_state(exact).z==0u {
        let donor=palette[piece_row(land_piece(pixel))].w;
        // A polity fallback is not evidence for a district reading.
        if donor!=0u && (fixed_admin_state(donor).x&2097152u)==0u {id=donor;}
    }
    let state=fixed_admin_state(id);
    let unknown=vec3f(147.,147.,131.)/255.;
    let thematic=(state.x&262144u)!=0u;
    if view.settings.y>1.5 && !(thematic && (state.x&1048576u)!=0u) {
        let commodity=unpack4x8unorm(state.w);
        // Fade with the 80 px HUD ruler from 2 km to 5 km. A missing
        // delivered quote has zero alpha and must not tint the district.
        let economic=mix(base,commodity.rgb,.78*commodity.a*smoothstep(2040.,5000.,mpp*80.));
        return economic;
    }
    let display=state.x>>24u;
    let atlas=(state.x&2097152u)!=0u;
    let show_internal=home_admin_lines(display,home) || (atlas && mpp<2500.)
        || (!thematic && view.settings.y==1. && display!=0u && mpp<1550.);
    // id gates only the outline in the thematic pass, not heat or crisis fills.
    let own_thematic=thematic && show_internal;
    var border_id=select(0u,id,own_thematic);
    var state_edge=false;
    var paper_side=false;
    var edge=false;
    if id!=0u && width>0. {
        let adjacent=adjacent_ids(at,dims,1).pixels;
        let x=fixed_admin_id(adjacent[0]);
        let y=fixed_admin_id(adjacent[1]);
        let l=fixed_admin_id(adjacent[2]);
        let b=fixed_admin_id(adjacent[3]);
        if x!=id || y!=id || l!=id || b!=id {
            edge=true;
            // Order the two existing sides by district, independent of
            // the flag underneath. Zero can never be the larger ID.
            paper_side=id<max(max(x,y),max(l,b));
            state_edge=(x!=id && control_boundary(state,x)) || (y!=id && control_boundary(state,y))
                || (l!=id && control_boundary(state,l)) || (b!=id && control_boundary(state,b));
            if state_edge || (show_internal && ((x!=0u && x!=id) || (y!=0u && y!=id)
                || (l!=0u && l!=id) || (b!=0u && b!=id))) { border_id=id; }
            else if atlas {
                // Only zero IDs differ here. A wet or unassigned pixel has
                // no opposing district and must not acquire four borders.
                // Keep the existing crisis perimeter and its inland-dot rule.
                let crisis=(state.x&524288u)!=0u;
                let inland_dot=tile.administration.x==4u && shore.basin==3u
                    && shore.wet>0. && shore.wet<.10;
                if !crisis || inland_dot {border_id=0u;}
            }
        }
    }
    if view.settings.y>1.5 || atlas {
        return thematic_admin_color(base,ll,edge && border_id!=0u,state_edge,paper_side,state,mpp,regional,relief,width);
    }
    let legal=country_ink(state.x&65535u);
    let controller=country_ink(state.y);
    var ink=mix(mix(unknown,legal.rgb,legal.a),controller.rgb,controller.a);
    if state.y==0u && state.z!=0u {
        let hue=fract(f32(state.z)*.618034);
        ink=vec3f(.40)+.25*cos(6.283185*(vec3f(hue)+vec3f(0.,.666667,.333333)));
    }
    let form=mix(1.,relief,mix(.22,1.,regional));
    var color=mix(base,ink*form,.19);
    let overview=select(smoothstep(1050.,2250.,mpp),0.,thematic);
    let show_flag=display!=0u;
    let occupied=((state.x>>16u)&3u)==2u;
    if show_flag || occupied {
        let bounds=bitcast<vec4f>(palette[piece_row(land_piece(pixel))+1u]);
        if show_flag {
            let center=bitcast<vec2f>(palette[piece_row(land_piece(pixel))].yz);
            let imprint=fixed_flag(display,bounds,center,ll,mpp,regional);
            let flag=imprint.color;
            let print_color=terrain_print(base,flag.rgb);
            // The flag and its devices share the same paper. Keep relief
            // visible through solid bands before hatching and borders.
            let light=clamp(.91+.50*(relief-.90),.78,1.);
            let ground_tone=vec3f(dot(base,vec3f(.24,.66,.10)));
            let paper=mix(ground_tone,base,.65);
            let impression=mix(print_color*light,paper,.19);
            var printed=mix(print_color,impression,overview);
            if !thematic && view.settings.y==1. {
                // Let terrain through as the political layer reaches full
                // opacity. Keep more pigment as small flags recede.
                let solid=smoothstep(625.,1250.,mpp)*imprint.artwork;
                let recede=smoothstep(1450.,6500.,mpp);
                let tone=dot(print_color,vec3f(.24,.66,.10));
                let contrast=smoothstep(.23,.46,abs(tone-.49));
                let absorb=mix(.32,.25,recede)+.045*contrast;
                let sheet=mix(ground_tone,base,.40);
                printed=mix(printed,mix(print_color*light,sheet,absorb),solid);
            }
            color=mix(color,printed,flag.a);
        }
        if occupied {
            let point=admin_wrapped_point(bounds,ll);
            let stripe=(point.x*max(.035,cos(radians(point.y)))+point.y)*111195.;
            let pitch=max(2200.,mpp*14.);
            let distance_to_stripe=abs(fract(stripe/pitch)-.5);
            let hatching=1.-smoothstep(.10,.20,distance_to_stripe);
            let ridge=1.-smoothstep(.025,.085,abs(distance_to_stripe-.22));
            color=mix(color,mix(vec3f(.19,.20,.18),legal.rgb,legal.a*.65),.42*hatching);
            color=mix(color,vec3f(.95,.84,.63),.32*ridge);
        }
    }
    var outline=width*(1.-select(0.,.23*country_filter_strength(mpp),state_edge && !own_thematic));
    var guard=false;
    if !thematic && id!=0u && width>0. && mpp>1025. && !state_edge {
        let ring=adjacent_ids(at,dims,2).pixels;
        var outer=false;
        for (var i=0;i<4;i++) {
            if control_boundary(state,fixed_admin_id(ring[i])) { outer=true; break; }
        }
        if outer {
            guard=true;
            state_edge=true;
            border_id=id;
            outline=width*.84*smoothstep(1025.,1250.,mpp);
        }
    }
    if thematic {
        return thematic_admin_color(color,ll,edge && border_id!=0u,state_edge,paper_side,state,mpp,regional,relief,outline);
    }
    if border_id!=0u {
        let internal=select(.29,.39,home_admin_lines(display,home));
        let dark_ink=vec3f(.062,.045,.036);
        let paper_ink=vec3f(.996,.908,.702);
        if state_edge {
            // Hand the light accent to the existing second ring as it
            // appears. The first ring then reads as a solid dark rule.
            let accent=select(0.,1.-smoothstep(1025.,1175.,mpp),paper_side);
            let ink_line=mix(dark_ink,paper_ink,select(accent,1.,guard));
            let coverage=select(1.-(1.-outline)*(1.-outline),outline,guard);
            color=mix(color,ink_line,.96*coverage);
        } else {
            color=mix(color,select(dark_ink,paper_ink,paper_side),outline*internal);
        }
    }
    return color;
}
fn natural_global(uv:vec2f) -> vec4f {
    let half=i32(floor(uv.x*2.));
    let local=vec2f(fract(uv.x*2.),uv.y);
    return textureSampleLevel(terrain_world,linear,(local*256.+4.)/264.,half,0.);
}
struct NaturalPage { texel:vec2f, slot:i32, coverage:f32 }
fn natural_uv(ll:vec2f) -> vec2f {
    // A rounded longitude at the antimeridian must stay in the last column.
    return vec2f(min(fract(ll.x/360.+.5),.99999994),clamp(.5-ll.y/180.,0.,.99999994));
}
fn natural_lod_weight(zoom:u32) -> f32 {
    if f32(zoom)>view.map_style.z {return 0.;}
    if view.chart_origin.w>.5 {return select(0.,1.,f32(zoom)==view.map_style.z);}
    let opacity=view.natural_lod[zoom/4u][zoom%4u];
    return select(opacity,1.,opacity<0.);
}
fn page_readiness(cell:vec2i, columns:i32, rows:i32, shift:u32) -> f32 {
    let x=(cell.x+columns)%columns;
    let y=clamp(cell.y,0,rows-1)+rows-1;
    let entry=textureLoad(terrain_index,vec2i(x,y),0);
    if shift==32u {return f32(min(entry.g&255u,min((entry.r>>24u)&255u,(entry.r>>16u)&255u)))/255.;}
    let index=entry.r;
    let fade=(index>>shift)&255u;
    // A landscape page can be decoded before its color is visible.
    return f32(select(fade,min(fade,(index>>16u)&255u),shift==24u))/255.;
}
fn page_coverage(cell:vec2i, q:vec2f, rows:i32, shift:u32, fade:f32) -> f32 {
    if fade<=0. {return 0.;}
    // Colour and relief share the same fallback at edges and corners.
    let rim=min(q,1.-q);
    let collar=.04;
    if min(rim.x,rim.y)>=collar {return fade;}
    let dx=vec2i(select(-1,1,q.x>.5),0);
    let dy=vec2i(0,select(-1,1,q.y>.5));
    let edge_x=select(fade,min(fade,page_readiness(cell+dx,rows*2,rows,shift)),rim.x<collar);
    let edge_y=select(fade,min(fade,page_readiness(cell+dy,rows*2,rows,shift)),rim.y<collar);
    var corner=min(edge_x,edge_y);
    if max(rim.x,rim.y)<collar {
        corner=min(corner,page_readiness(cell+dx+dy,rows*2,rows,shift));
    }
    let t=smoothstep(vec2f(0.),vec2f(collar),rim);
    return mix(mix(corner,edge_y,t.x),mix(edge_x,fade,t.x),t.y);
}
fn natural_page(uv:vec2f, zoom:u32, exact:bool) -> NaturalPage {
    let rows=1i<<zoom;
    let position=uv*vec2f(f32(rows*2),f32(rows));
    let cell=vec2i(position);
    let index=textureLoad(terrain_index,cell+vec2i(0,rows-1),0).r;
    let slot=i32(index&511u)-1;
    let q=fract(position);
    let texel=q*256.+4.;
    if slot<0 {return NaturalPage(texel,slot,0.);}
    if exact {return NaturalPage(texel,slot,1.);}
    let fade=f32((index>>16u)&255u)/255.;
    return NaturalPage(texel,slot,page_coverage(cell,q,rows,16u,fade));
}
fn page_origin(slot:i32) -> vec2i {
    return vec2i(slot&3,(slot>>2u)&3)*264;
}
fn natural_page_sample(page:NaturalPage, offset:vec2f) -> vec4f {
    let xy=vec2f(page_origin(page.slot))+page.texel+offset;
    return textureSampleLevel(terrain_detail,linear,xy/1056.,page.slot>>4u,0.);
}
fn natural_surface_detail(ll:vec2f,detail:ptr<function,f32>) -> vec4f {
    *detail=0.;
    let uv=natural_uv(ll);
    if view.chart_origin.w>.5 && view.map_style.z>0. {
        let page=natural_page(uv,u32(view.map_style.z),true);
        if page.coverage<=0. {return vec4f(1.,0.,1.,0.);}
        *detail=select(0.,1.,view.map_style.z>=6.);
        return natural_page_sample(page,vec2f(0.));
    }
    var color=vec4f(0.);
    var remaining=1.;
    for(var z=u32(view.map_style.z);z>0u;z-=1u) {
        let opacity=natural_lod_weight(z);
        if opacity<=0. {continue;}
        let page=natural_page(uv,z,false);
        let weight=remaining*page.coverage*opacity;
        if weight<=0. {continue;}
        color+=natural_page_sample(page,vec2f(0.))*weight;
        // Only the detailed levels can contribute the measured shelf.
        // Include the same resident edge and fade as the colour itself.
        if z>=6u {*detail+=weight;}
        remaining-=weight;
        if remaining<.0001 {return color;}
    }
    return color+natural_global(uv)*remaining;
}

fn natural_surface(ll:vec2f) -> vec4f {
    var detail=0.;
    return natural_surface_detail(ll,&detail);
}

fn water_page_area(page:u32, q:vec2f) -> u32 {
    let cell=vec2u(q*8.);
    let start=water_geometry[page+cell.y*8u+cell.x];
    if start<=3u {return start;}
    let at=page+start-4u;
    let y_band=u32(q.y*64.)%8u;
    let end=at+water_geometry[at+y_band+2u];
    var bits=water_geometry[at];
    let p=q*65472.;
    // order_water_edges packs sixteen triples per group. Skip a group
    // entirely above its highest endpoint, and stop at the first sorted
    // lower endpoint above the query. The parity test itself is unchanged.
    for (var head=at+water_geometry[at+y_band+1u];head<end;head+=48u) {
        if p.y>=f32(water_geometry[head+1u]>>16u) {continue;}
        let limit=min(end,head+48u);
        for (var edge=head;edge<limit;edge+=3u) {
            let a=water_geometry[edge];
            let ay=f32(a>>16u);
            if p.y<ay {
                if edge!=head {break;}
                continue;
            }
            let b=water_geometry[edge+1u];
            let by=f32(b>>16u);
            if p.y>=by {continue;}
            let ax=f32(a&65535u);
            let bx=f32(b&65535u);
            if p.x < mix(ax,bx,(p.y-ay)/(by-ay)) {
                bits=bits^water_geometry[edge+2u];
            }
        }
        if head+3u<end && p.y<f32(water_geometry[head+3u]>>16u) {break;}
    }
    if (bits>>4u)!=0u {return select(2u,3u,(bits&1u)!=0u);}
    if (bits&8u)!=0u {return 3u;}
    if (bits&4u)!=0u {return 1u;}
    if (bits&2u)!=0u {return 3u;}
    return select(2u,1u,(bits&1u)!=0u);
}

// The raster carries the area and its age origin. A parked camera can reuse it
// through the handoff without rerunning the polygon tests each frame.
fn water_area(ll:vec2f) -> u32 {
    let tile_uv=min(vec2f(fract(ll.x/360.+.5),clamp(.5-ll.y/180.,0.,1.)),vec2f(.99999994));
    let grid=tile_uv*vec2f(256.,128.);
    let tile_cell=vec2u(grid);
    let page=water_geometry[tile_cell.y*256u+tile_cell.x];
    if page<=3u {return page;}
    let q=vec2f(fract(grid.x),min(1.-fract(grid.y),.99999994));
    return (water_geometry[page]<<2u)|water_page_area(page+1u,q);
}

fn geographic_water_weight() -> f32 {
    return 1.-smoothstep(2600.,4200.,view.viewport.z*EARTH);
}

// The final directory in the QWG buffer survives detail-page eviction.
// Its rows point north, like the exact QWG page. Zero bits are unknown,
// never evidence of dry ground. A current detailed sample always wins.
fn overview_lake(ll:vec2f) -> bool {
    if view.water_clock==0u || view.chart_origin.w>.5 || view.viewport.z*EARTH<625. {return false;}
    let grid=natural_uv(ll)*vec2f(256.,128.);
    let key=u32(grid.y)*256u+u32(grid.x);
    let page=water_geometry[key];
    if page>0u && page<=3u {return page==3u;}
    let q=vec2f(fract(grid.x),min(1.-fract(grid.y),.99999994));
    if page>3u {return water_page_area(page+1u,q)==3u;}
    let offset=water_geometry[arrayLength(&water_geometry)-32768u+key];
    let cell=vec2u(q*32.);
    return offset!=0u && (water_geometry[offset+cell.y]&(1u<<cell.x))!=0u;
}

fn lake_ground(base:vec4f) -> vec4f {
    // An overview terrain texel can contain dry pigment even inside a lake.
    return vec4f(mix(vec3f(.20,.38,.45),base.rgb,smoothstep(.78,.94,base.a)),1.);
}

fn water_sample(at:vec2u,stride:u32) -> u32 {
    let packed=water_pixels[1u+at.y*stride+at.x/4u];
    // Five bits of age (at most 20 ticks) and two bits of class.
    // The high bit is private to the military overflow mask.
    let value=(packed>>((at.x%4u)*8u))&127u;
    let age=value>>2u;
    if age==0u {return value;}
    return ((water_pixels[0]+1u-age)<<2u)|(value&3u);
}

fn projected_water_sample(pixel:vec2f) -> u32 {
    if view.chart_origin.w>.5
        || any(pixel<vec2f(0.)) || any(pixel>=view.viewport.xy) {return 0u;}
    let at=vec2u(pixel);
    let stride=(u32(view.viewport.x)+3u)/4u;
    if arrayLength(&water_pixels)<=stride*u32(view.viewport.y) {return 0u;}
    return water_sample(at,stride);
}

fn screen_water(pixel:vec2f) -> u32 {
    if view.viewport.z*EARTH>=4200. {return 0u;}
    return projected_water_sample(pixel);
}

fn water_weight(sample:u32) -> f32 {
    if sample==0u {return 0.;}
    let stamp=sample>>2u;
    if stamp==0u {return geographic_water_weight();}
    // 20 four-millisecond ticks. Only pixels whose coverage or basin
    // differs from the fallback change while this local handoff runs.
    return smoothstep(0.,20.,f32(max(view.water_clock,stamp)-stamp))*geographic_water_weight();
}

struct Shore {
    sample:u32, // Unmodified QWG residency stamp and centre class.
    basin:u32,  // Water pigment on the dry side of a fractional pixel.
    wet:f32,
}

fn water_bit(sample:u32) -> f32 {
    return f32((sample & 2u) >> 1u);
}

fn shore_coverage(shore:Shore, fallback:f32) -> f32 {
    return mix(fallback,shore.wet,water_weight(shore.sample));
}

// Landscape instances ask for a point classification at their ground anchor.
fn water_coverage(sample:u32, fallback:f32) -> f32 {
    return shore_coverage(Shore(sample,sample&3u,water_bit(sample)),fallback);
}

fn bank_class(pixel:vec2i, size:vec2i, center:u32) -> u32 {
    let at=clamp(pixel,vec2i(0),size-1);
    let sample=water_sample(vec2u(at),(u32(size.x)+3u)/4u);
    // A missing or newly arriving neighbour cannot move the resident bank.
    if sample==0u || ((sample>>2u)!=(center>>2u) && water_weight(sample)<water_weight(center)) {
        return 4u;
    }
    return sample&3u;
}

fn shore_class(pixel:vec2i, size:vec2i, center:u32) -> u32 {
    let c=bank_class(pixel,size,center);
    return select(c,center&3u,c==4u);
}

struct BankHints {
    corner:bool,
    dry_rays:u32,
    share:f32,
    dry_across:bool,
    stream:f32,
}
fn pixel_shore(at:vec2i,size:vec2i,center:u32) -> Shore {
    var hints:BankHints;
    return pixel_bank(at,size,center,&hints);
}

fn pixel_bank(at:vec2i,size:vec2i,center:u32,hints:ptr<function,BankHints>) -> Shore {
    let sides=vec4u(bank_class(at-vec2i(1,0),size,center),bank_class(at+vec2i(1,0),size,center),
                    bank_class(at-vec2i(0,1),size,center),bank_class(at+vec2i(0,1),size,center));
    let c=vec4u(center&3u);
    (*hints).dry_across=all(sides.zw==vec2u(1u)) && all(sides!=vec4u(4u));
    let adjacent=select(sides,c,sides==vec4u(4u));
    let axis=dot(vec4f((adjacent & vec4u(2u)) >> vec4u(1u)),vec4f(.25));
    var wet=.5*(water_bit(center)+axis);
    if wet>0. && wet<1. {
        let slants=vec4u(bank_class(at-vec2i(1,1),size,center),bank_class(at+vec2i(1,1),size,center),
                         bank_class(at-vec2i(1,-1),size,center),bank_class(at+vec2i(1,-1),size,center));
        let corners=select(slants,c,slants==vec4u(4u));
        let diagonal=dot(vec4f((corners & vec4u(2u)) >> vec4u(1u)),vec4f(.25));
        wet+=.135*(diagonal-axis);
        // Require a full 2x2 quadrant of the centre class and the same
        // opposite class everywhere else. Reject spits, opposing banks,
        // diagonal channels and junctions of marine and inland water.
        if axis==.5 && adjacent.x!=adjacent.y && adjacent.z!=adjacent.w {
            let water_class=max(adjacent.x,adjacent.y);
            let dry_center=(center&3u)==1u;
            // Match corners in screen order: NW, SE, SW, NE.
            let quadrant=select(min(adjacent.xyxy,adjacent.zwwz),
                                max(adjacent.xyxy,adjacent.zwwz),dry_center);
            (*hints).corner=water_class==max(adjacent.z,adjacent.w) && (dry_center || (center&3u)==water_class)
                && all(corners==quadrant) && all(at>vec2i(0)) && all(at<size-1);
        }
        // One complete row or column of sea against two of land, or vice
        // versa. Never count a centre substituted for an absent neighbour.
        if (c.x==1u || c.x==2u) && all(at>=vec2i(4)) && all(at<size-4) {
            let other=3u-c.x;
            let across=vec2u(other,c.x);
            let along=vec2u(c.x,other);
            var dry=0u;
            // BANK_RAYS order is E W S N SE SW NE NW.
            if all(sides.zw==c.zw) && all(slants==sides.xyxy) {
                if all(sides.xy==across) {dry=select(0xa2u,0x51u,c.x==1u);}
                if all(sides.xy==along)  {dry=select(0x51u,0xa2u,c.x==1u);}
            }
            if all(sides.xy==c.xy) && all(slants==sides.zwwz) {
                if all(sides.zw==across) {dry=select(0xc8u,0x34u,c.x==1u);}
                if all(sides.zw==along)  {dry=select(0x34u,0xc8u,c.x==1u);}
            }
            (*hints).dry_rays=dry;
        }
    }
    let basin=select(max(max(adjacent.x,adjacent.y),max(adjacent.z,adjacent.w)),center&3u,water_bit(center)>0.);
    return Shore(center,basin,wet);
}

fn bank_weights(f:f32) -> vec3f {
    return vec3f(.5*(.5-f)*(.5-f),.75-f*f,.5*(.5+f)*(.5+f));
}

// Average four quarters of each coarse knot before interpolation. A single
// point at this scale would miss narrow channels and snap between terraces.
fn bank_field(anchor:vec2f, grid:vec2f, dx:vec2f, dy:vec2f, size:vec2i, center:u32) -> vec3f {
    let f=grid-round(grid);
    let origin=anchor+round(grid.x)*dx+round(grid.y)*dy;
    let wx=bank_weights(f.x);
    let wy=bank_weights(f.y);
    let gx=vec3f(f.x-.5,-2.*f.x,f.x+.5);
    let gy=vec3f(f.y-.5,-2.*f.y,f.y+.5);
    let diagonal=(dx+dy)*.25;
    let other=(dx-dy)*.25;
    var field=vec3f(0.);
    for (var y=0;y<3;y++) {
        var row=vec3f(0.);
        for (var x=0;x<3;x++) {
            let p=origin+f32(x-1)*dx+f32(y-1)*dy;
            row[x]=.25*(water_bit(shore_class(vec2i(floor(p-diagonal)),size,center))
                       +water_bit(shore_class(vec2i(floor(p+diagonal)),size,center))
                       +water_bit(shore_class(vec2i(floor(p-other)),size,center))
                       +water_bit(shore_class(vec2i(floor(p+other)),size,center)));
        }
        let water=dot(row,wx);
        field+=vec3f(water*wy[y],dot(row,gx)*wy[y],water*gy[y]);
    }
    return field;
}

// Straight reaches fitted to QWG cross sections, stopping before bends,
// lakes and sea mouths. Fit only the antialiasing band of each existing
// bank. Keep the QWG sample, class, navigation and coastal pigment intact.
fn cut_coverage(raw:Shore, ll:vec2f, a:vec2f, b:vec2f, radius:f32, mpp:f32) -> Shore {
    let metric=vec2f(cos(radians(ll.y)),1.)*111195.;
    let v=(b-a)*metric;
    let d=(ll-a)*metric;
    let t=clamp(dot(d,v)/dot(v,v),0.,1.);
    let edge=length(d-v*t)-radius;
    let aa=max(6.,.65*mpp/max(.5,view.chart_origin.z));
    let fade=smoothstep(0.,360.,min(t,1.-t)*length(v))*(1.-smoothstep(82.,125.,mpp))
        *(1.-smoothstep(65.,115.,abs(edge)));
    let coverage=1.-smoothstep(-aa,aa,edge);
    return Shore(raw.sample,raw.basin,mix(raw.wet,coverage,fade));
}
fn shore_paint_enabled(mpp:f32) -> bool {
    // The closest chart scale is 25.5 m/px, rounded to f32 in the view.
    return mpp>=25.49 && mpp<125. && view.viewport.w>.99 && view.map_style.y>.5
        && view.settings.y<1.5 && view.chart_origin.w<=.5 && view.water_clock!=0u;
}

// A pitched pixel can span both banks of an east-west reach. Only use
// nearby packed centres to budget the polygon queries. They contribute
// neither coverage nor pigment. Skip solid banks and marine contacts.
fn narrow_reach_candidate(at:vec2u) -> bool {
    let width=u32(view.viewport.x);
    let col=at.x/4u;
    if col<2u || col+2u>=width/4u || at.y==0u || at.y+1u>=u32(view.viewport.y) {return false;}
    let stride=(width+3u)/4u;
    let row=1u+at.y*stride+col;
    let words=vec4u(water_pixels[row-2u],water_pixels[row-1u],
                    water_pixels[row+1u],water_pixels[row+2u]);
    let low=vec4u(0x01010101u);
    let current=water_pixels[row];
    if any((words&low)!=low) || (current&low.x)!=low.x {return false;}
    let hits=countOneBits((words>>vec4u(1u))&low);
    let count=hits.x+hits.y+hits.z+hits.w+countOneBits((current>>1u)&low.x);
    if count>0u {return count<8u;}
    // A bend can leave every centre dry along this scanline. Include
    // diagonal neighbours across word boundaries only on that miss.
    let above=row-stride;
    let below=row+stride;
    let north=vec3u(water_pixels[above-1u],water_pixels[above],water_pixels[above+1u]);
    let south=vec3u(water_pixels[below-1u],water_pixels[below],water_pixels[below+1u]);
    if any((north&south&low.xyz)!=low.xyz) {return false;}
    let nearby=countOneBits(((north|south)>>vec3u(1u))&low.xyz);
    let columns=nearby.x+nearby.y+nearby.z;
    return columns>0u && columns<6u;
}

fn compressed_stream(mpp:f32) -> bool {
    return view.settings.y<.5 && view.road_layer.x==0u && view.chart_origin.w==0.
        && view.chart_origin.z<.94 && mpp<62. && mpp<94.*view.chart_origin.z;
}

// Refine only the colour of a mixed, resident pixel. Each rotated-grid
// point goes through the same inverse chart projection and QWG polygon
// test as the centre. Missing or fading data leave the old coverage intact.
fn footprint_shore(pixel:vec2f,raw:Shore,mpp:f32,hints:ptr<function,BankHints>,narrow:bool) -> Shore {
    let missed=raw.wet<=0.;
    if (missed && !narrow) || raw.wet>=1. || water_weight(raw.sample)<1. {return raw;}
    if missed {
        if (raw.sample&3u)!=1u || !narrow_reach_candidate(vec2u(pixel)) {return raw;}
    }
    var offsets=array<vec2f,4>(vec2f(-.125,-.375),vec2f(.375,-.125),
                               vec2f(.125,.375),vec2f(-.375,.125));
    var wet=0.;
    var same_class=true;
    var inland=true;
    for (var i=0u;i<4u;i++) {
        let sample=projected_water(pixel+offsets[i]);
        if water_weight(sample)<1. {return raw;}
        if missed && (sample&3u)==2u {return raw;}
        inland=inland && ((sample&3u)==1u || (sample&3u)==3u);
        same_class=same_class && (sample&3u)==(raw.sample&3u);
        wet+=water_bit(sample);
    }
    let tilt=1.-smoothstep(.72,.94,view.chart_origin.z);
    // A compressed channel can fall between dry pixel centres. Only
    // resident polygon hits inside this pixel contribute colour. No
    // neighbour may supply water across a gap or extend the QHL line.
    if narrow && compressed_stream(mpp) && inland && wet>0. && (*hints).dry_across
        && (raw.sample&3u)==1u && (missed || raw.basin==3u) {
        let gain=tilt*(1.-smoothstep(49.,62.,mpp))
            *(1.-smoothstep(75.,94.,mpp/max(.3,view.chart_origin.z)));
        (*hints).stream=gain*min(.49,.25*wet);
    }
    if missed {
        if wet<=0. || mpp>=36. || mpp>=52.*view.chart_origin.z {return raw;}
        let fade=(1.-smoothstep(28.,36.,mpp))*(1.-smoothstep(43.,52.,mpp/max(.3,view.chart_origin.z)));
        return Shore(raw.sample,3u,min(.49,.25*wet)*tilt*fade);
    }
    // The original centre owns the majority even on an isolated spit or
    // channel. Retain a little of the neighbour filter between quarter steps.
    let center=water_bit(raw.sample);
    let area=clamp(.25*wet,.51*center,.49+.51*center);
    let fade=1.-smoothstep(96.,125.,mpp);
    // On the geographic map keep the full centre-majority bank filter
    // when all four resident subpixels miss a single confirmed turn.
    let detail=select(.84,select(.50,0.,view.settings.y<.5),same_class && (*hints).corner);
    let resolved=mix(raw.wet,area,detail*fade);
    if same_class && (*hints).dry_rays!=0u && view.settings.y<.5 && view.road_layer.x==0u {
        // Restore only the pigment lost in the four-point refinement.
        (*hints).share=abs(raw.wet-resolved)*(1.-smoothstep(32.,62.,mpp));
    }
    return Shore(raw.sample,raw.basin,resolved);
}

fn screen_shore(pixel:vec2f,ll:vec2f,earth:vec3f) -> Shore {
    var hints:BankHints;
    var mixed=false;
    return canal_shore(bank_shore(pixel,ll,earth,false,&hints,&mixed),ll);
}

fn surface_shore(pixel:vec2f,ll:vec2f,earth:vec3f,paint:bool,ground:bool,hints:ptr<function,BankHints>) -> Shore {
    let mpp=view.viewport.z*EARTH;
    let refine=paint && shore_paint_enabled(mpp);
    var mixed=false;
    var raw=bank_shore(pixel,ll,earth,refine,hints,&mixed);
    if refine {
        let narrow=ground && mixed && view.settings.y<.5 && view.chart_origin.z<.94
            && ((mpp<36. && mpp<52.*view.chart_origin.z) || compressed_stream(mpp));
        let edge=footprint_shore(pixel,raw,mpp,hints,narrow);
        if raw.wet<=0. {return edge;}
        raw=edge;
    }
    let fitted=canal_shore(raw,ll);
    if fitted.wet!=raw.wet {
        (*hints).share=0.;
        (*hints).stream=0.;
    }
    return fitted;
}

fn canal_shore(raw:Shore,ll:vec2f) -> Shore {
    let mpp=view.viewport.z*EARTH;
    if mpp>=125. || raw.wet<=0. || raw.wet>=1. {return raw;}
    // Surveyed canal banks use a common metric capsule, with no geographic
    // clipping rectangles. Empty or distant tables have a zero segment count.
    let end=arrayLength(&city_water)-259205u;
    let count=city_water[end];
    var shore=raw;
    for(var i=0u;i<count;i++) {
        let k=end-6u*(i+1u);
        let basin=u32(bitcast<f32>(city_water[k+5u]));
        if basin!=0u && raw.basin!=basin {continue;}
        let a=bitcast<vec2f>(vec2u(city_water[k],city_water[k+1u]));
        let b=bitcast<vec2f>(vec2u(city_water[k+2u],city_water[k+3u]));
        let radius=bitcast<f32>(city_water[k+4u]);
        shore=cut_coverage(shore,ll,a,b,radius,mpp);
    }
    return shore;
}

fn bank_shore(pixel:vec2f,ll:vec2f,earth:vec3f,refine:bool,hints:ptr<function,BankHints>,
              mixed:ptr<function,bool>) -> Shore {
    let center=screen_water(pixel);
    if center==0u {return Shore(0u,0u,0.);}
    let size=vec2i(view.viewport.xy);
    let at=vec2i(pixel);
    let mpp=view.viewport.z*EARTH;
    let pitch=max(.3,view.chart_origin.z);
    let footprint=mpp/pitch;
    // Project a small geographic stencil into the existing QWG screen raster.
    // Its knots stay on the same ground as the camera pans or rotates.
    let parallel=length(earth.xz);
    let cell=vec2f(parallel,1.)*(PI*EARTH/(180.*4096.));
    let near=1.-smoothstep(.92,1.94,footprint/max(.01,cell.y));
    // Keep the mixed-cell test for pitched stream footprints beyond
    // the geographic stencil's range. Uniform cells still exit below.
    if near<=0. && !(refine && compressed_stream(mpp) && (center&3u)==1u) {
        return pixel_bank(at,size,center,hints);
    }
    // Uniform QWG cells are kilometres across. Away from their rim the
    // entire stencil agrees, including the one-pixel filter.
    let tile_grid=natural_uv(ll)*vec2f(256.,128.);
    let q=vec2f(fract(tile_grid.x),min(1.-fract(tile_grid.y),.99999994))*8.;
    let rim=min(fract(q),1.-fract(q))*vec2f(parallel,1.)*(PI*EARTH/1024.);
    if min(rim.x,rim.y)>200. {
        let tile=vec2u(tile_grid);
        let page=water_geometry[tile.y*256u+tile.x];
        if page<=3u || water_geometry[page+1u+u32(q.y)*8u+u32(q.x)]<=3u {
            return Shore(center,center&3u,water_bit(center));
        }
    }
    // The colour pass will resolve the actual footprint at a mixed edge.
    // It does not also need the coarse geographic reconstruction.
    if refine {
        // A mixed cell or a cell rim where the footprint may cross cells.
        *mixed=true;
        return pixel_bank(at,size,center,hints);
    }
    // All fragments in a patch project the same geographic knots to exactly
    // the same raster addresses, even when a knot lies on a pixel boundary.
    let origin_ll=round(ll*128.)/128.;
    let angle=radians(origin_ll);
    let east=vec3f(cos(angle.x),0.,-sin(angle.x));
    let up=vec3f(-east.z*cos(angle.y),sin(angle.y),east.x*cos(angle.y));
    let north=cross(up,east);
    let axes=mat3x3f(view.chart_east.xyz,view.chart_north.xyz,view.chart_forward.xyz);
    let site=up*axes;
    let r=length(site.xy);
    let arc_scale=select(1.,atan2(r,site.z)/max(r,1e-6),r>.001);
    let k=mix(1.,arc_scale,view.viewport.w);
    let dk=view.viewport.w*select(-1./3.,(arc_scale*site.z-1.)/max(r*r,.000001),r>.01);
    let screen=vec2f(1.,-pitch)/view.viewport.z;
    let anchor=view.chart_origin.xy+site.xy*k*screen;
    let e=east*axes;
    let n=north*axes;
    let step=radians(1./4096.);
    let dx=(e.xy*k+site.xy*(dk*e.z))*screen*(cos(angle.y)*step);
    let dy=(n.xy*k+site.xy*(dk*n.z))*screen*step;
    let grid=(ll-origin_ll)*4096.;
    let f=grid-round(grid);
    let wx=bank_weights(f.x);
    let wy=bank_weights(f.y);
    let gx=vec3f(f.x-.5,-2.*f.x,f.x+.5);
    let gy=vec3f(f.y-.5,-2.*f.y,f.y+.5);
    let origin=anchor+round(grid.x)*dx+round(grid.y)*dy;
    var field=0.;
    var gradient=vec2f(0.);
    var basin=center&3u;
    var classes=0u;
    for (var y=0;y<3;y++) {
        var row=vec3f(0.);
        for (var x=0;x<3;x++) {
            let pos=origin+f32(x-1)*dx+f32(y-1)*dy;
            let c=shore_class(vec2i(floor(pos)),size,center);
            row[x]=water_bit(c);
            classes|=1u<<u32(row[x]);
            basin=max(basin,c);
        }
        let weight=dot(row,wx);
        field+=weight*wy[y];
        gradient+=vec2f(dot(row,gx)*wy[y],weight*gy[y]);
    }
    let wet=water_bit(center);
    if classes==(1u<<u32(wet)) {return Shore(center,center&3u,wet);}
    // Combine the fields before resolving the contour, so each bank has
    // one edge. Opposing banks reduce the coarse gradient on narrow rivers.
    let native=pixel_shore(at,size,center);
    let span=select(vec2f(4.,2.),vec2f(4.,4.),basin==2u);
    let coarse=bank_field(anchor,grid/span,dx*span.x,dy*span.y,size,center);
    let broader=smoothstep(.14,.54,length(coarse.yz))
        *smoothstep(0.,.06,min(field,1.-field));
    let shape=mix(field,coarse.x,broader);
    let slope=mix(gradient,coarse.yz/span,broader);
    let width=clamp(select(.87,1.18,basin==2u)*length(slope/cell)*footprint,.024,.48);
    let contour=smoothstep(.5-width,.5+width,shape);
    let confidence=smoothstep(.08,.35,max(length(gradient),length(coarse.yz)));
    let strength=near*confidence*select(.54,.96,basin==2u);
    return Shore(center,select(max(basin,native.basin),center&3u,wet>0.),
                 mix(native.wet,contour,strength));
}

fn city_dry_fraction(ll:vec2f,shore:Shore) -> f32 {
    if water_weight(shore.sample)>=1. {return 1.-shore.wet;}
    return 1.-shore_coverage(shore,natural_surface(ll).a);
}

const QPK_SHELF=vec3f(215.,226.,229.)/255.;
const QPK_SEA=vec3f(.17,.32,.38);
const QPK_DEPTH=vec3f(.092,.128,.122);

// A filtered shelf texel can contain any point on the packed sea ramp.
// Project along the ice/sea segment and reject off-palette colours. The
// result is a pigment share, never a replacement for QWG coverage.
fn shelf_fraction(rgb:vec3f) -> f32 {
    let sea=QPK_SEA-.5*QPK_DEPTH;
    let delta=QPK_SHELF-sea;
    let share=clamp(dot(rgb-sea,delta)/dot(delta,delta),0.,1.);
    let error=distance(rgb,mix(sea,QPK_SHELF,share));
    return share*smoothstep(.10,.24,share)*(1.-smoothstep(.031,.066,error));
}

fn exposed_page_ground(page:NaturalPage, shelf_weight:f32, shelf_mass:ptr<function,f32>,
                       shelf_overlap:ptr<function,vec4f>) -> vec4f {
    // Rebuild the same bilinear QPK footprint from dry texels only. Sampling
    // already-filtered RGB pulls water pigment and distant land onto the bank.
    let position=page.texel-.5;
    let origin=vec2i(floor(position));
    let f=fract(position);
    var sum=vec4f(0.);
    var clean_dry=vec4f(0.);
    var page_shelf=0.;
    for (var y=0;y<2;y++) {
        for (var x=0;x<2;x++) {
            let texel=textureLoad(terrain_detail,page_origin(page.slot)+origin+vec2i(x,y),page.slot>>4u,0);
            let weight=select(1.-f.x,f.x,x==1)*select(1.-f.y,f.y,y==1);
            let excluded=smoothstep(.005,.12,texel.a);
            sum+=vec4f(texel.rgb,1.)*(weight*(1.-excluded));
            if shelf_weight>0. && texel.a<=.005 {clean_dry+=vec4f(texel.rgb,1.)*weight;}
            // The same footprint can contain a dry colour and a recorded
            // shelf. Count only nearly opaque wet taps on the shelf palette.
            // A mixed tap alone cannot establish either component's colour.
            if shelf_weight>0. && texel.a>.96 {
                let match_ice=1.-smoothstep(.015,.035,distance(texel.rgb,QPK_SHELF));
                page_shelf+=weight*texel.a*smoothstep(.96,.995,texel.a)*match_ice;
            }
        }
    }
    let dry=vec4f(sum.rgb/max(.00001,sum.a),smoothstep(0.,.65,sum.a));
    if page_shelf>0. {
        *shelf_mass+=shelf_weight*page_shelf;
        // A confident dry estimate can occupy the entire footprint even
        // though some of these same taps carry the recorded shelf. Only
        // replace the excess dry glacier weight, never a mixed tap's RGB.
        let excess=max(0.,dry.a+page_shelf-1.);
        if excess>0. && clean_dry.a>.00001 && view.settings.y<.5 && view.map_style.y>.5
            && view.chart_origin.w==0. && view.road_layer.x==0u {
            let glacier=clean_dry.rgb/clean_dry.a;
            let share=excess*shelf_weight*(clean_dry.a/sum.a)*dry_glacier_pigment(glacier);
            *shelf_overlap+=vec4f(QPK_SHELF-glacier,1.)*share;
        }
    }
    return dry;
}

// Alpha is the share for which neither dry QPK nor land cover supplied a class.
fn exposed_ground(ll:vec2f, fallback:vec3f, base:vec4f, check_shelf:bool,
                  shelf_mass:ptr<function,f32>, shelf_overlap:ptr<function,vec4f>) -> vec4f {
    let uv=natural_uv(ll);
    var ground=vec3f(0.);
    var remaining=1.;
    var observed=0.;
    for(var z=u32(view.map_style.z);z>0u;z-=1u) {
        let opacity=natural_lod_weight(z);
        if opacity<=0. {continue;}
        let page=natural_page(uv,z,false);
        let visible=remaining*page.coverage*opacity;
        if visible<=0. {continue;}
        let source=exposed_page_ground(page,select(0.,visible,check_shelf && z>=6u),shelf_mass,shelf_overlap);
        let weight=visible*source.a;
        ground+=source.rgb*weight;
        observed+=weight;
        remaining-=visible;
        if remaining<.0001 {break;}
    }
    if observed>=.9999 {return vec4f(ground,0.);}
    var missing=geographic_ground_tint(ll,fallback)*(1.-observed);
    // A partly wet footprint may have no completely dry tap. Recover
    // glacier albedo only from a resolved dry fraction with the recorded
    // hue. Keep measured cover and never amplify a tiny dry remainder.
    if missing.a>0. && base.a<.85 && natural_lod_weight(6u)>0. {
        let sea=QPK_SEA-.5*QPK_DEPTH;
        let dry=(base.rgb-sea*base.a)/(1.-base.a);
        let peak=max(max(dry.r,dry.b),dry.g);
        let match_glacier=dry_glacier_pigment(dry)*(1.-smoothstep(1.,1.10,peak));
        let weight=match_glacier*(1.-smoothstep(.55,.85,base.a))*natural_lod_weight(6u);
        let recovered=missing.a*weight;
        missing=vec4f(missing.rgb+(dry-fallback)*recovered,missing.a-recovered);
    }
    return vec4f(ground,0.)+missing;
}

struct WaterMetrics {
    land_near: f32,
    land_mid: f32,
    fetch: f32,
    sea_blend: f32,
    dry4: u32,
    dry14: u32,
    complete: bool,
};

const BANK_RAYS = array<vec2f, 8>(
        vec2f(1.,0.), vec2f(-1.,0.), vec2f(0.,1.), vec2f(0.,-1.),
        vec2f(.7071,.7071), vec2f(-.7071,.7071), vec2f(.7071,-.7071), vec2f(-.7071,-.7071)
    );

fn sample_water_metrics(pixel: vec2f, shore: Shore) -> WaterMetrics {
    var dirs = BANK_RAYS;
    var rot_dirs = array<vec2f, 8>(
        vec2f(.9239,.3827), vec2f(-.9239,-.3827), vec2f(-.3827,.9239), vec2f(.3827,-.9239),
        vec2f(.3827,.9239), vec2f(-.9239,.3827), vec2f(.9239,-.3827), vec2f(-.3827,-.9239)
    );
    var dry4 = 0u;
    var dry14 = 0u;
    var dry_near = 0.;
    var dry_mid = 0.;
    var dry_far = 0.;
    var wet_hits = select(0., 1., (shore.sample & 2u) != 0u);
    var marine_hits = select(0., 1., (shore.sample & 3u) == 2u);
    for (var i = 0u; i < 8u; i += 1u) {
        let s1 = screen_water(pixel + dirs[i] * 4.);
        if s1 != 0u {
            if (s1 & 2u) == 0u {
                dry_near += 1.;
                if (s1 & 3u) == 1u && water_weight(s1) >= water_weight(shore.sample) { dry4 |= 1u << i; }
            } else { wet_hits += 1.; if (s1 & 3u) == 2u { marine_hits += 1.; } }
        }
        let s2 = screen_water(pixel + dirs[i] * 14.);
        if s2 != 0u {
            if (s2 & 2u) == 0u {
                dry_mid += 1.;
                if (s2 & 3u) == 1u && water_weight(s2) >= water_weight(shore.sample) { dry14 |= 1u << i; }
            } else { wet_hits += 1.; if (s2 & 3u) == 2u { marine_hits += 1.; } }
        }
        let s3 = screen_water(pixel + rot_dirs[i] * 32.);
        if s3 != 0u {
            if (s3 & 2u) == 0u { dry_far += 1.; }
            else { wet_hits += 1.; if (s3 & 3u) == 2u { marine_hits += 1.; } }
        }
    }
    let land_near = dry_near * .125;
    let land_mid = dry_mid * .125;
    let land_far = dry_far * .125;
    let fetch = clamp(1. - (land_near * .35 + land_mid * .35 + land_far * .30), 0., 1.);
    let sea_blend = marine_hits / max(1., wet_hits);
    let complete=wet_hits+dry_near+dry_mid+dry_far==24.+water_bit(shore.sample);
    return WaterMetrics(land_near, land_mid, fetch, sea_blend, dry4, dry14,complete);
}

// Use the same wet votes on both sides of a river mouth. This controls
// pigment only. Sparse water hits across a bank carry little evidence.
fn channel_strength(shore:Shore, wm:WaterMetrics, mpp:f32) -> f32 {
    return water_weight(shore.sample)*(1.-smoothstep(164.,405.,mpp))
        *smoothstep(.10,.39,wm.fetch)*smoothstep(.35,.84,shore.wet);
}

fn channel_paint(shore:Shore, wm:WaterMetrics, mpp:f32, ice:f32) -> f32 {
    if (shore.sample&2u)==0u || mpp>=405. || ice>0. || view.settings.y>=.5
        || view.map_style.y<=.5 || view.road_layer.x!=0u || view.chart_origin.w!=0. {
        return 0.;
    }
    return channel_strength(shore,wm,mpp);
}

fn marine_paint(area:u32, share:f32, strength:f32) -> f32 {
    return mix(select(0.,1.,area==2u),smoothstep(.09,.91,share),strength);
}

// Invert the packed_ocean_color tint, not a measured depth. The same
// transfer curve applies on both sides of a resident QWG page boundary.
fn marine_ramp(shade:f32) -> vec3f {
    let blue=mix(vec3f(.143,.497,.512),vec3f(.088,.295,.409),smoothstep(.01,.48,shade));
    return mix(blue,vec3f(.057,.191,.316),smoothstep(.36,.97,shade));
}

fn shelf_marine(ll:vec2f, sea_blend:f32) -> bool {
    return ll.y<-60. && sea_blend>.5;
}

// A fully marine footprint contains two independent pigment axes. Remove
// the sea ramp from the ice axis before estimating the filtered shelf share.
// The remaining depth contribution belongs only to the open part of the tap.
fn shelf_sea_ink(sample:vec4f, detail:f32, sheltered:f32, river:vec3f) -> vec4f {
    let ice_axis=QPK_SHELF-QPK_SEA;
    let depth_axis=-QPK_DEPTH;
    let depth_scale=depth_axis/dot(depth_axis,depth_axis);
    let distinct=ice_axis-depth_axis*dot(ice_axis,depth_scale);
    let delta=sample.rgb-QPK_SEA;
    let share=clamp(dot(delta,distinct)/dot(ice_axis,distinct),0.,min(1.,detail));
    let ocean=1.-share;
    // A trace of dry pigment can project onto the shelf axis. Bound
    // its contribution before relaxing the full-alpha cutoff at a bank.
    let dry_error=max(0.,1.-sample.a)*dot(abs(distinct),vec3f(1.))/dot(ice_axis,distinct);
    let mixed=smoothstep(.012,.029,share-dry_error)*smoothstep(.016,.10,ocean);
    if mixed<=0. {return vec4f(0.);}
    let residual=delta-ice_axis*share;
    let contribution=clamp(dot(residual,depth_scale),0.,ocean);
    let error=length(residual-depth_axis*contribution);
    let confidence=mixed*(1.-smoothstep(.004,.012,error))*smoothstep(.995,.9999,sample.a);
    let water=mix(marine_ramp(contribution/ocean),river,sheltered);
    // Only the interior carries the opaque white reflection. In filtered
    // fringe samples the same sea tint shows through the ice pigment.
    let scattering=mix(.14,1.,smoothstep(.055,.72,share));
    let reflected=mix(water,QPK_SHELF,scattering);
    return vec4f(mix(water,reflected,share),confidence);
}

fn water_surface(ll:vec2f, shore:Shore, base:vec4f, detail:f32, ground:vec3f, depth:f32, pixel:vec2f,
                 ground_ice:ptr<function,f32>, missing_bank:ptr<function,f32>,
                 dry_bank:ptr<function,vec4f>, lake_pixel:bool, hints:BankHints,
                 pigment:ptr<function,vec4f>) -> vec4f {
    if view.water_clock==0u || view.chart_origin.w>.5 {return base;}
    let zoom=geographic_water_weight();
    if lake_pixel {return lake_ground(base);}
    if zoom<=0. {return base;}
    let area=shore.basin;
    let w=water_weight(shore.sample);
    let river=vec3f(.20,.38,.45);
    // At the wider pitch only the final ground pigment receives the
    // measured subpixel share. Keep dry relief, picking and route masks.
    if shore.wet==0. && base.a==0. {
        if hints.stream>0. { *pigment=vec4f(river,hints.stream); }
        return base;
    }
    let sea=mix(vec3f(.18,.37,.43),vec3f(.095,.25,.34),smoothstep(9.,240.,depth));
    let preserve=smoothstep(640.,2450.,view.viewport.z*EARTH)*smoothstep(.78,.94,base.a);
    let ice=smoothstep(52.,68.,abs(ll.y))
        *smoothstep(.46,.68,min(base.r,base.g))*smoothstep(.80,.98,base.a);
    var wm = WaterMetrics(0., 0., smoothstep(.35, .95, base.a), select(0., 1., area == 2u), 0u, 0u,false);
    if shore.sample != 0u {
        wm = sample_water_metrics(pixel, shore);
    }
    // The Antarctic QPK paints SCAR ADD shelves into marine samples while
    // keeping their water alpha. Nearby bright ground and lakes do not carry
    // that shelf pigment. Retain the generic ice tint only in raster fallback.
    let shelf_pigment=1.-smoothstep(.03,.14,distance(base.rgb,QPK_SHELF));
    let shelf_domain=shelf_marine(ll,wm.sea_blend);
    let shelf=select(0.,shelf_pigment
        *smoothstep(.93,.995,base.a),shelf_domain);
    let preserve_all=max(ice,max(shelf,preserve));
    let lake=vec3f(.15,.29,.36);
    let river_error=distance(base.rgb,river);
    let lake_error=distance(base.rgb,lake);
    let basin=max(1.-smoothstep(.012,.040,river_error),
                  (1.-smoothstep(.009,.027,lake_error))*(1.-smoothstep(5.,38.,depth)));
    let near=1.-smoothstep(820.,1650.,view.viewport.z*EARTH);
    let coastal=near*(1.-smoothstep(.001,.12,max(ice,shelf)));
    var raster=mix(sea,river,basin);
    var marine=sea;
    let channel=channel_paint(shore,wm,view.viewport.z*EARTH,max(ice,shelf));
    let marine_share=marine_paint(area,wm.sea_blend,channel);
    // At a missing page and during its handoff, a fully wet QPK texel
    // can still carry the same sea ramp as the resident open ocean.
    // Leave partial banks, measured depth and known inland water alone.
    let ramp_fallback=w<1. && base.a>=.9999 && depth==0. && max(ice,shelf)==0.
        && (shore.sample==0u || ((shore.sample&3u)==2u && shore.wet==1.
            && wm.sea_blend>=.96 && wm.fetch==1.));
    if (marine_share>0. || (shore.sample==0u && coastal>0.) || ramp_fallback) && preserve_all<1. {
        let origin=QPK_SEA;
        let axis=QPK_DEPTH;
        let projected=dot(origin-base.rgb,axis)/dot(axis,axis);
        let shade=clamp(projected,0.,1.);
        let deviation=length(base.rgb-(origin-axis*shade));
        // A coarse land/water texel can be entirely dry over a mapped
        // bay. Ease its unreliable colour toward the shallow end of the
        // ramp. Do not trace the QPK alpha contour in deep blue.
        let trust=smoothstep(.06,.98,base.a)*(1.-smoothstep(.018,.21,deviation));
        let exposed=clamp(.68*wm.fetch+.32*wm.sea_blend,0.,1.);
        let shoal=(.07+.13*smoothstep(12.,62.,abs(ll.y)))*(.58+.42*exposed);
        // The packed RGB is a coverage-weighted sum. A bright dry fraction
        // can drive the projection below zero even over deep water. Bound
        // the wet projection by the possible RGB range of the dry part.
        // At full water coverage the interval collapses to the original
        // ramp sample. At a mixed bank keep the supported shoal estimate.
        var wet_shade=shade;
        if base.a<1. && trust>0. {
            let dry_scale=(1.-base.a)/dot(axis,axis);
            let lower=projected-dry_scale*dot(origin,axis);
            let upper=projected+dry_scale*dot(vec3f(1.)-origin,axis);
            let bounded=clamp(clamp(shoal*base.a,lower,upper)/base.a,0.,1.);
            // The admissible interval spans most of the ramp after just
            // a few percent of dry colour. Ease into the bounded estimate
            // instead of tracing the first non-opaque texel of every bay.
            wet_shade=mix(bounded,shade,coastal*smoothstep(.80,1.,base.a));
        }
        let packed_tint=mix(shoal,wet_shade,trust);
        var local=marine_ramp(packed_tint);
        if (coastal>0. || ramp_fallback) && w<1. && area!=3u {
            // Missing pages retain the raster's original coverage. A lake
            // tint is close to the shallow marine ramp, so compare both
            // errors before accepting ocean pigment in the fallback.
            let advantage=min(lake_error,river_error)-deviation;
            let match_weight=smoothstep(-.002,.003,advantage);
            var tint_weight=coastal*trust*mix(1.,match_weight,basin);
            if ramp_fallback && coastal<1. {
                // Within this tolerance the resident clean and trust terms
                // are both one. Fade the extra share out before a lake tie.
                let ocean=(1.-smoothstep(.008,.016,deviation))*smoothstep(0.,.003,advantage);
                tint_weight+=(1.-coastal)*ocean;
            }
            raster=mix(raster,local,tint_weight);
        }
        // Land in the coarse colour footprint can hide the marine pigment
        // well beyond the QWG bank. Only there, recover packed_ocean_color
        // from the same Z7 relief that supplied it before the land blend.
        if (shore.sample&3u)==2u && base.a<.995 && coastal>0. && w>0.
            && view.settings.y<.5 && view.map_style.y>.5 && natural_lod_weight(7u)>0. {
            let mixed=(1.-smoothstep(.92,.995,base.a))*smoothstep(.72,1.,wm.sea_blend);
            let weight=mixed*coastal*natural_lod_weight(7u)*(1.-smoothstep(96.,195.,view.viewport.z*EARTH));
            if weight>0. {
                let page=landscape_page(ll,7u,true);
                if page.slot>=0 && page.fade>0. {
                    let z=landscape_elevation(page,vec2f(0.));
                    // A dry DEM sample supplies no sea tint. Leave the
                    // fallback, handed-off pages and shore coverage alone.
                    let confidence=page.fade*(1.-smoothstep(-6.,0.,z));
                    let tint=pow(clamp(-z/5100.,0.,1.),.43);
                    local=marine_ramp(mix(packed_tint,tint,weight*confidence));
                }
            }
        }
        if coastal>=1. {
            marine=local;
        } else {
            let clean=smoothstep(.74,.99,base.a)*(1.-smoothstep(.016,.058,deviation));
            let support=clean*smoothstep(.45,.96,wm.sea_blend);
            marine=mix(mix(sea,marine_ramp(shade),support),local,coastal);
        }
    }
    let fallback=mix(base.rgb,mix(raster,base.rgb,preserve_all),zoom*smoothstep(.15,.92,base.a));
    // Soften the pigment boundary without widening the DEM lookup or
    // lending coverage to either basin. Pure inland water keeps its ink.
    marine=mix(sea,marine,marine_share);
    let open_sea=coastal*wm.sea_blend*marine_share;
    let inland_mix=clamp((1.-wm.fetch)*mix(.55,.13,open_sea)+(1.-wm.sea_blend)*.20,0.,1.);
    var water_ink=mix(mix(marine,river,inland_mix),base.rgb,preserve_all);
    // Do not fit a third (land) colour or borrow QWG coverage for ice.
    // Keep the marine exposure independent of the mixed pixel's brightness.
    if shelf_domain && detail>0. && base.a>.995 && shore.wet==1.
        && (shore.sample&3u)==2u && area==2u && preserve<1. {
        let sheltered=clamp((1.-wm.fetch)*mix(.55,.13,near*wm.sea_blend)+(1.-wm.sea_blend)*.20,0.,1.);
        let split=shelf_sea_ink(base,detail,sheltered,river);
        water_ink=mix(water_ink,split.rgb,split.a*(1.-preserve)*smoothstep(.67,.98,wm.sea_blend));
    }
    let ink=mix(fallback,water_ink,zoom);
    var resolved=vec4f(ink,1.);
    if w>0. && shore.wet<1. {
        var bank=base.rgb;
        if base.a>0. {
            // Use the filtered shelf colour. Inverting the marine ramp per
            // texel mistakes partially dry colours for patches of ice.
            var support=shelf_pigment;
            // The shelf overlay exists at the two detailed levels. Only
            // a water-dominated footprint can expose the ice/sea segment.
            // A mixed dry texel has a third, unknown hue.
            if base.a>.90 && natural_lod_weight(6u)>0. && support<1. {
                let shelf_share=shelf_fraction(base.rgb)*smoothstep(.90,.995,base.a);
                support=max(support,shelf_share*natural_lod_weight(6u));
            }
            var exposed:vec4f;
            var parent_dry=0.;
            var shelf_overlap=vec4f(0.);
            if base.a>=.99 {
                // Dry taps below 1% have negligible weight after filtering.
                // Only the two detailed levels carry the shelf overlay.
                exposed=geographic_ground_tint(ll,ground);
                let fine_share=natural_lod_weight(7u)*smoothstep(.99,1.,base.a);
                if exposed.a>0. && support<1. && fine_share>0. {
                    let uv=natural_uv(ll);
                    let fine=natural_page(uv,7u,false);
                    if fine.coverage>0. {
                        let parent=natural_page(uv,6u,false);
                        if parent.coverage>0. {
                            let coarse=natural_page_sample(parent,vec2f(0.));
                            let match_ice=1.-smoothstep(.025,.065,distance(coarse.rgb,QPK_SHELF));
                            let evidence=match_ice*smoothstep(.96,.995,coarse.a);
                            let resident=parent.coverage*fine.coverage*fine_share;
                            support=max(support,evidence*resident);
                            // A resident parent can also have actual dry
                            // albedo at this point. Carry it only in the
                            // unassigned part, outside the shelf overlay.
                            parent_dry=(1.-smoothstep(.001,.035,coarse.a))*resident;
                            exposed=vec4f(exposed.rgb+(coarse.rgb-ground)*(exposed.a*parent_dry*(1.-support)),exposed.a);
                        }
                    }
                }
            } else {
                var shelf_mass=0.;
                let check_shelf=w>=1. && (shore.sample&3u)==1u && area!=3u
                    && detail>0. && base.a>.05;
                exposed=exposed_ground(ll,ground,base,check_shelf,&shelf_mass,&shelf_overlap);
                shelf_overlap*=smoothstep(.05,.24,base.a);
                if shelf_mass>0. && exposed.a>0. {
                    // Compare like fractions: the wet share includes all
                    // visible levels, but only the detailed taps can vote.
                    // Fade out before the whole-wet fast path takes over.
                    let fraction=min(1.,shelf_mass/base.a);
                    let mixed=smoothstep(.05,.24,base.a)*(1.-smoothstep(.96,.99,base.a));
                    support=max(support,fraction*mixed);
                }
                // The refined QPK replaced the wet contribution, leaving
                // dry pigment in the same RGB. Test the remaining colour
                // against the recorded shelf, without inferring ice from
                // a blue sea ramp or reclassifying the observed dry share.
                if exposed.a>0. && exposed.a<1. && base.a>.5 {
                    let residual=base.rgb-mix(exposed.rgb,QPK_SHELF,base.a);
                    let match_ice=1.-smoothstep(.024,.069,length(residual));
                    let observed=1.-smoothstep(.60,1.,exposed.a);
                    support=max(support,match_ice*observed*smoothstep(.50,.83,base.a));
                }
            }
            let recovered=exposed.a*support;
            // These corrections occupy disjoint shares. The first replaces
            // the fallback, the second subtracts the excess dry pigment.
            bank=exposed.rgb+(QPK_SHELF-ground)*recovered+shelf_overlap.rgb;
            *ground_ice=min(1.,recovered+shelf_overlap.a)*w;
            // The parent supplies dry pigment only outside the restored shelf.
            // This share belongs to the dry component before coverage blending.
            if w>=1. && shore.wet<.65 {
                *missing_bank=exposed.a*(1.-support)*(1.-parent_dry);
            }
        }
        if w>=1. && shore.wet>0. && shore.wet<.65 {
            *dry_bank=vec4f(bank,1.);
        }
        resolved=vec4f(mix(bank,ink,shore.wet),shore.wet);
        if hints.stream>0. && preserve_all==0. && wm.complete && wm.sea_blend==0.
            && (wm.dry4&12u)==12u {
            // The lit bank already contains part of this narrow wash.
            // Restore the missing fraction and retain a little river hue
            // through the final terrain pass on the partially wet side.
            let remaining=max(0.,hints.stream-shore.wet);
            *pigment=vec4f(ink,(remaining+.42*min(hints.stream,shore.wet))/(1.-shore.wet));
        }
        if hints.share>0. && w>=1. && preserve_all==0. && wm.complete && wm.sea_blend==1. {
            // Require the same open half-plane four pixels away. Exclude
            // short spits and nearby opposing banks along the normal.
            let tangent=select(3u,12u,(hints.dry_rays&3u)!=0u);
            let normal=15u^tangent;
            let dry_center=(shore.sample&3u)==1u;
            let expected=hints.dry_rays|select(0u,tangent,dry_center);
            if wm.dry4==expected && (wm.dry14&normal)==(expected&normal) {
                *pigment=vec4f(select(bank,ink,dry_center),hints.share/max(shore.wet,1.-shore.wet));
            }
        }
    }
    if w>=1. {return resolved;}

    if (shore.sample&3u)==3u && view.viewport.z*EARTH>=625. {
        return mix(lake_ground(base),resolved,w);
    }
    return mix(vec4f(fallback,base.a),resolved,w);
}

// Each lattice vertex owns one rotated, translated copy of the source.
// Neighbouring triangles share the two copies on their common edge.
fn material_tap(vertex:vec2i, offset:vec2f, mip:f32, weight:f32) -> vec4f {
    let key=bitcast<u32>(vertex.x)*116831u+bitcast<u32>(vertex.y)*24571u;
    let bits=landscape_word(key)>>8u;
    let angle=f32(bits&31u)*(2.*PI/32.);
    let axis=vec2f(cos(angle),sin(angle));
    let phase=vec2f(f32((bits>>5u)&127u),f32((bits>>12u)&127u))/128.;
    let bias=mix(-.48,.56,f32(bits>>19u)/31.);
    let local=vec2f(offset.x+.5*offset.y,.8660254*offset.y)*1.73;
    let uv=mat2x2f(axis,vec2f(-axis.y,axis.x))*local*exp2(bias)+phase;
    return vec4f(uv,max(0.,mip+bias),weight);
}

fn material_triangle(uv:vec2f, mip:f32) -> mat3x4f {
    let grid=vec2f(uv.x-.5773503*uv.y,1.1547005*uv.y)/1.73;
    let cell=vec2i(floor(grid));
    let f=fract(grid);
    let upper=f.x+f.y>1.;
    let corner=select(vec2i(0),vec2i(1),upper);
    let bary=vec3f(abs(1.-f.x-f.y),select(f.x,1.-f.y,upper),select(f.y,1.-f.x,upper));
    let squared=bary*bary;
    let w=squared/dot(squared,vec3f(1.));
    return mat3x4f(material_tap(cell+corner,f-vec2f(corner),mip,w.x),
        material_tap(cell+vec2i(1,0),f-vec2f(1.,0.),mip,w.y),
        material_tap(cell+vec2i(0,1),f-vec2f(0.,1.),mip,w.z));
}

fn stochastic_surface(tex:texture_2d<f32>, uv:vec2f, mip:f32) -> vec4f {
    let t=material_triangle(uv,mip);
    return textureSampleLevel(tex,land_repeat,t[0].xy,t[0].z)*t[0].w
        +textureSampleLevel(tex,land_repeat,t[1].xy,t[1].z)*t[1].w
        +textureSampleLevel(tex,land_repeat,t[2].xy,t[2].z)*t[2].w;
}
fn landscape_word(seed: u32) -> u32 {
    let state = seed * 747796405u + 2891336453u;
    let word = ((state >> ((state >> 28u) + 4u)) ^ state) * 277803737u;
    return (word >> 22u) ^ word;
}

fn landscape_random(seed: u32) -> f32 {
    return f32(landscape_word(seed) >> 8u) / 16777216.;
}

fn ground_gradient_word(word:u32, offset:vec3f) -> f32 {
    // The high four bits select the gradient directly.
    let code = word >> 28u;
    let u = select(offset.y,offset.x,code<8u);
    let v = select(select(offset.z,offset.x,(code&13u)==12u),offset.y,code<4u);
    return select(-u,u,(code&1u)==0u) + select(-v,v,(code&2u)==0u);
}

fn ground_gradient(key: u32, offset: vec3f) -> f32 {
    return ground_gradient_word(landscape_word(key),offset);
}

fn ground_field(point: vec3f) -> f32 {
    return shifted_field(point,vec3i(0));
}

fn shifted_field(point: vec3f, origin:vec3i) -> f32 {
    let cell = bitcast<vec3u>(vec3i(floor(point))+origin);
    let f = fract(point);
    let t = f*f*f*(f*(6.*f-15.)+10.);
    let dx = 116831u;
    let dy = 24571u;
    let dz = 141937u;
    let key = cell.x*dx + cell.y*dy + cell.z*dz;
    // Interpolate all four X edges with one copy of the gradient code.
    var edges:vec4f;
    for (var i=0u; i<4u; i++) {
        let y=i&1u;
        let z=i>>1u;
        let start=key+y*dy+z*dz;
        let delta=f-vec3f(0.,f32(y),f32(z));
        edges[i]=mix(ground_gradient(start,delta),ground_gradient(start+dx,delta-vec3f(1.,0.,0.)),t.x);
    }
    return mix(mix(edges.x,edges.y,t.y),mix(edges.z,edges.w,t.y),t.z);
}

fn sediment_structure(earth:vec3f, footprint:f32) -> vec2f {
    // Broad soil and vegetation patches remain visible at Z5. The finer
    // deposits use the same world coordinates and fade before they alias.
    let p=earth*(EARTH/11600.);
    let drift=ground_field(p*vec3f(.94,1.25,.80));
    var grain=0.;
    if footprint<130. {
        let local=p*vec3f(36.,46.,17.)+vec3f(3.7,12.1,6.3)+drift*.91;
        grain=ground_field(local)*(1.-smoothstep(44.,130.,footprint));
    }
    return vec2f(drift*(1.-smoothstep(1250.,LAND_MATERIAL_MPP,footprint)),grain);
}
fn land_chroma(rgb:vec3f) -> vec2f {
    return vec2f(rgb.g-rgb.r,rgb.r+rgb.g-2.*rgb.b)/max(.001,rgb.r+rgb.g+rgb.b);
}
fn land_palette_weight(chroma:vec2f, reference:vec3f, radius:f32) -> f32 {
    return 1.-smoothstep(.008,radius,distance(chroma,land_chroma(reference)));
}
fn ground_material_weight(water: f32, mpp: f32) -> f32 {
    // A fully resident Z6 cover page still shares colour with the QPK.
    // Its resolved palette takes over gradually through Z7.
    let detail=1.-smoothstep(log2(230.),log2(LAND_MATERIAL_MPP),log2(mpp));
    return detail*(1.-smoothstep(.04,.65,water));
}

fn ground_temperature(color:vec3f,earth:vec3f,water:f32,mpp:f32,damp:f32,grade:f32) -> vec3f {
    if water>.001 || mpp>=62.5 {return color;}
    // Keep broad air colour distinct from the much shorter, directional
    // impasto. A bright snowfield cannot carry a full warm/cool soil shift.
    let broad=ground_field(earth.zxy*(EARTH/13900.));
    let drift=ground_field(earth*(EARTH/5340.)+broad*.47);
    let warmth=clamp(.86*broad+.45*drift+.27*(.45-damp)+.14*grade,-1.,1.);
    let snow=smoothstep(.52,.8,min(color.r,color.b));
    let shift=vec3f(1.,.28,-.67)*warmth*mix(mix(.034,.051,grade),.012,snow);
    return color*(1.+shift*(1.-smoothstep(25.5,62.5,mpp)));
}

fn land_pigment(color:vec3f, earth:vec3f, water:f32, mpp:f32) -> vec3f {
    // Use the rendered cover hue so soil, forest and shaded relief retain
    // their boundaries while the parent and child pages share this detail.
    let dry=1.-smoothstep(.01,.28,water);
    let chroma=land_chroma(color);
    let cover=smoothstep(.04,.19,chroma.y)*(1.-smoothstep(.10,.27,-chroma.x));
    // Earth-fixed speckle and temperature drift need no new sampler,
    // page or time input. Exclude wet pixels before changing the palette.
    var ground=color;
    if water<=.001 && mpp<62.5 && map_theme().realistic>.5 {
        // Unit sphere coordinates avoid the longitude seam. Only the fine
        // octave rolls off when a pixel covers more than one seed.
        let metres=earth*EARTH;
        let cell=floor(metres/28.);
        let sub=floor(metres/9.);
        let close=1.-smoothstep(25.5,62.5,mpp);
        let coarse=hash(cell.xy+cell.z*vec2f(.37,.69))-.5;
        let fine=hash(sub.yz+sub.x*vec2f(.71,.41))-.5;
        let grain=(.015*coarse+.006*fine*close)*close;
        ground=color+grain;
    }
    let amount=dry*cover*(1.-smoothstep(2300.,5400.,mpp));
    if amount<=.001 {return ground;}
    let luma=dot(color,vec3f(.24,.65,.11));
    var tone=(color-vec3f(luma))*.17;
    let p=earth*(EARTH/6540.);
    if mpp<720. {
        let soil=ground_field(p)*.72
            +ground_field(p.zxy*3.17+vec3f(3.2,1.7,6.8))*.28*(1.-smoothstep(82.,290.,mpp));
        tone+=soil*vec3f(.055,.045,.036)*(1.-smoothstep(240.,720.,mpp));
    }
    return clamp(ground+tone*amount,vec3f(0.),vec3f(1.));
}

const BIOME_FOREST_BROADLEAF:i32=0;
const BIOME_FOREST_CONIFER:i32=1;
const BIOME_RAINFOREST:i32=2;
const BIOME_MEADOW:i32=3;
const BIOME_SHRUB_STEPPE:i32=4;
const BIOME_FARMLAND:i32=5;
const BIOME_HILL_EARTH:i32=6;
const BIOME_STEEP_ROCK:i32=7;
const BIOME_TALUS_GRAVEL:i32=8;
const BIOME_MARSH_WET:i32=9;
const BIOME_SAND_DUNE:i32=10;
const BIOME_TUNDRA:i32=11;
const BIOME_SNOW:i32=12;
const BIOME_URBAN:i32=13;

const GRASS:i32=BIOME_MEADOW;
const SOIL:i32=BIOME_HILL_EARTH;
const FIELD:i32=BIOME_FARMLAND;
const WOODLAND:i32=BIOME_FOREST_BROADLEAF;
const ROCK:i32=BIOME_STEEP_ROCK;
const SAND:i32=BIOME_SAND_DUNE;
const SNOW:i32=BIOME_SNOW;
const DIRT_ROAD:i32=BIOME_HILL_EARTH;
const GRAVEL:i32=BIOME_TALUS_GRAVEL;
const SETTS:i32=BIOME_URBAN;

fn painted_material(earth:vec3f, mpp:f32, layer:i32, period:f32) -> vec3f {
    var p=earth*(EARTH/period);
    var filter_width=1.35;
    if layer!=BIOME_URBAN && layer!=BIOME_TALUS_GRAVEL {
        // Bend the brush strokes in two independent directions before the
        // plane blend. Every cover layer keeps its own physical brush size.
        let drift=ground_field(p*.39);
        let curl=ground_field(p.zxy*.73+vec3f(3.1,7.9,1.7));
        p+=vec3f(.94,-.77,.61)*drift+vec3f(-.52,.83,1.13)*curl;
        filter_width=1.75;
    }
    let mip=log2(max(1.,filter_width*mpp*f32(textureDimensions(surface_art).x)/period));
    let plane=abs(earth);
    let dominant=max(plane.x,max(plane.y,plane.z));
    let weight=smoothstep(vec3f(dominant-.18),vec3f(dominant),plane);
    var art=vec3f(0.);
    if weight.x>.001 {art+=textureSampleLevel(surface_art,land_repeat,p.zy,layer,mip).rgb*weight.x;}
    if weight.y>.001 {art+=textureSampleLevel(surface_art,land_repeat,p.xz,layer,mip).rgb*weight.y;}
    if weight.z>.001 {art+=textureSampleLevel(surface_art,land_repeat,p.xy,layer,mip).rgb*weight.z;}
    return art/dot(weight,vec3f(1.));
}

struct PbrSample {
    albedo: vec3f,
    height: f32,
    normal_xy: vec2f,
    roughness: f32,
    ao: f32,
};

fn pbr_at(uv: vec2f, layer: i32, metres_per_uv: f32, mpp: f32) -> PbrSample {
    // Explicit footprint keeps array samples valid in biome/projection branches.
    let lod = log2(max(1.,mpp * f32(textureDimensions(surface_art).x) / metres_per_uv));
    let mip = clamp(lod,0.,f32(textureNumLevels(surface_art)-1u));
    let detail_lod = log2(max(1.,mpp * f32(textureDimensions(terrain_pbr).x) / metres_per_uv));
    let detail_mip = clamp(detail_lod,0.,f32(textureNumLevels(terrain_pbr)-1u));
    let a = textureSampleLevel(surface_art,land_repeat,uv,layer,mip);
    let b = textureSampleLevel(terrain_pbr,land_repeat,uv,layer,detail_mip);
    // Mip averaging is already the band limit. Remove the 8-bit midpoint
    // bias so the neutral fallback never looks like a tilted normal map.
    let n = (b.rg - vec2f(128./255.)) * 2.;
    return PbrSample(a.rgb,a.a,n,b.b,b.a);
}

fn sample_pbr_plane(uv: vec2f, layer: i32, period: f32, mpp: f32, broad_mix: f32) -> PbrSample {
    // Both fields remain fixed on the Earth. Only their weights change as
    // the footprint grows; interpolating UV frequency would make land swim.
    var a = PbrSample(vec3f(0.),0.,vec2f(0.),0.,0.);
    var b = a;
    if broad_mix < 1. { a = pbr_at(uv,layer,period,mpp); }
    if broad_mix > 0. {
        let rotation = mat2x2f(vec2f(.7986355,-.6018150),vec2f(.6018150,.7986355));
        b = pbr_at(rotation * uv / 3.29 + vec2f(.37,.71),layer,period * 3.29,mpp);
        b.normal_xy = transpose(rotation) * b.normal_xy;
    }
    return PbrSample(mix(a.albedo,b.albedo,broad_mix),mix(a.height,b.height,broad_mix),
        mix(a.normal_xy,b.normal_xy,broad_mix),mix(a.roughness,b.roughness,broad_mix),mix(a.ao,b.ao,broad_mix));
}

fn sample_pbr_layer(earth: vec3f, mpp: f32, layer: i32, period: f32) -> PbrSample {
    // Nonrepeating, low-frequency displacement breaks planar repeats without
    // making a new tile boundary. The same world field drives all projections.
    let grain = ground_field(earth * (EARTH / 1890.) + vec3f(7.1,2.3,4.7));
    let drift = ground_field(earth.zxy * (EARTH / 5770.) + vec3f(2.1,5.7,8.9));
    let p = earth * (EARTH / period) + grain * vec3f(.73,-.62,.49)
        + drift * vec3f(-.38,.81,.59);
    let coarse_share = smoothstep(log2(period / 84.),log2(period / 12.),log2(max(1.,mpp)));
    let variation = .18 + .36 * smoothstep(-.43,.43,grain + drift * .53);
    let broad_mix = mix(variation,1.,coarse_share);
    let plane = abs(earth);
    let dom = max(plane.x,max(plane.y,plane.z));
    let pw = smoothstep(vec3f(dom - .23),vec3f(dom),plane);
    let wsum = dot(pw,vec3f(1.));
    var albedo = vec3f(0.);
    var height = 0.;
    var world_normal = vec3f(0.);
    var rough = 0.;
    var ao = 0.;
    let uv=mat3x2f(p.zy+vec2f(.16,.39),p.xz+vec2f(.82,.33),p.xy+vec2f(.37,.68));
    for (var i=0u;i<3u;i++) {
        if pw[i]<=0. {continue;}
        let s=sample_pbr_plane(uv[i],layer,period,mpp,broad_mix);
        let w=pw[i]/wsum;
        let n=s.normal_xy;
        let normals=mat3x3f(vec3f(0.,n.y,n.x),vec3f(n.x,0.,n.y),vec3f(n,0.));
        albedo+=s.albedo*w;
        height+=s.height*w;
        world_normal+=normals[i]*w;
        rough+=s.roughness*w;
        ao+=s.ao*w;
    }
    let normal_fade = 1. - smoothstep(260.,1800.,mpp);
    // The UV normal gradient of each projection has different world axes.
    // Blend in one frame before expressing the result in local east/north.
    // A geographic tangent becomes singular at a pole; regularizing its
    // length continuously avoids either choosing a meridian or dividing by 0.
    let east = vec3f(earth.z,0.,-earth.x) / max(.0001,length(earth.xz));
    let north = cross(earth,east);
    let nxy = vec2f(dot(world_normal,east),dot(world_normal,north));
    return PbrSample(albedo,height,nxy * normal_fade,rough,ao);
}

fn natural_overview_pbr(terrain:vec4f, ll:vec2f, earth:vec3f, footprint:f32) -> vec3f {
    let base = terrain.rgb;
    let land = 1. - smoothstep(.02,.42,terrain.a);
    let fade = (1. - smoothstep(460.,LAND_MATERIAL_MPP,footprint)) * land;
    if fade <= 0. || all(base == vec3f(1.,0.,1.)) { return base; }
    let snow_keep = smoothstep(.66,.88,min(base.r,min(base.g,base.b)));
    let sample = sample_pbr_layer(earth,footprint,BIOME_HILL_EARTH,3800.);
    let theme = map_theme();
    let broad = ground_field(earth * (EARTH / 5700.));
    let painted = (sample.height - .5) * .24 + broad * .14;
    let n_light = clamp(dot(normalize(vec3f(sample.normal_xy * .70,1.)),
        vec3f(-.59,.54,.60)) - .60,-.24,.24);
    let scanned = (sample.height - .5) * .10 + n_light * .50;
    let grain = 1. + mix(painted,scanned,theme.realistic) * fade * (1. - snow_keep * .70);
    let cavity = mix(1.,sample.ao,theme.realistic * .34 * fade);
    return clamp(base * grain * cavity,vec3f(0.),vec3f(1.));
}

fn close_terrain(ll:vec2f,footprint:f32,base:vec4f) -> vec4f {
    let weight=view.close_sample.x*(1.-smoothstep(460.,LAND_DETAIL_MPP,footprint));
    if weight<=0. || all(base.rgb==vec3f(1.,0.,1.)) {return base;}
    let span=close_extent.zw-close_extent.xy;
    let middle=(close_extent.x+close_extent.z)*.5;
    let delta=ll.x-middle;
    let lon=middle+delta-360.*floor((delta+180.)/360.);
    let uv=vec2f(lon-close_extent.x,close_extent.w-ll.y)/span;
    let survey=view.close_sample.z>.5;
    let distance=min(uv,1.-uv);
    let coverage=smoothstep(0.,.14,distance.x)*smoothstep(0.,.14,distance.y);
    if coverage<=0. {return base;}
    let latitude_scale=cos(radians((close_extent.y+close_extent.w)*.5));
    let span_metres=span*111195.*vec2f(latitude_scale,1.);
    let source_spacing=span_metres/vec2f(textureDimensions(close_surface));
    let lod=log2(max(1.,footprint/min(source_spacing.x,source_spacing.y)));
    let sample=textureSampleLevel(close_surface,linear,uv,lod);
    if survey {
        // RGB stores surveyed water, forest and cropland area, premultiplied
        // by the valid survey coverage. Outside the mapped area use the QPK.
        let surveyed=clamp((sample.a-.02)/.98,0.,1.);
        let fractions=clamp(sample.rgb/max(sample.a,.02),vec3f(0.),vec3f(1.));
        let occupied=fractions/max(1.,dot(fractions,vec3f(1.)));
        // The survey footprint also limits the separate river line overlay.
        let edge=distance*span_metres;
        let crop=smoothstep(0.,400.,min(edge.x,edge.y));
        if base.a<0. {return vec4f(base.rgb,mix(base.a,occupied.r,surveyed*weight*crop));}
        let other=max(0.,1.-dot(occupied,vec3f(1.)));
        let crop_ink=vec3f(.57,.54,.36);
        let crop_surface=fields_1900(crop_ink,ll,landscape_world(ll),footprint,0.,occupied.b);
        let dry=1.-occupied.r;
        let surface=(other*vec3f(.43,.51,.33)
            +occupied.g*vec3f(.255,.41,.31)
            +occupied.b*crop_surface)/max(.001,dry);
        let blend=surveyed*weight*crop*dry*(1.-base.a);
        return vec4f(mix(base.rgb,surface,blend),base.a);
    }
    // All material packs are residual detail over the global color and
    // authoritative water coverage; no old whole-region RGB replacement.
    let reference=textureSampleLevel(close_surface,linear,uv,3.);
    let land=1.-smoothstep(.02,.50,max(max(base.a,sample.a),reference.a));
    let detail=clamp(sample.rgb-reference.rgb,vec3f(-.13),vec3f(.13));
    return vec4f(clamp(base.rgb+detail*(weight*coverage*land),vec3f(0.),vec3f(1.)),base.a);
}

fn water_packets(point:vec3f, planes:vec3f, footprint:f32, period:f32, channel:u32) -> f32 {
    let p=point/period;
    let mip=log2(footprint*f32(textureDimensions(ocean_material).x)/period);
    let x=stochastic_surface(ocean_material,p.zy+vec2f(.16,.39),mip);
    let y=stochastic_surface(ocean_material,p.zx+vec2f(.82,.33),mip);
    let z=stochastic_surface(ocean_material,p.yx+vec2f(.37,.68),mip);
    return dot(vec3f(x[channel],y[channel],z[channel])-.5,planes);
}

// Invert the existing 4/14 px dry-hit masks into a truncated metric
// distance field. Only coastal pixels march, and each dry ray already has
// a known bracket. A missing QWG sample, lake or viewport edge is not land.
fn bank_distance(pixel:vec2f, shore:Shore, wm:WaterMetrics, mpp:f32) -> f32 {
    let pitch=max(.3,view.chart_origin.z);
    var metres=select(1e5,.5*mpp,shore.wet<.999);
    var rays=BANK_RAYS;
    var hits=select(wm.dry14,wm.dry4,wm.dry4!=0u);
    for (; hits!=0u; hits=hits & (hits-1u)) {
        let ray=rays[firstTrailingBit(hits)];
        var lo=0u;
        var hi=select(14u,4u,wm.dry4!=0u);
        for (var j=0u; j<4u && hi-lo>1u; j++) {
            let mid=(lo+hi)/2u;
            let s=screen_water(pixel+ray*f32(mid));
            if (s&3u)==1u && water_weight(s)>=water_weight(shore.sample) {
                hi=mid;
            } else {
                lo=mid;
            }
        }
        // Midpoint of the two *sampled texels*, not the ray parameter:
        // diagonal rays may visit the same texel more than once.
        let bank=.5*(round(ray*f32(lo))+round(ray*f32(hi)));
        metres=min(metres,length(bank*vec2f(mpp,mpp/pitch)));
    }
    return metres;
}

// xy = optical shelf and surf coverage. Retain the same swell and
// normalised bank distance in zw to shade both faces of the shallows.
struct CoastalProfile {
    band:vec4f,
    breaker:f32,
}

fn coastal_profile(world:vec3f, pixel:vec2f, shore:Shore, wm:WaterMetrics, mpp:f32) -> CoastalProfile {
    if (shore.sample&3u)!=2u || mpp>=820. || (wm.dry4==0u && wm.dry14==0u && shore.wet>=.999) {
        return CoastalProfile(vec4f(0.),0.);
    }
    let distance_m=bank_distance(pixel,shore,wm,mpp);
    let sea=water_weight(shore.sample)*smoothstep(.20,.94,shore.wet);
    // A sheltered bank can still reflect across a quiet bay. Keep the
    // breaking front separate from the wider, still fringe.
    let swell=ground_field(world.zxy*(EARTH/1260.));
    let exposure=smoothstep(.13,.9,wm.fetch+.36*swell);
    let shelf_width=min(12.*mpp,365.+3.*mpp)*mix(.65,1.,exposure);
    let across=smoothstep(0.,shelf_width,distance_m);
    let shelf=sea*(1.-across)*(1.-smoothstep(155.,820.,mpp))
        *clamp(.74+.19*exposure+.34*swell,.42,1.);
    // Both the roll and its ragged front disappear before aliasing at
    // regional scales. No camera-relative UVs or wall-clock animation.
    let footprint=mpp/max(.3,view.chart_origin.z);
    let surf=sea*(1.-smoothstep(39.,150.,footprint))*(1.-smoothstep(12.,147.,distance_m));
    if surf<=0. {return CoastalProfile(vec4f(shelf,0.,swell,across),0.);}
    let point=world*EARTH;
    let curl=ground_field(point/254.);
    let fleck=ground_field(point/116.)*(1.-smoothstep(38.,82.,footprint));
    // Positive phase velocity in distance space moves the crest landward.
    let roll=cos(2.*PI*(fract(view.east.w*.080)+distance_m/180.+.21*curl));
    let broken=smoothstep(-.44,.52,.18+curl*.62+fleck*.82);
    let foam=surf*(.14+.86*smoothstep(-.76,.88,roll))*(.27+.73*broken)*mix(.16,.95,exposure);
    // Keep the signed face off the first land-water texel. Drop it
    // before the 180 m roll falls below two pixels along the view.
    let resolved=smoothstep(.55,1.25,distance_m/mpp)*(1.-smoothstep(45.,90.,footprint));
    let breaker=roll*surf*resolved*smoothstep(.24,.84,broken)*exposure;
    return CoastalProfile(vec4f(shelf,foam,swell,across),breaker);
}

fn coastal_pigment(color:vec3f, profile:vec2f, surface:f32, realistic:f32, fetch:f32, local:f32) -> vec3f {
    if profile.x<=0. && profile.y<=0. {return color;}
    let exposed=smoothstep(.22,.80,fetch);
    let shallows=mix(vec3f(.145,.474,.471),vec3f(.136,.538,.561),realistic);
    // The narrow reflection is most visible against a sheltered bank.
    // Do not draw a second bright contour around every exposed island.
    let bank=mix(vec3f(.225,.361,.325),vec3f(.192,.414,.390),realistic);
    let mirror=smoothstep(.23,.84,profile.x)*(1.-exposed);
    // Return more green over a short optical path. Let the underlying
    // water carry its own hue into the surf, including at sheltered banks.
    let scatter=mix(vec3f(.14,.29,.11),vec3f(.48,.13,-.04),mirror);
    let reflected=color+color*scatter*(1.-color)*mix(1.,1.22,realistic);
    let tint=mix(mix(shallows,bank,mirror),reflected,local);
    let tinted=mix(color,tint,mix(.68,.59,realistic)*surface*profile.x);
    let foam=profile.y*surface*mix(.21+.24*profile.x,.68,realistic);
    return mix(tinted,vec3f(.90,.965,.955),foam);
}

// Older terrain packages still use chart_ocean. Only use QWG on a
// confirmed marine sample; charts without a resident water mask stay intact.
fn chart_coastal_water(ll:vec2f, world:vec3f, normal:vec3f, pixel:vec2f, shore:Shore) -> vec3f {
    let color=chart_ocean(ll,world,normal);
    let mpp=view.viewport.z*EARTH;
    if (shore.sample&3u)!=2u || mpp>=820. {return color;}
    let wm=sample_water_metrics(pixel,shore);
    let profile=coastal_profile(world,pixel,shore,wm,mpp).band.xy;
    return coastal_pigment(color,profile,1.-smoothstep(.91355,.99452,abs(world.y)),map_theme().realistic,wm.fetch,0.);
}

// Earth-fixed broad and fine pigment fields, independent of wave time.
fn water_wash(world:vec3f,mpp:f32,orbit:f32,basin_flow:f32) -> vec2f {
    var current=basin_flow;
    if orbit<1. {
        current=mix(ground_field(world.yzx*(EARTH/16700.)),basin_flow,orbit);
    }
    var rip=0.;
    if mpp<1480. {
        rip=ground_field(world.zxy*(EARTH/2830.)+current*.69)*(1.-smoothstep(330.,1480.,mpp));
    }
    return vec2f(current,rip);
}

// As in ground_field, eight gradients feed the smooth coverage field.
// Reuse the same words for a second, piecewise linear pigment channel.
// Only the two pack scales that need facets carry these extra values.
fn pack_field(point:vec3f) -> vec2f {
    let cell=bitcast<vec3u>(vec3i(floor(point)));
    let f=fract(point);
    let t=f*f*f*(f*(6.*f-15.)+10.);
    let dx=116831u;
    let dy=24571u;
    let dz=141937u;
    let key=cell.x*dx+cell.y*dy+cell.z*dz;
    var edges:vec4f;
    var left:vec4f;
    var right:vec4f;
    for (var i=0u; i<4u; i++) {
        let y=i&1u;
        let z=i>>1u;
        let start=key+y*dy+z*dz;
        let delta=f-vec3f(0.,f32(y),f32(z));
        let a=landscape_word(start);
        let b=landscape_word(start+dx);
        edges[i]=mix(ground_gradient_word(a,delta),ground_gradient_word(b,delta-vec3f(1.,0.,0.)),t.x);
        left[i]=f32(a&65535u);
        right[i]=f32(b&65535u);
    }
    let smooth_value=mix(mix(edges.x,edges.y,t.y),mix(edges.z,edges.w,t.y),t.z);
    // Tetrahedral weights for the four pairs of corners along X. Each
    // shared triangle agrees on both sides, including through the pole.
    let lo=vec4f(max(f.y,f.z),f.z,f.y,0.);
    let hi=vec4f(1.,f.y,f.z,min(f.y,f.z));
    let l=max(vec4f(0.),hi-max(lo,vec4f(f.x)));
    let r=max(vec4f(0.),min(hi,vec4f(f.x))-lo);
    let facet=(dot(l,left)+dot(r,right))/65535.-.5;
    return vec2f(smooth_value,facet);
}

fn natural_water_color(color:vec3f, ll:vec2f, world:vec3f, pixel:vec2f, lake_mask:f32, coverage:f32, mpp:f32, shore:Shore) -> vec3f {
    if coverage <= .04 { return color; }
    let theme = map_theme();
    let ice_color = smoothstep(.47,.68,min(color.r,color.g));
    let abs_lat = abs(ll.y);
    // Smooth interpolation of the monthly latitude bands in l0_seasons.
    // Render drifting pack ice within water, never a new bank or land mask.
    var margins=array<f32,12>(57.,57.,60.,64.,70.,78.,86.,84.,77.,69.,62.,58.);
    let month=(view.north.w+select(11.5,17.5,ll.y<0.))%12.;
    let margin=mix(margins[u32(month)],margins[(u32(month)+1u)%12u],fract(month));
    let polar = smoothstep(margin-2.,margin+9.,abs_lat);
    var ice = ice_color;
    var pack_bias=0.;
    if polar > .01 {
        let floe = stochastic_surface(ocean_material, world.xz * 2.4 + vec2f(.5), 0.).a;
        let shelf=ground_field(world*(EARTH/983000.));
        let pack=ground_field(world.zxy*(EARTH/311000.)+shelf*.58);
        let leads=ground_field(world.yzx*(EARTH/167000.)+pack*.87);
        let splinters=ground_field(world.zxy*(EARTH/68000.)+leads);
        pack_bias=.75*splinters-.42*leads;
        let fissure=abs(pack+.26*leads+.14*splinters);
        let fractures=(1.-smoothstep(.01,.105,fissure))*smoothstep(.05,.44,leads-.35*shelf)*(.43+.29*floe);
        let mass=smoothstep(-.82,.60,shelf+.31*pack+.16*leads+.19*(floe-.5));
        ice=max(ice,polar*(.45+.48*mass+.078*splinters-.18*fractures));
    }
    let surface = smoothstep(.28,.88,coverage)*(1.-ice)*(1.-smoothstep(6400.,18000.,mpp));
    var base = color;
    let wet=smoothstep(.22,.92,coverage);
    let distant=oil_s(820.,11800.,mpp);
    var basin_flow=0.;
    if distant>0. {
        basin_flow=ground_field(world*vec3f(7.,14.,7.));
        let belt=1.-smoothstep(13.,63.,abs_lat);
        let basin=mix(vec3f(.071,.198,.287),vec3f(.046,.272,.346),belt)
            +vec3f(.041,.108,.134)*basin_flow;
        base=mix(base,basin,distant*.51*wet*(1.-ice));
    }
    // Reuse the swell's bank samples for the painted highlights too.
    var wm = WaterMetrics(0., 0., smoothstep(.35, .95, coverage), 1., 0u, 0u,false);
    if surface>.001 && shore.sample!=0u {
        wm = sample_water_metrics(pixel, shore);
    }
    let openness = clamp(wm.fetch * .82 + wm.sea_blend * .18, 0., 1.);
    let channel=channel_paint(shore,wm,mpp,ice);
    let marine_share=marine_paint(shore.sample&3u,wm.sea_blend,channel);
    let inland_share=select(0.,1.-marine_share,(shore.sample&2u)!=0u);
    let sea_face=select(0.,channel*marine_share*smoothstep(.52,.94,wm.sea_blend),
        lake_mask==0. && (shore.sample&3u)==2u);
    // A short fetch can mean a marine inlet or an inland reach. Keep
    // the two centre classes distinct even when pigment crosses a mouth.
    // Reuse the three screen rings. Opposing rays only modulate a wash:
    // a single island entering a ray must not switch a channel on.
    let resolved_water=surface*smoothstep(.55,.97,min(coverage,shore.wet))
        *(1.-smoothstep(80.,195.,mpp));
    let inlet=sea_face*resolved_water*(1.-smoothstep(.35,1.,wm.fetch));
    var reach_light=0.;
    if (shore.sample&3u)==3u && channel>0. && resolved_water>0. {
        let pairs=f32(countOneBits(wm.dry14 & (wm.dry14>>1u) & 0x55u));
        let crossing=smoothstep(.05,.56,.48*wm.land_mid+.52*(1.-wm.fetch));
        let narrow=1.-smoothstep(.36,.73,wm.land_near);
        reach_light=channel*inland_share*resolved_water*crossing*narrow
            *(.72+.28*min(1.,pairs*.5))*(1.-smoothstep(.04,.52,wm.sea_blend));
    }
    // The short moving slopes fade before the regional brush does. Keep
    // the close highlights and the orbital wash at their own endpoints.
    var regional_sea=0.;
    if lake_mask==0. && (shore.sample&3u)==2u && ice==0. && mpp>32. && mpp<1480.
        && view.settings.y<.5 && view.map_style.y>.5 && view.road_layer.x==0u && view.chart_origin.w==0. {
        regional_sea=smoothstep(32.,73.,mpp)*(1.-smoothstep(740.,1480.,mpp))
            *water_weight(shore.sample)*smoothstep(.61,.98,min(coverage,shore.wet))
            *smoothstep(.24,.81,wm.fetch)*smoothstep(.52,.94,wm.sea_blend);
    }
    var brush_edge=0.;
    var reflected_paint=0.;
    var ice_stroke=0.;
    var shelf_light=0.;
    if theme.realistic<.5 && wet>.001 {
        let marine_water=lake_mask==0. && (shore.sample==0u || (shore.sample&3u)==2u);
        let brush_share=select(marine_share,1.,shore.sample==0u);
        let sea_brush=select(0.,(1.-smoothstep(240.,1480.,mpp))*smoothstep(.66,.98,coverage)
            *(1.-smoothstep(0.,.01,ice))*brush_share,lake_mask==0.);
        let mark=oil_surface_mark(world,vec2f(0.),mpp,vec3f(0.,0.,1.),
            vec4f(0.),vec2f(0.),vec4f(0.,0.,0.,sea_brush));
        // In orbit a single pixel can exceed the 16.7 km ripple field.
        // Let several strokes share the same broad load and direction.
        let sea=view.settings.y<.5 && marine_water;
        let orbit=select(0.,smoothstep(4000.,11000.,mpp)*smoothstep(.90,1.,coverage)
            *(1.-smoothstep(0.,.01,ice)),sea);
        let fields=water_wash(world,mpp,orbit,basin_flow);
        let current=fields.x;
        let rip=fields.y;
        let broken=dot(mark.ridge,vec2f(-.34+.71*current+.62*rip,.91-.28*rip));
        let shelter=mix(.18,1.,smoothstep(.22,.84,openness))*(1.-.48*wm.land_near)*(1.-.45*inlet);
        let oil_gain=(1.-ice)*wet*oil_overlay_gain(mpp);
        var pigment=vec3f(0.);
        if sea_brush<1. {
            let close_water=1.-smoothstep(92.,420.,mpp);
            let charged=smoothstep(-.26,.34,mark.stroke+.58*rip-.31*current);
            let crest=smoothstep(.32-.08*close_water,.67,broken+.35*mark.stroke+.15*rip)*charged;
            // In orbit carry the light across the loaded face. Only the
            // fullest dabs in a swath retain a distinct bright edge.
            let group=smoothstep(-.16,.42,basin_flow+.21*mark.stroke);
            let face=group*smoothstep(.02,.43,mark.stroke);
            let tip=face*face;
            let lip=broken*mix(1.,select(.18,.15+.21*tip,broken>0.),orbit);
            let marine=(mark.stroke+.18*orbit*face)*vec3f(.057,.089,.093)+lip*vec3f(.031,.042,.051)
                +crest*mix(1.,.11+.38*tip,orbit)*vec3f(.092,.146,.139);
            let run=smoothstep(-.12,.47,current+.51*rip);
            let gust=.058+(.29+.65*run)*smoothstep(.04,.59,rip+.61*current)+.08*crest;
            let load=(gust+close_water*(.041+.12*run))*shelter*(.50+.68*charged);
            let glaze=vec3f(.021,.085,.076)*current+vec3f(.014,.038,.031)*rip;
            let resolved=1.-smoothstep(1880.,6950.,mpp);
            let broad_load=mix(.58,.095+.45*group,orbit);
            pigment=marine*mix(broad_load,load,resolved)+glaze*(1.-distant)*resolved;
            // Save the painted face before the inland sky wash softens
            // it. Marine strokes have their own edge below.
            if (shore.sample&3u)==3u {
                brush_edge=clamp(.85*current+.49*rip+.52*mark.stroke+.31*broken+.47*crest,-.68,.76);
            }
        }
        if sea_brush>0. {
            // Earth-fixed washes span many dabs. Leave quiet gaps between
            // groups of loaded strokes and let the moving waves catch the tips.
            let wash=smoothstep(-.49,.46,current+.40*rip)-.5;
            let swath=smoothstep(-.40,.47,rip-.39*current+.15*mark.stroke)-.5;
            let body=vec3f(.004,.012,.016)+vec3f(.028,.126,.117)*wash+vec3f(.029,.063,.048)*swath;
            let flurry=smoothstep(.08,.57,abs(.56*current+rip)+.10*mark.stroke);
            let paint=vec3f(.054,.094,.087)*mark.stroke*(.22+.61*flurry)*shelter;
            if (shore.sample&3u)!=3u {
                brush_edge=clamp(broken+.41*mark.stroke+.24*rip,-.65,.65);
            }
            pigment=mix(pigment,body+paint,sea_brush);
            reflected_paint=smoothstep(.16,.56,broken+.12*mark.stroke)*flurry*shelter*oil_gain*sea_brush;
            if regional_sea>0. {
                // Carry the 16.7 km colour through adjacent pulls. Use the
                // shorter field to load a group, not to colour every gap.
                let sweep=smoothstep(-.46,.46,current+.065*rip)-.5;
                let charge=smoothstep(-.19,.36,.67*current-.73*rip+.12*mark.stroke);
                let side=.78*mark.stroke+.49*broken;
                let heel=smoothstep(-.28,.23,side)-.5;
                let drag=heel*(.43+.57*charge)+.27*side;
                let tint=mix(vec3f(.032,.073,.093),vec3f(.067,.095,.071),charge);
                let plane=vec3f(.004,.012,.016)+vec3f(.023,.069,.066)*sweep;
                pigment=mix(pigment,plane+tint*drag*shelter,regional_sea);
                // The raised side breaks across a few heels. Keep the
                // glint on that side tied to the travelling normal below.
                let tip=smoothstep(.078,.36,broken+.12*mark.stroke)
                    *smoothstep(-.09,.28,side-.17*current);
                let edge=tip*(.17+.93*charge)*shelter*oil_gain*sea_brush;
                reflected_paint=mix(reflected_paint,edge,regional_sea);
            }
        }
        base+=pigment*oil_gain;
        // The sea brush already has a fixed footprint under the ice.
        // Reuse its load without carrying wave glints onto a frozen sheet.
        if ice_color>0. && polar<1. {
            let plane=smoothstep(-.36,.42,current+.51*rip)-.5;
            let load=smoothstep(-.23,.42,rip-.34*current);
            ice_stroke=.039*plane+.047*mark.stroke*(.42+.58*load);
            let lip=dot(mark.ridge,vec2f(-.59,.54));
            shelf_light=.072*plane+.049*mark.stroke*load+.052*lip*(.24+.76*load);
        }
    }
    if ice > .01 {
        var ice_pigment=vec3f(.68,.78,.82);
        let detail=1.-smoothstep(260.,1870.,mpp);
        let local_pack=polar*detail;
        let marine=select(0.,detail*water_weight(shore.sample)*smoothstep(.90,.995,min(coverage,shore.wet))
            *smoothstep(.67,.98,wm.sea_blend),lake_mask==0. && (shore.sample&3u)==2u);
        // A shelf can retain its packed colour outside the seasonal ice
        // band. Preserve its local variations without introducing new leads.
        if marine>0. && ice_color>0. && polar<1. {
            let error=distance(color,QPK_SHELF);
            let source=marine*ice_color*(1.-polar)*(1.-smoothstep(.04,.14,error));
            let tint=(color-QPK_SHELF)*mix(.42,.65,theme.realistic)+(QPK_SHELF-ice_pigment)*.16;
            ice_pigment+=source*(tint+vec3f(1.,.96,.86)*ice_stroke);
            // Keep the fixed shelf's albedo inside the recorded pigment.
            // No bathymetric normal or seasonal fracture enters this wash.
            if error<.084 && shelf_marine(ll,wm.sea_blend) && min(coverage,shore.wet)>=.9999 {
                let interior=source*(1.-smoothstep(.019,.084,error))
                    *max(natural_lod_weight(6u),natural_lod_weight(7u))*(1.-smoothstep(260.,820.,mpp));
                if interior>0. && theme.realistic>=.5 {
                    let fields=water_wash(world,mpp,0.,0.);
                    shelf_light=dot(fields,vec2f(.127,.076));
                }
                ice_pigment+=vec3f(1.,.86,.62)*clamp(shelf_light,-.096,.096)*interior;
            }
        }
        if local_pack>.001 {
            // Axis-free fields avoid bunching meridians near either pole.
            // Pressure ridges and open leads remain water material only.
            let floes=pack_field(world.zxy*(EARTH/16700.));
            let bank=floes.x;
            let plates=pack_field(world.yzx*(EARTH/5840.)+bank*.47);
            let slab=plates.x;
            let drift=ground_field(world*(EARTH/1530.)+slab*.37);
            let brash=smoothstep(-.63,.22,bank+.46*slab+.18*drift);
            let fault=slab+.073*drift+.32*bank;
            let shear=abs(fault);
            let gap=(1.-smoothstep(.007,.067,shear))*smoothstep(.17,.61,drift-.56*bank);
            let snow=mix(vec3f(.46,.61,.692),vec3f(.88,.924,.916),brash)+drift*.049;
            // Use the signed field on both shoulders. Leave the original
            // gap and mass calculation independent of the colour response.
            let shoulder=smoothstep(-.17,.15,fault)-.5;
            let pressure=(1.-smoothstep(.04,.36,shear))*smoothstep(-.36,.45,drift-.56*bank);
            let fine=1.-smoothstep(90.,490.,mpp);
            let depth=mix(.54,.10+.086*fine,marine);
            let plane=mix(snow,vec3f(.135,.31,.413),gap*depth);
            let relief=shoulder*pressure*.137+theme.realistic*(smoothstep(-.37,.38,drift)-.5)*.050*fine;
            // Keep the amount of pack ice, including the original gaps,
            // independent of the pigment and the viewing scale below.
            ice=max(ice,local_pack*(.64+.31*brash-.15*gap));
            var bed=plane+vec3f(1.,.93,.78)*relief*marine;
            // The cached colour cannot distinguish a thin fixed-shelf
            // fringe from a bright sea tap. Keep its existing paint for
            // the whole detailed shelf domain, including level handoffs.
            let fixed_domain=shelf_marine(ll,wm.sea_blend)
                && (natural_lod_weight(6u)>0. || natural_lod_weight(7u)>0.);
            let mobile=select(marine*(1.-smoothstep(0.,.12,ice_color)),0.,fixed_domain);
            var face_load=0.;
            var lip_load=0.;
            if mobile>0. {
                let close=1.-smoothstep(68.,225.,mpp);
                let resolved=1.-smoothstep(245.,730.,mpp);
                let sweep=smoothstep(-.32,.34,pack_bias)-.5;
                // Break the straight facets with the shorter drift field.
                // Spread the change in albedo across the overlapping faces.
                let rubble=drift-.47*slab+.29*plates.y;
                let chip=smoothstep(-.11,.15,rubble);
                let along=floes.y+.21*plates.y+.16*pack_bias+.058*close*(slab+.42*drift);
                let across=plates.y-.32*floes.y-.15*bank+.074*close*rubble;
                let overlap=max(along,.52*across-.092);
                let width=.0024+clamp(mpp/16400.,.001,.048);
                let blend_width=2.4*width+.062*close;
                let side=smoothstep(-blend_width,blend_width,overlap);
                let plate=smoothstep(-.057,.057,across);
                let slant=clamp(.93*along-.43*across,-.5,.5);
                let lift=.134*sweep-.096*(brash-.6)+resolved*((.126-.042*close)*(side-.5)
                    +.071*(plate-.5)+.104*slant+.065*(chip-.5)*close*mix(.53,1.,theme.realistic));
                let sheet=vec3f(.654,.764,.814)+vec3f(1.,.88,.69)*lift;

                // Stop leads at the crossing plate. Let pressure collect
                // separately on short exposed pieces of the other face.
                let reach=smoothstep(-.062,.26,.64*slab-.52*bank-.22*pack_bias);
                let exposed=1.-smoothstep(-.12,.09,across);
                let core=1.-smoothstep(.16*width,1.17*width,abs(along));
                let opening=resolved*core*exposed*reach*mix(.37,.32-.28*chip,close);
                // Only piled fragments catch a bright rim. Pair each
                // exposed lip with a broader shaded face on its lower side.
                let rim_width=width*(1.+close*(.23+.85*chip));
                let lip=1.-smoothstep(.32*rim_width,2.46*rim_width,abs(across-1.1*rim_width));
                let pressure_face=smoothstep(-.057,.25,along+.49*bank-.36*slab);
                let piled=smoothstep(.04,.35,rubble+.28*bank);
                let ridge=resolved*pressure_face*mix(.45*(.4+.6*chip),piled,close);
                lip_load=lip*ridge;
                let shade=close*ridge*(1.-smoothstep(.24*rim_width,4.8*rim_width,abs(across+2.9*rim_width)));
                face_load=resolved*(.16+.55*side+.29*plate)*(.42+.58*close);
                let cut=mix(sheet,vec3f(.14,.305,.396),opening);
                bed=mix(bed,cut+vec3f(.214,.183,.128)*lip_load-vec3f(.096,.078,.047)*shade,mobile);
            }
            ice_pigment=mix(ice_pigment,bed,local_pack);
            if theme.realistic<.5 {
                let crest=oil_mark(world,vec2f(0.),mpp,vec3f(0.,1.,0.));
                let old_load=(crest.stroke+crest.ridge.y)*(.22+.78*smoothstep(.10,.51,slab+drift));
                let lay=smoothstep(-.30,.38,slab+.58*drift-.23*bank);
                let facet=smoothstep(-.26,.30,drift+.37*slab+.16*crest.stroke)-.5;
                let load=(1.42*crest.stroke+.66*crest.ridge.y)*(.32+.68*lay)+.91*facet;
                let blade=dot(crest.ridge,vec2f(-.59,.54));
                let paint=crest.stroke*(.26+1.73*face_load)+blade*(.16+.82*face_load+1.74*lip_load);
                ice_pigment+=vec3f(.044,.052,.061)*local_pack*mix(mix(old_load,load,marine),paint,mobile);
            }
        }
        base = mix(base, ice_pigment, ice * .82*wet);
    }
    if surface <= .001 { return base; }

    if inland_share>0. {
        // Sheltered inlets reflect riparian vegetation. The centre of an
        // expansive lake keeps blue sky and can carry resolved whitecaps.
        let regional=smoothstep(61.,132.,view.viewport.z*EARTH);
        let open_lake=smoothstep(.18,.88,wm.fetch);
        let bank_green=mix(vec3f(.237,.412,.366),vec3f(.109,.382,.487),open_lake);
        let sky=mix(bank_green,vec3f(.158,.448,.546),regional*(.37+.41*open_lake));
        base=mix(base,sky,surface*(.36+.31*wm.land_near+.23*regional)*inland_share*(1.-.54*reach_light));
    }

    let time = view.east.w;
    let point = world * EARTH;
    let plane = world * world;
    let planes = plane * plane / dot(plane, plane);
    // The scale ruler targets 80 px: 10 / 5 / 2 km are about 125 / 62.5 / 25.5 mpp.
    // Cross-fade energy, not wavelength or scroll speed, so zoom cannot reset phase.
    let middle_share = 1. - smoothstep(48., 160., mpp);
    let ripple_share = 1. - smoothstep(30., 94., mpp);
    let swell_w = mix(.58, .26, middle_share) * mix(1., .70, ripple_share)
        * (1. - smoothstep(1400., 16000., mpp)) * smoothstep(.18, .82, openness)*(1.-.53*inlet);
    // Large lakes carry resolved crests too. Sheltered shore pixels
    // retain the fetch attenuation and the marine keyline stays separate.
    let close_w = close_wave_share(mpp) * max(wm.sea_blend, smoothstep(.18,.82,wm.fetch));
    let mid_w = .42 * middle_share * mix(1., .78, ripple_share) * mix(.38, 1., openness)
        * (1. - .30 * close_w);
    let fine_w = .34 * ripple_share * mix(.65, 1., openness) * (1. - close_w);

    var n_xy = vec2f(0.);
    var wave_group=0.;
    var chop_group=0.;
    let tex_side = f32(textureDimensions(ocean_material).x);
    // Discard only exact zero-energy bands. A nonzero band always contributes.
    if swell_w > 0. {
        let p1 = point / 18500.;
        let m1 = max(0., log2(max(1., mpp * tex_side / 18500.)));
        let d1 = vec2f(.016, .011) * time;
        // The red channel already travelled with the two slope channels.
        // It has a longer wavelength than the normals in this material.
        let s1 = stochastic_surface(ocean_material, p1.zy + d1, m1).rgb * planes.x
            + stochastic_surface(ocean_material, p1.xz + vec2f(.21,.43) + d1, m1).rgb * planes.y
            + stochastic_surface(ocean_material, p1.xy + vec2f(.67,.29) + d1, m1).rgb * planes.z;
        wave_group=clamp((s1.r-.28)*4.,-.72,.72)*smoothstep(.18,.82,openness);
        n_xy += (s1.gb*2.-1.) * swell_w * (1.+.62*wave_group);
    }
    let long_slope=n_xy;
    if mid_w > 0. {
        let rot = mat2x2f(vec2f(.7986, -.6018), vec2f(.6018, .7986));
        let p2 = point / 2743.;
        let m2 = max(0., log2(max(1., mpp * tex_side / 2743.)));
        let d2 = vec2f(-.048, .039) * time;
        let s2 = stochastic_surface(ocean_material, rot * p2.zy + d2, m2).rgb * planes.x
            + stochastic_surface(ocean_material, rot * p2.xz + vec2f(.47,.19) + d2, m2).rgb * planes.y
            + stochastic_surface(ocean_material, rot * p2.xy + vec2f(.13,.83) + d2, m2).rgb * planes.z;
        n_xy += (s2.gb*2.-1.) * mid_w;
        chop_group=clamp((s2.r-.28)*6.,-.66,.66)*middle_share;
    }
    if fine_w > 0. {
        let rot2 = mat2x2f(vec2f(.6018, .7986), vec2f(-.7986, .6018));
        let p3 = point / 768.;
        let m3 = max(0., log2(max(1., mpp * tex_side / 768.)));
        let d3 = vec2f(.115, -.088) * time;
        let s3 = (stochastic_surface(ocean_material, rot2 * p3.zy + d3, m3).gb * planes.x
            + stochastic_surface(ocean_material, rot2 * p3.xz + vec2f(.31,.71) + d3, m3).gb * planes.y
            + stochastic_surface(ocean_material, rot2 * p3.xy + vec2f(.77,.23) + d3, m3).gb * planes.z) * 2. - 1.;
        n_xy += s3 * fine_w;
    }

    let short_slope=n_xy-long_slope;
    var sea_front=0.;
    var sunlit_sea=0.;
    var wave_face=sea_face;
    if close_w > 0. {
        // The unprinted political ground shares the geographic wave field,
        // never its coast pigment. Keep the renderer's plain-ground guard.
        let plain=view.road_layer.w!=0u && view.settings.y==1. && view.viewport.w==1.
            && view.selection.y==0. && view.selection.z==0. && view.road_layer.y==0u
            && view.road_layer.x==0u && view.chart_origin.w==0.;
        let marine=lake_mask==0. && (shore.sample&3u)==2u && ice==0.
            && (view.settings.y<.5 || plain) && view.map_style.y>.5;
        if plain && marine {
            let support=channel_strength(shore,wm,mpp);
            wave_face=support*marine_paint(2u,wm.sea_blend,support)*smoothstep(.52,.94,wm.sea_blend);
        }
        // Break long trains with the irregular mid-scale field already
        // moving under the crests. Leave their phase and heading intact.
        let waves=close_wave_slope(world,marine);
        let strength=close_w*smoothstep(.15,.84,openness);
        sea_front=waves.z*strength*wave_face;
        let catch_light=smoothstep(-.14,.37,chop_group-.31*wave_group+dot(n_xy,vec2f(.83,-.46)));
        let glancing=mix(1.,.23+.84*catch_light,wave_face);
        let open_sea=wave_face*strength*smoothstep(.62,.95,wm.fetch);
        if marine && open_sea>0. {
            sunlit_sea=open_sea*smoothstep(.04,.38,dot(world,sun_world()))
                *smoothstep(.84,.99,min(coverage,shore.wet));
        }
        let loaded=smoothstep(-.02,.46,waves.z+.26*wave_group+.13*chop_group);
        n_xy*=mix(1.,.34+.58*loaded,open_sea);
        n_xy += waves.xy * strength*glancing;
        // Keep the painted dabs anchored. Move the light across the
        // loaded side of each group as the long swell passes underneath.
        if theme.realistic<.5 {
            base+=vec3f(.036,.096,.086)*sea_front*(.68+.64*brush_edge)*surface;
            let knife=smoothstep(.04,.49,brush_edge+.19*waves.z);
            reflected_paint*=mix(1.+1.24*sea_front,.17+loaded*(.42+1.85*knife),open_sea);
        }
    }

    let wave_amp = mix(.36, .62, openness) * smoothstep(.35, .95, coverage);
    let n = normalize(vec3f(n_xy * wave_amp, 1.));
    let pitch = sqrt(max(0., 1. - view.chart_origin.z * view.chart_origin.z));
    let view_dir = normalize(vec3f(0., -pitch, max(.28, view.chart_origin.z)));
    let sun_dir = normalize(vec3f(.22, .48, .85));
    let half_vec = normalize(sun_dir + view_dir);
    let alignment=dot(n,half_vec);
    var crest_flash=0.;
    if sunlit_sea>0. {
        // Only a facet turned closer to the specular direction than level
        // water can flash. Independently moving chop breaks up long trains.
        let turn=alignment-half_vec.z;
        let chop=dot(short_slope,half_vec.xy);
        let split=smoothstep(-.001,.007,chop+.006*chop_group);
        let lift=smoothstep(-.08,.42,sea_front+.36*chop_group+.19*wave_group);
        if theme.realistic>.5 {
            crest_flash=smoothstep(.002,.014,turn)*split*lift;
        } else {
            let facet=smoothstep(0.,.009,turn)*(.32+.68*split);
            reflected_paint*=mix(1.,.36+1.58*facet,sunlit_sea);
            crest_flash=facet*lift*smoothstep(.03,.48,brush_edge+.18*chop_group);
        }
    }
    var water_col = base * mix(vec3f(1.), theme.ocean_tint, surface);
    if reflected_paint>0. {
        let sparkle=smoothstep(-.09,.13,dot(n_xy,vec2f(.43,.76))+.10*wave_group);
        water_col+=vec3f(.072,.13,.135)*reflected_paint*(.28+.72*sparkle);
    }
    // A long reflection on open water, under the short specular crests.
    // Sheltered inlets and ice keep their own lighting.
    let sheen=surface*(1.-smoothstep(140.,530.,mpp))*theme.realistic;
    let broad_reflection=wave_group-.43*sunlit_sea*max(wave_group,0.);
    water_col+=vec3f(.036,.074,.087)*broad_reflection*sheen*(1.-.64*regional_sea);
    let sheen_face=mix(sea_face,wave_face,close_w);
    if sheen_face*sheen>0. {
        // Broad cool troughs and smaller sky-facing facets share the
        // existing normal field. The latter catch light intermittently.
        let facet=dot(n_xy,vec2f(.43,.76));
        // Once the close crests recede, let the signed slope carry the
        // reflection instead of superimposing the red swell channel twice.
        let group_tone=1.72*wave_group+.53*chop_group;
        let shoulder=.23*wave_group+.19*chop_group+2.27*facet;
        let face=clamp(mix(group_tone,shoulder,regional_sea)+.92*sea_front,-.68,.68);
        let glimmer=smoothstep(.048-.023*regional_sea,.20-.081*regional_sea,facet)
            *smoothstep(-.10,.43,chop_group+.32*face);
        let wash=face-.52*sunlit_sea*max(face,0.);
        water_col+=sheen_face*sheen*(vec3f(.044,.104,.072)*wash+vec3f(.081,.107,.123)*glimmer);
    }
    let deep_tone = mix(vec3f(.055, .175, .265), water_col, theme.realistic);
    let shallow_tone = mix(vec3f(.13, .36, .44), vec3f(.15, .35, .42), theme.realistic);
    water_col = mix(water_col, deep_tone, openness * (1. - theme.realistic) * .32 * surface);
    water_col = mix(water_col, shallow_tone, (1. - openness) * .28 * surface*(1.-.69*reach_light));
    if inlet>0. {
        // Preserve the packed sea ramp and the short waves in sheltered
        // water. Tint the reflected sky without inferring a fresh reach,
        // bottom depth or flow from the availability of open water.
        let shoulder=clamp(.46*brush_edge+.57*chop_group+.25*wave_group,-.5,.5);
        let quiet=inlet*(.83+.28*shoulder);
        water_col+=quiet*(water_col*vec3f(.19,.045,-.12)+vec3f(.024,.037,.022)*shoulder);
    }
    // A pale reflection follows the two banks. Reveal the travelling
    // slopes down the more open middle without inferring flow direction.
    if channel*inland_share>0. {
        let edge=clamp(.72*wm.land_near+.28*wm.land_mid,0.,1.);
        let reach=channel*inland_share*surface*smoothstep(.06,.45,wm.land_mid+.38*wm.land_near);
        let ripple=clamp(dot(n_xy,vec2f(.56,.82))+.23*wave_group,-.32,.32);
        let gleam=vec3f(.055,.107,.131)*ripple*(1.-edge);
        water_col+=reach*(gleam+vec3f(.074,.089,.038)*edge)*(1.-.74*reach_light);
        if reach_light>0. {
            // Leave the middle open to the moving sky. A bank on the
            // inner ring replaces part of that reflection with quieter
            // grey-green paint, broken by the existing short slopes.
            let bank=smoothstep(.01,.49,wm.land_near+.13*wm.land_mid);
            let facet=clamp(.56*brush_edge+.72*chop_group+.83*ripple,-.62,.62);
            let tint=mix(vec3f(.051,.032,-.018),vec3f(.093,.064,-.048),bank);
            let sky=vec3f(.058,.104,.099)*facet*(1.-.57*bank);
            water_col+=reach_light*(tint+sky);
        }
    }

    let coastal=coastal_profile(world,pixel,shore,wm,mpp);
    let profile=coastal.band;
    // Where the resolved marine shelf already reflects the bank, ease
    // out the broad reflection. Keep the moving front and inland ink.
    var reflection_gain=1.-.67*reach_light;
    if sea_face>0. && profile.x>0. && water_weight(shore.sample)>=1. {
        reflection_gain-=.76*profile.x*sea_face*(1.-smoothstep(80.,125.,mpp));
    }
    if shore.sample != 0u {
        let coast_detail = 1. - smoothstep(1950.,4800.,mpp);
        let shoal = clamp(wm.land_near * .62 + wm.land_mid * .38,0.,1.)
            * smoothstep(.10,.92,coverage) * smoothstep(.18,.65,wm.fetch) * coast_detail;
        if theme.realistic > .5 {
            // Natural shoals follow available fetch and water coverage, without
            // the printed shore keyline.
            let tropical = 1. - smoothstep(24.,62.,abs_lat);
            let shallows = mix(vec3f(.13,.39,.45),vec3f(.16,.56,.54),tropical);
            water_col = mix(water_col,shallows,shoal * .46 * reflection_gain);
            // Retain the old low-contrast ripple on inland water only.
            if marine_share<1. {
                let foam_band = wm.land_near * smoothstep(.52,.98,shore.wet) * (1. - shore.wet * .48)
                    * (1. - smoothstep(22.,240.,mpp)) * smoothstep(.20,.70,wm.fetch);
                let foam_break = clamp(.45 + n_xy.x * .85 + n_xy.y * .55,0.,1.);
                water_col = mix(water_col,vec3f(.72,.81,.84),foam_band * foam_break * .46*(1.-marine_share));
            }
        } else {
            // Two distinct ink loads: a broad soft wet wash and the sharper
            // dry nib near the bank. Pigment granulation is fixed to the Earth.
            let granule = ground_field(world * (EARTH / 730.));
            let wash = smoothstep(.02,.61,wm.land_mid * .56 + wm.land_near * .44)
                * coast_detail * smoothstep(.08,.83,coverage);
            // Keep the pen on the wet part of the footprint. Without
            // this fade a trace of water turns on a full dark outline.
            var keyline = smoothstep(.19,.68,wm.land_near)
                * (1. - smoothstep(.76,1.,shore.wet)) * coast_detail * surface;
            let bank_share=wm.land_near*.62+wm.land_mid*.38;
            let reflectance=mix(vec3f(.315,.445,.403),vec3f(.226,.401,.417),wm.sea_blend);
            // The incoming pigment already contains both sides of the
            // footprint. Retain it where the water wash would bury the
            // bank, without trying to unmix a tiny dry fraction.
            if profile.x>0. && shore.wet<1. && coverage<1. && lake_mask==0. && ice==0. && mpp<125.
                && view.settings.y<.5 && view.map_style.y>.5 && view.road_layer.x==0u
                && view.chart_origin.w==0. && water_weight(shore.sample)>=1. {
                let ink_break=smoothstep(-.42,.33,granule+.61*profile.z);
                let contact=smoothstep(0.,.06,1.-coverage)*smoothstep(.04,.42,bank_share);
                let return_weight=contact*marine_share*(1.-smoothstep(62.,125.,mpp))
                    *(.62+.22*ink_break)*smoothstep(.04,.35,profile.x);
                let bank_return=mix(color,reflectance,.44*(1.-smoothstep(.10,.32,1.-coverage)));
                water_col=mix(water_col,bank_return,return_weight);
                keyline*=1.-return_weight;
            }
            let sheltered=1.-smoothstep(.16,.79,wm.fetch);
            water_col = mix(water_col,vec3f(.147,.317,.329),wash * (.29 + granule * .11)*(1.-.53*reach_light));
            water_col = mix(water_col,vec3f(.048,.136,.153),
                keyline * theme.coast_ink * (.55 + granule * .21 - sheltered * .23));
            // Use the dry fractions already measured around this water
            // pixel. Reflect the bank in the shallows of open lakes and
            // bays, leaving narrow channels and dry neighbouring pixels out.
            let reach=smoothstep(.15,.55,wm.fetch)*smoothstep(.02,.48,bank_share);
            let fringe=surface*reach*(1.-smoothstep(112.,405.,mpp));
            water_col=mix(water_col,reflectance,fringe*(.39+.18*granule)*reflection_gain);
        }
    }

    var coast=profile.xy*marine_share;
    if sea_face>0. && coast.x>0. {
        // The band follows the measured bank. Vary its breadth and
        // interrupt the reflecting shoulder with patches of dark water.
        let load=profile.z+.49*chop_group+.31*wave_group;
        let lit=smoothstep(-.15,.38,load);
        let cross_bank=profile.w-.21*load;
        let side=smoothstep(.015,.25,cross_bank)*(1.-smoothstep(.30,.74,cross_bank));
        let slope_light=clamp(dot(n_xy,vec2f(.43,.76)),-.24,.24);
        let shoulder=mix(brush_edge,slope_light,theme.realistic);
        let flash=smoothstep(.055,.34,load+shoulder)*side;
        let shade=(1.-lit)*(1.-.52*side);
        let reflected=mix(vec3f(.141,.204,.143),vec3f(.097,.152,.154),theme.realistic);
        let weight=sea_face*coast.x*surface;
        water_col+=weight*(reflected*flash-vec3f(.028,.072,.066)*shade);
        // Let the moving front catch light between the fixed paint
        // strokes. Its trough darkens the same water without adding foam.
        if coastal.breaker!=0. && shore.wet>=.999 && water_weight(shore.sample)>=1. {
            let face=coastal.breaker*(.72+1.15*slope_light);
            let glint=reflected*max(face,0.)*(1.-.76*flash);
            let trough=water_col*(.24*min(face,0.));
            water_col+=weight*(glint+trough);
        }
        coast.x*=mix(1.,.34+.66*lit,sea_face);
        coast.y*=mix(1.,.08+.92*smoothstep(-.04,.31,load+.61*shoulder),sea_face);
    }
    water_col=coastal_pigment(water_col,coast,surface,theme.realistic,wm.fetch,1.-smoothstep(.001,.12,ice));
    if (shore.sample&3u)==3u && mpp<405. {
        // A narrow inland channel can lose its sky colour to both banks.
        // Recover the darker tones inside the existing wet fraction only.
        let banks=smoothstep(.46,.86,wm.land_near)*(1.-smoothstep(.21,.59,wm.fetch));
        let value=dot(water_col,vec3f(.21,.72,.07));
        let dim=1.-smoothstep(.22,.43,value);
        let narrow=banks*surface*(1.-smoothstep(164.,405.,mpp));
        water_col+=vec3f(.04,.105,.138)*narrow*dim;
        // The sky wash darkens water along with the forest. Preserve the
        // narrow channel's reflection and give open inland water a separate
        // response. Only the existing wet centre can carry either one.
        if ice==0. && view.settings.y<.5 && view.map_style.y>.5
            && view.road_layer.x==0u && view.chart_origin.w==0. {
            let night=1.-smoothstep(-.19,.14,dot(world,sun_world()));
            let shade=1.-smoothstep(.28,.48,value);
            let resident=water_weight(shore.sample);
            water_col+=vec3f(.039,.128,.176)*(narrow*shade*night*resident);
            let inland=resident*inland_share*(1.-smoothstep(.02,.42,wm.sea_blend))
                *surface*(1.-smoothstep(190.,405.,mpp));
            let open_water=smoothstep(.23,.83,wm.fetch)*(1.-.52*wm.land_near);
            // Long slopes carry the sky colour. At short fetch keep only
            // a quiet reflection, especially on split rows of thin water.
            let facet=dot(n_xy,vec2f(.43,.76));
            let face=clamp(1.62*wave_group+.65*chop_group+.52*facet,-.65,.72);
            let light=mix(brush_edge+.29*face,face,theme.realistic);
            let glint=smoothstep(.055,.24,facet)*smoothstep(.03,.48,light+.28*chop_group);
            let tones=vec3f(.053,.137,.108)*light+vec3f(.098,.142,.145)*glint;
            let reflection=mix(vec3f(.035,.094,.123),vec3f(.047,.127,.146),open_water);
            let headroom=1.-smoothstep(.34,.54,value);
            water_col+=inland*(reflection*night*headroom*(1.-.36*banks*shade)
                +tones*open_water*(.34+.66*night));
        }
    }

    let fresnel = (.02 + .96 * pow(1. - max(dot(n, view_dir), 0.), 4.5)) * theme.fresnel_strength * surface;
    let sky_refl = mix(vec3f(.20, .34, .44), vec3f(.28, .44, .56), openness * .5 + .5);
    water_col = mix(water_col, sky_refl, clamp(fresnel * .52, 0., .45));
    let spec_pow = mix(110., 220., openness);
    let glint = (pow(max(alignment, 0.), spec_pow)+.73*sunlit_sea*crest_flash)
        * theme.sun_glint_strength * surface * (.35 + .65 * smoothstep(.75, 1., coverage));
    let swell_shade = clamp(dot(n, sun_dir) - .85, -.14, .16) * mix(.45, .88, close_w) * surface;
    return clamp(water_col * (1. + swell_shade) + vec3f(.86, .91, .93) * (glint * .28), vec3f(0.), vec3f(1.));
}

fn military_band_edge(band:u32,width:f32)->f32 {
    return f32(band)*width-180.;
}

fn military_point(ll:vec2f)->vec4f {
    let width=view.military_chart.x;
    let earth=view.military_chart.y;
    let lon=select(ll.x,-180.,ll.x>=180.);
    var band=min(u32(floor((lon+180.)/width)),u32(abs(view.military_chart.w)));
    if band>0u && lon<military_band_edge(band,width) {
        band-=1u;
    }
    let west=military_band_edge(band,width);
    let east=west+width;
    let delta=radians(lon-(west+east)*.5);
    let lat=radians(ll.y);
    let cos_lat=cos(lat);
    let point=earth*vec2f(asin(cos_lat*sin(delta)),atan2(sin(lat),cos_lat*cos(delta)));
    let band_edge=asin(cos_lat*sin(radians(min(lon-west,east-lon))));
    return vec4f(point,f32(band),earth*band_edge);
}

// Differentiate both transverse coordinates in the current band, never
// across a discontinuous easting reset. X is the normal arc to the central
// meridian. Y is the angle along that meridian (MilitaryBand::project).
fn military_pixel_scale(world:vec3f,band:f32,dx:vec3f,dy:vec3f)->vec2f {
    let central=radians((band+.5)*view.military_chart.x-180.);
    let east=vec3f(cos(central),0.,-sin(central));
    let forward=vec3f(sin(central),0.,cos(central));
    let z=dot(world,forward);
    let cos2=max(.0001,z*z+world.y*world.y);
    let across=east*inverseSqrt(cos2);
    let along=(vec3f(0.,z,0.)-world.y*forward)/cos2;
    return max(vec2f(.01),view.military_chart.y*vec2f(
        length(vec2f(dot(dx,across),dot(dy,across))),
        length(vec2f(dot(dx,along),dot(dy,along)))));
}

// Use the same QWG overflow bit as picking. It belongs to the current view
// and revision only. No resident or overflow result means unknown, not land.
fn military_overflow_dry(pixel:vec2f)->bool {
    if view.military_chart.w>=0. || any(pixel<vec2f(0.)) || any(pixel>=view.viewport.xy) {return false;}
    let at=vec2u(pixel);
    let word=1u+at.y*((u32(view.viewport.x)+3u)/4u)+at.x/4u;
    return word<arrayLength(&water_pixels) && (water_pixels[word]&(128u<<((at.x%4u)*8u)))!=0u;
}

// Invert MilitaryBand::project at a fixed sample of the cell. Both sides
// of a stroke must agree, independently of the fragment's shoreline mask.
fn military_sample_dry(a:vec2f,central:f32)->bool {
    let lon=central+degrees(atan2(sin(a.x),cos(a.x)*cos(a.y)));
    let lat=asin(cos(a.x)*sin(a.y));
    let area=water_area(vec2f(lon,degrees(lat)))&3u;
    if area!=0u || view.military_chart.w>=0. {return area==1u;}

    // Pages outside the GPU budget use the existing projected CPU QWG mask.
    let world=vec3f(cos(lat)*sin(radians(lon)),sin(lat),cos(lat)*cos(radians(lon)));
    let z=dot(world,view.chart_forward.xyz);
    if z<=0. {return false;}
    let xy=vec2f(dot(world,view.chart_east.xyz),dot(world,view.chart_north.xyz));
    let radius=max(length(xy),.000001);
    let stretch=mix(1.,atan2(radius,z)/radius,view.viewport.w);
    let screen=view.chart_origin.xy+xy*(stretch/view.viewport.z)*vec2f(1.,-view.chart_origin.z);
    return military_overflow_dry(screen);
}

fn military_cell_dry(index:vec2f,band:f32,step:f32)->bool {
    let span=step/view.military_chart.y;
    let half_band=radians(view.military_chart.x*.5);
    let pole=radians(view.military_chart.z);
    let quadrant=sign(index+vec2f(.5));
    // Compute a shared vertex from its integer index on either side.
    let folded=floor(abs(index+vec2f(.5)));
    let lo=folded*span;
    if lo.x>=half_band {return false;}
    let hi=(folded+vec2f(1.))*span;
    var mid=lo+vec2f(.5*span);
    var top=hi.y;
    let clipped=hi.x>atan(tan(half_band)*cos(hi.y)) || cos(lo.x)*sin(hi.y)>sin(pole);
    if clipped {
        // At the inner easting the band is widest. At the outer easting
        // the latitude cap permits the greatest northing, up to the corner.
        let band_end=acos(clamp(tan(lo.x)/tan(half_band),0.,1.));
        let pole_end=min(asin(min(1.,sin(pole)/cos(hi.x))),atan(tan(pole)/cos(half_band)));
        top=min(top,min(band_end,pole_end));
        if top<=lo.y {return false;}
    }
    // Match MilitaryCell::interior_point. Keep a valid center even when
    // a corner crosses the chart. The west edge is inclusive, the east exclusive.
    let limit=atan(tan(half_band)*cos(mid.y));
    let east=mid.x*quadrant.x;
    if east < -limit || east>=limit || cos(mid.x)*sin(mid.y)>sin(pole) {
        mid.y=.5*(lo.y+top);
        let left=max(lo.x,acos(min(1.,sin(pole)/max(.000001,sin(mid.y)))));
        let right=min(hi.x,atan(tan(half_band)*cos(mid.y)));
        if right<=left {return false;}
        mid.x=.5*(left+right);
    }
    let central=(band+.5)*view.military_chart.x-180.;
    if military_sample_dry(mid*quadrant,central) {return true;}

    // Test the four shared vertices. Clip the two ends of each row to
    // the actual chart so a neighbouring band cannot donate inland points.
    for (var row=0u;row<2u;row++) {
        let y=select(lo.y,top,row==1u);
        var ends=vec2f(lo.x,hi.x);
        if clipped {
            ends.x=max(lo.x,acos(min(1.,sin(pole)/max(.000001,sin(y)))));
            ends.y=min(hi.x,atan(tan(half_band)*cos(y)));
            if ends.y<ends.x {continue;}
        }
        for (var col=0u;col<2u;col++) {
            if military_sample_dry(vec2f(ends[col],y)*quadrant,central) {return true;}
        }
    }
    return false;
}

// The transverse easting limit at a grid northing: the true meridian clip.
fn military_band_limit(north:f32,earth:f32,tan_half_band:f32)->f32 {
    return earth*atan(tan_half_band*cos(north/earth));
}

// Keep a distinct visible ink for narrow edge cells at every magnification.
// The ratio is metric, so changing zoom or tilt does not promote fragments
// into dominant grid lines. Only background ink changes; all cell outlines
// under the pointer or in the selection are drawn by military_mark.
fn military_edge_ink(width:f32,step:f32)->f32 {
    return mix(.24,1.,smoothstep(.06,.38,width/step));
}

fn military_coarse_stroke(chart:vec4f,lat:f32,step:f32,lines:vec2f,seam:f32)->f32 {
    if view.water_clock==0u || view.chart_origin.w>.5 || max(max(lines.x,lines.y),seam)<=0. {
        return 0.;
    }
    let cell=floor(chart.xy/step);
    var ink=0.;
    if max(lines.x,lines.y)>0. {
        // Either incident cell owns the whole edge, including both halves
        // of its antialiased stroke. The fourth cell covers the outer corner.
        if military_cell_dry(cell,chart.z,step) {
            ink=max(lines.x,lines.y);
        } else {
            let side=select(vec2f(-1.),vec2f(1.),fract(chart.xy/step)>=vec2f(.5));
            if lines.x>0. && military_cell_dry(cell+vec2f(side.x,0.),chart.z,step) {ink=lines.x;}
            if lines.y>ink && military_cell_dry(cell+vec2f(0.,side.y),chart.z,step) {ink=lines.y;}
            let corner=min(lines.x,lines.y);
            if corner>ink && military_cell_dry(cell+side,chart.z,step) {ink=corner;}
        }
    }
    if seam>ink {
        // Both charts evaluate the same pair at their shared meridian.
        // Reflect the easting index and wrap the neighbour at the dateline.
        let half_band=radians(view.military_chart.x*.5);
        let phi=radians(lat);
        let boundary=view.military_chart.y*vec2f(asin(cos(phi)*sin(half_band)),
            atan2(sin(phi),cos(phi)*cos(half_band)));
        // The edge on the west belongs to the interval immediately below X.
        // When the two boundaries coincide, floor would sample a zero-area cell.
        let edge=vec2f(ceil(boundary.x/step)-1.,floor(boundary.y/step));
        let count=abs(view.military_chart.w)+1.;
        let west=(chart.z+select(-1.,0.,chart.x>=0.)+count)%count;
        let east=(west+1.)%count;
        if military_cell_dry(edge,west,step) || military_cell_dry(vec2f(-edge.x-1.,edge.y),east,step) {
            ink=seam;
        }
    }
    return ink;
}

// EdgeV2 coordinate mapping. Match military_grid.rs: 50 km mother rows,
// 25/5/1 km subdivisions, and a shared polar latitude in the last rows.
const EDGE_V2_MOTHER:f32 = 50000.;
const EDGE_V2_TAPER_BEGIN:f32 = 8600000.;
const EDGE_V2_TAPER_END:f32 = 8800000.;
const EDGE_V2_CAP:f32 = 8897099.611388745;

// Only the grid uses the integer client position of a native mouse event.
// Shift in screen space before applying pitch and the rotated chart axes.
fn military_edge_v2_world(pixel:vec2f)->vec3f {
    return near_world(floor(pixel));
}

fn military_edge_v2_coordinates(world:vec3f)->vec2f {
    return degrees(vec2f(atan2(world.x,world.z),atan2(world.y,length(world.xz))));
}

struct EdgeV2Row {
    inner:f32,
    outer:f32,
}

fn military_edge_v2_north(raw:f32, phi:f32, earth:f32, half_cos:f32)->f32 {
    let by_lat=earth*atan2(sin(phi),cos(phi)*half_cos);
    return mix(raw,by_lat,smoothstep(EDGE_V2_TAPER_BEGIN,EDGE_V2_TAPER_END,abs(raw)));
}

fn military_edge_v2_row(y:f32, earth:f32, half_tan:f32)->EdgeV2Row {
    let j=floor(y/EDGE_V2_MOTHER);
    let lo=max(j*EDGE_V2_MOTHER,-EDGE_V2_CAP);
    let hi=min((j+1.)*EDGE_V2_MOTHER,EDGE_V2_CAP);
    let width=min(military_band_limit(lo,earth,half_tan),military_band_limit(hi,earth,half_tan));
    let inner=max(0.,floor(width/EDGE_V2_MOTHER)-1.)*EDGE_V2_MOTHER;
    let middle=military_band_limit((lo+hi)*.5,earth,half_tan);
    let redistributed=clamp(floor((middle-inner)/EDGE_V2_MOTHER+.5),1.,2.)*EDGE_V2_MOTHER;
    return EdgeV2Row(inner,inner+redistributed);
}

fn military_edge_v2_east(x:f32, width:f32, row:EdgeV2Row)->f32 {
    if abs(x)<=row.inner {return x;}
    return sign(x)*(row.inner+(abs(x)-row.inner)*(row.outer-row.inner)/(width-row.inner));
}

fn military_edge_v2_raw_east(x:f32, width:f32, row:EdgeV2Row)->f32 {
    if abs(x)<=row.inner {return x;}
    return sign(x)*(row.inner+(abs(x)-row.inner)*(width-row.inner)/(row.outer-row.inner));
}

fn military_edge_v2_column(x:f32, row:EdgeV2Row, step:f32)->f32 {
    // East-open/west-closed bands. f32 rounding at the meridian must
    // not create a column outside the valid band.
    return clamp(floor(x/step),-row.outer/step,row.outer/step-1.);
}

fn military_edge_v2_scale(raw:vec2f,y:f32,row:EdgeV2Row,band:f32,phi:f32,
                          world:vec3f,dx:vec3f,dy:vec3f,earth:f32,half:f32)->vec2f {
    // Analytic derivatives in the current band and current mother row.
    // Never finite-difference a coordinate jump across a meridian or T-join.
    let central=radians((band+.5)*view.military_chart.x-180.);
    let east=vec3f(cos(central),0.,-sin(central));
    let forward=vec3f(sin(central),0.,cos(central));
    let z=dot(world,forward);
    let cos2=max(.0001,z*z+world.y*world.y);
    let across=east*inverseSqrt(cos2);
    let along=(vec3f(0.,z,0.)-world.y*forward)/cos2;
    var gx=earth*vec2f(dot(dx,across),dot(dy,across));
    var gy=earth*vec2f(dot(dx,along),dot(dy,along));
    let t=clamp((abs(raw.y)-EDGE_V2_TAPER_BEGIN)/(EDGE_V2_TAPER_END-EDGE_V2_TAPER_BEGIN),0.,1.);
    if t>0. {
        let hc=cos(half);
        let sp=sin(phi);
        let cp=cos(phi);
        let gy_lat=earth*hc*vec2f(dx.y,dy.y)/(max(.01,cp)*(sp*sp+cp*cp*hc*hc));
        let dt=6.*t*(1.-t)*sign(raw.y)/(EDGE_V2_TAPER_END-EDGE_V2_TAPER_BEGIN);
        gy=mix(gy,gy_lat,t*t*(3.-2.*t))+(earth*atan2(sp,cp*hc)-raw.y)*dt*gy;
    }
    if abs(raw.x)>row.inner {
        let ht=tan(half);
        let tangent=ht*cos(y/earth);
        let width=earth*atan(tangent);
        let d_width=-ht*sin(y/earth)/(1.+tangent*tangent);
        let stretch=(row.outer-row.inner)/(width-row.inner);
        gx=stretch*(gx-sign(raw.x)*(abs(raw.x)-row.inner)*d_width*gy/(width-row.inner));
    }
    return max(vec2f(.01),vec2f(length(gx),length(gy)));
}

fn military_edge_v2_raw_at(x:f32, y:f32, row:EdgeV2Row,
                           earth:f32, half_tan:f32, half_cos:f32)->vec2f {
    let along=y/earth;
    let width=military_band_limit(y,earth,half_tan);
    let raw_x=military_edge_v2_raw_east(x,width,row)/earth;
    var raw_y=y;
    if abs(y)>EDGE_V2_TAPER_BEGIN {
        let cx=cos(raw_x);
        // Inverse the smooth polar blend at fixed raw X. Inside the taper
        // this iteration has a near-identity forward derivative, and outside
        // it is already exact. These samples only select nearshore coarse ink.
        for (var i=0u;i<4u;i++) {
            let phi=asin(clamp(cx*sin(raw_y/earth),-1.,1.));
            raw_y+=y-military_edge_v2_north(raw_y,phi,earth,half_cos);
        }
    }
    return vec2f(raw_x,select(along,raw_y/earth,abs(y)>EDGE_V2_TAPER_BEGIN));
}

fn military_edge_v2_cell_dry(index:vec2f,band:f32,step:f32,earth:f32,half:f32)->bool {
    let lo_y=max(index.y*step,-EDGE_V2_CAP);
    let hi_y=min((index.y+1.)*step,EDGE_V2_CAP);
    if lo_y>=hi_y {return false;}
    let lo_x=index.x*step;
    let hi_x=(index.x+1.)*step;
    let half_tan=tan(half);
    let half_cos=cos(half);
    let mid_y=(lo_y+hi_y)*.5;
    let row=military_edge_v2_row(mid_y,earth,half_tan);
    if lo_x < -row.outer || hi_x > row.outer {return false;}
    let central=(band+.5)*view.military_chart.x-180.;
    if military_sample_dry(military_edge_v2_raw_at((lo_x+hi_x)*.5,mid_y,row,earth,half_tan,half_cos),central) {
        return true;
    }
    for (var r=0u;r<2u;r++) {
        let y=select(lo_y,hi_y,r==1u);
        for (var c=0u;c<2u;c++) {
            let x=select(lo_x,hi_x,c==1u);
            if military_sample_dry(military_edge_v2_raw_at(x,y,row,earth,half_tan,half_cos),central) {
                return true;
            }
        }
    }
    return false;
}

fn military_edge_v2_coarse(chart:vec4f,y:f32,row:EdgeV2Row,x:f32,step:f32,
                           lines:vec2f,seam:f32,earth:f32,half:f32)->f32 {
    if view.water_clock==0u || view.chart_origin.w>.5 || max(max(lines.x,lines.y),seam)<=0. {
        return 0.;
    }
    let row_idx=floor(y/step);
    let cell=vec2f(military_edge_v2_column(x,row,step),row_idx);
    var ink=0.;
    if max(lines.x,lines.y)>0. {
        if military_edge_v2_cell_dry(cell,chart.z,step,earth,half) {
            ink=max(lines.x,lines.y);
        } else {
            let side_x=select(-1.,1.,fract(x/step)>=.5);
            if lines.x>0. && military_edge_v2_cell_dry(cell+vec2f(side_x,0.),chart.z,step,earth,half) {
                ink=lines.x;
            }
            if lines.y>0. {
                let side_y=select(-1.,1.,fract(y/step)>=.5);
                let other_north=row_idx+side_y;
                // A neighbouring mother row may have fewer edge columns.
                // Re-index X on its actual side before probing the shore.
                let boundary=round(y/step)*step;
                let half_tan=tan(half);
                let other_row=military_edge_v2_row((other_north+.5)*step,earth,half_tan);
                let other_width=military_band_limit(boundary,earth,half_tan);
                let other_east=military_edge_v2_east(chart.x,other_width,other_row);
                let other_x=military_edge_v2_column(other_east,other_row,step);
                if lines.y>ink && military_edge_v2_cell_dry(vec2f(other_x,other_north),chart.z,step,earth,half) {
                    ink=lines.y;
                }
                let corner=min(lines.x,lines.y);
                let other_side=select(-1.,1.,fract(other_east/step)>=.5);
                if corner>ink && military_edge_v2_cell_dry(vec2f(other_x+other_side,other_north),chart.z,step,earth,half) {
                    ink=corner;
                }
            }
        }
    }
    if seam>ink {
        let count=abs(view.military_chart.w)+1.;
        let west=(chart.z+select(-1.,0.,chart.x>=0.)+count)%count;
        let east=(west+1.)%count;
        let edge=row.outer/step;
        if military_edge_v2_cell_dry(vec2f(edge-1.,row_idx),west,step,earth,half)
            || military_edge_v2_cell_dry(vec2f(-edge,row_idx),east,step,earth,half) {ink=seam;}
    }
    return ink;
}

fn military_edge_v2_mark(mark:MilitaryMark,chart:vec4f,y:f32,width:f32,phi:f32,world:vec3f,
                         dx:vec3f,dy:vec3f,earth:f32,half:f32,clip_px:f32)->vec2f {
    if mark.cell.w==0. || mark.band.y!=0u || mark.band.x!=u32(chart.z) {return vec2f(0.);}
    // Marks can straddle a mother-row boundary. Use the marked cell's
    // own transform there, never the neighbouring row's X coordinate.
    let row=military_edge_v2_row((mark.cell.y+.5)*mark.cell.z,earth,tan(half));
    let point=vec2f(military_edge_v2_east(chart.x,width,row),y);
    let scale=military_edge_v2_scale(chart.xy,y,row,chart.z,phi,world,dx,dy,earth,half);
    return military_mark(mark,point,u32(chart.z),false,scale,clip_px);
}

// Keep the original offshore coverage. On land carry distance out to
// the pale shoulder so both inks follow exactly the same clipped line.
fn military_grid_stroke(gap:vec2f,dry:bool)->vec2f {
    if dry {return max(vec2f(0.),vec2f(1.)-gap/1.82);}
    return vec2f(1.)-smoothstep(vec2f(.15),vec2f(1.08),gap);
}

fn military_grid_ink(base:vec3f,stroke:f32,fade:f32,dry:bool,coarse:bool)->vec3f {
    if dry {
        // A fixed dark centre remains legible across snow and bare soil.
        // Its light surround separates it from woodland without switching
        // the polarity of individual pixels as the underlying terrain moves.
        let distance=1.82*(1.-stroke);
        let core=1.-smoothstep(.21,1.12,distance);
        let rim=(1.-smoothstep(.72,1.82,distance))*(1.-core);
        let paper=mix(base,vec3f(.87,.94,.76),.38*rim*fade);
        return mix(paper,vec3f(.037,.143,.115),select(.61,.56,coarse)*core*fade);
    }
    let bright=smoothstep(.51,.66,dot(base,vec3f(.24,.66,.10)));
    let line=mix(vec3f(.79,.90,.69),vec3f(.063,.193,.151),bright);
    return mix(base,line,stroke*.17*fade);
}

// Only the marked forest pass reads this per-fragment value. Both charts
// reach this function after the live QWG and overflow land tests.
var<private> military_stroke:f32;

fn military_cell_ink(base:vec3f,hover:vec2f,selected:vec2f,fade:f32)->vec3f {
    military_stroke=max(hover.y,selected.y)*fade;
    // Use the centre and shoulder of the existing edge mask for a
    // luminous stroke and a dark keyline without moving the cell edge.
    var c=base;
    if hover.x>0. {
        c=mix(c,vec3f(.09,.59,.26),.16*hover.x*fade);
        c=mix(c,vec3f(.015,.185,.105),smoothstep(.02,.50,hover.y)*fade);
        c=mix(c,vec3f(.51,1.,.60),smoothstep(.57,.98,hover.y)*fade);
    }
    if selected.x>0. {
        let cell_px=view.military_selected.cell.z/(view.viewport.z*EARTH);
        let fill_opacity=mix(.27,.125,smoothstep(60.,220.,cell_px));
        c=mix(c,vec3f(.32,.16,.68),fill_opacity*selected.x*fade);
        c=mix(c,vec3f(.173,.057,.346),smoothstep(.02,.50,selected.y)*fade);
        c=mix(c,vec3f(.89,.755,1.),smoothstep(.57,.98,selected.y)*fade);
    }
    return c;
}

fn military_edge_v2_shade(base:vec3f,ll:vec2f,world:vec3f,dx:vec3f,dy:vec3f,
                          dry:bool,coarse:bool,mpp:f32)->vec3f {
    if !dry && !coarse {return base;}
    let fade=1.-smoothstep(3200.,5000.,mpp);
    if abs(ll.y)>view.military_chart.z {
        // The latitude limit cuts through pixels. Keep only the outer
        // half of its existing land stroke, never a cell or a mark.
        if !dry {return base;}
        let delta=abs(abs(world.y)-sin(radians(view.military_chart.z)));
        let px=delta/max(1.e-9,length(vec2f(dx.y,dy.y)));
        let cap=military_grid_stroke(vec2f(px),true).y;
        if cap<=0. {return base;}
        return military_grid_ink(base,cap,fade,true,coarse);
    }
    let step=view.map_style.w;
    let earth=view.military_chart.y;
    let half=radians(view.military_chart.x*.5);
    let phi=radians(ll.y);
    let chart=military_point(ll);
    let y=clamp(military_edge_v2_north(chart.y,phi,earth,cos(half)),-EDGE_V2_CAP,EDGE_V2_CAP);
    let half_tan=tan(half);
    let row=military_edge_v2_row(y,earth,half_tan);
    let width=military_band_limit(y,earth,half_tan);
    let x=military_edge_v2_east(chart.x,width,row);
    let scale=military_edge_v2_scale(chart.xy,y,row,chart.z,phi,world,dx,dy,earth,half);
    let point=vec2f(x,y);
    let gap=abs(fract(point/step+vec2f(.5))-.5)*step/scale;
    var lines=military_grid_stroke(gap,dry);
    // Outer edges are the shared meridian, not two independently drawn
    // transverse strokes. Keep actual internal columns and all row joins.
    if abs(round(x/step)*step)>=row.outer {lines.x=0.;}
    if abs(round(y/step)*step)>EDGE_V2_CAP {lines.y=0.;}
    var seam_px=1.e6;
    if chart.w<step+4.*max(scale.x,scale.y) {
        let meridian=radians((chart.z+select(0.,1.,chart.x>=0.))*view.military_chart.x-180.);
        let normal=vec3f(cos(meridian),0.,-sin(meridian));
        let transverse=dot(world,normal);
        let per_pixel=earth*length(vec2f(dot(dx,normal),dot(dy,normal)))
            *inverseSqrt(max(.01,1.-transverse*transverse));
        seam_px=chart.w/max(.01,per_pixel);
    }
    let polar_px=(EDGE_V2_CAP-abs(y))/scale.y;
    let bounds=military_grid_stroke(vec2f(seam_px,polar_px),dry);
    let seam=select(.54,1.,dry)*bounds.x;
    let polar=bounds.y;
    var stroke=max(max(lines.x,lines.y),max(seam,polar));
    if !dry && coarse {
        stroke=military_edge_v2_coarse(chart,y,row,x,step,lines,seam,earth,half);
    }
    let c=military_grid_ink(base,stroke,fade,dry,coarse);
    if !dry {return c;}
    let clip=min(seam_px,polar_px);
    let selected=military_edge_v2_mark(view.military_selected,chart,y,width,phi,world,dx,dy,earth,half,clip);
    let hover=military_edge_v2_mark(view.military_hover,chart,y,width,phi,world,dx,dy,earth,half,clip);
    return military_cell_ink(c,hover,selected,fade);
}

fn legacy_military_point(ll:vec2f)->vec2f {
    let phi=radians(clamp(ll.y,-85.,85.));
    let e=.08181919*sin(phi);
    let ts=tan(PI*.25-phi*.5)/pow((1.-e)/(1.+e),.040909595);
    let rho=11754255.426*pow(ts,.725607765);
    let theta=.725607765*radians(ll.x-3.);
    return vec2f(52000.,-262000.)+vec2f(rho*sin(theta),6055612.05-rho*cos(theta));
}

fn military_mark(mark:MilitaryMark,point:vec2f,band:u32,legacy:bool,pixel_m:vec2f,clip_px:f32)->vec2f {
    let same_chart=select(!legacy && mark.band.x==band,legacy,mark.band.y!=0u);
    if mark.cell.w==0. || !same_chart {return vec2f(0.);}
    let edge=min(point-mark.cell.xy*mark.cell.z,(mark.cell.xy+vec2f(1.))*mark.cell.z-point);
    let pixels=edge/pixel_m;
    let distance=min(min(pixels.x,pixels.y),clip_px);
    let inside=smoothstep(-.7,.1,distance);
    return vec2f(inside,inside*(1.-smoothstep(.95,2.4,distance)));
}

fn legacy_country_fill(base:vec3f,ll:vec2f,uv:vec2f,at:vec2i,dims_id:vec2i,id:vec4u,
                       base_mpp:f32,regional:f32,relief_light:f32,datum:vec4f) -> vec3f {
    var color=base;
    let emphasis=select(.18,1.,id.x==u32(view.map_style.x));
    let ink_form=mix(mix(1.,relief_light,.22),relief_light,regional);
    if view.settings.z>.5 && id.x!=0u && datum.a>0. {
        let aspect=flag_aspect();
        var flag_uv=vec2f(0.);
        var span=0.;
        var slot=0u;
        var svg=vec4f(0.,0.,0.,-1.);
        var backing=datum.rgb;
        var resolved=false;
        var frame:vec4f;
        var center:vec2f;
        var controller=id.x;
        if tile.administration.x!=0u && view.administration.w>128u {
            let fine=political_dimensions(true);
            let pixel=ids(vec2i(floor(uv*vec2f(fine))),fine);
            var piece=land_piece(pixel);
            var admin=fixed_admin_id(pixel);
            if admin==0u && tile.administration.x==3u {
                let coarse_admin=fixed_admin_id(id);
                if coarse_admin!=0u {
                    piece=land_piece(id);
                    admin=coarse_admin;
                }
            }
            if admin==0u {
                let sx=select(-1,1,fract(uv.x*f32(dims_id.x))>.5);
                let sy=select(-1,1,fract(uv.y*f32(dims_id.y))>.5);
                let taps=array<vec2i,4>(vec2i(sx,0),vec2i(0,sy),vec2i(-sx,0),vec2i(0,-sy));
                for (var i=0u;i<4u;i++) {
                    let p=ids(at+taps[i],dims_id);
                    let pa=fixed_admin_id(p);
                    if pa!=0u && p.x==id.x {
                        piece=land_piece(p);
                        admin=pa;
                        break;
                    }
                }
            }
            let display=fixed_admin_state(admin).x>>24u;
            if admin!=0u {
                frame=bitcast<vec4f>(palette[piece_row(piece)+1u]);
                center=bitcast<vec2f>(palette[piece_row(piece)].yz);
                let plane=flag_plane(frame,center,ll,base_mpp,aspect);
                flag_uv=cover_uv(frame,center,ll);
                span=plane.z;
                slot=flag_slot(flag_pose(2,i32(display)));
                controller=display;
                backing=flag_backing(display,backing);
                resolved=true;
            }
        }
        if !resolved {
            let row=i32(id.x);
            frame=flag_pose(0,row);
            let transform=flag_pose(1,row);
            let rotation=flag_pose(2,row);
            let east=frame.z+select(0.,360.,frame.z<frame.x);
            center=.5*vec2f(frame.x+east,frame.y+frame.w);
            let plane=flag_plane(frame,center,ll,base_mpp,aspect);
            let rotated=mat2x2f(rotation.xy,vec2f(-rotation.y,rotation.x))*plane.xy;
            flag_uv=flag_uv_from_plane(rotated*sqrt(abs(transform.x*transform.y)),aspect)+transform.zw;
            span=plane.z;
            slot=flag_slot(rotation);
        }
        if controller!=0u && flag_pose(3,i32(controller)).x>0. {
            svg=fixed_flag(controller,frame,center,ll,base_mpp,regional).color;
        }
        let visibility=select(flag_visibility(span,view.viewport.xy),1.,svg.a>=0.);
        var flag=svg;
        if svg.a<0. {flag=political_flag(slot,flag_uv);}
        let print_strength=mix(.62,.82,smoothstep(.60,.96,emphasis))
            *mix(1.,.68,smoothstep(120.,340.,span));
        let weight=mix(1.,flag_weight(base_mpp)*print_strength,regional)*visibility*flag.a*datum.a;
        let regional_tone=mix(vec3f(dot(flag.rgb,vec3f(.2126,.7152,.0722))),flag.rgb,mix(.76,.94,emphasis));
        let peak=max(regional_tone.r,max(regional_tone.g,regional_tone.b));
        let regional_print=regional_tone*(mix(.84,.98,emphasis)/(1.+.25*peak));
        let pigment=mix(flag.rgb,regional_print,regional);
        let printed=mix(pigment*ink_form,terrain_print(base,pigment),regional);
        color=mix(backing,printed,weight);
    }
    return color;
}

fn country_region(pixel:vec4u,fixed:bool) -> vec4u {
    if !fixed { return vec4u(pixel.x,0u,0u,0u); }
    let id=fixed_admin_id(pixel);
    let state=fixed_admin_state(id);
    return vec4u(state.x&0xff00ffffu,state.y,state.z,select(0u,1u,id!=0u));
}

fn country_filter_strength(mpp:f32) -> f32 {
    return 1.-smoothstep(600.,1150.,mpp);
}

fn smooth_country_fill(painted:vec3f,base:vec3f,ll:vec2f,uv:vec2f,at:vec2i,dims:vec2i,
                       primary:vec4u,fixed:bool,mpp:f32,regional:f32,relief:f32) -> vec3f {
    let strength=country_filter_strength(mpp)*select(1.,smoothstep(650.,800.,mpp),fixed);
    if strength<=0. {return painted;}
    // Interpolate color coverage around texel centres; IDs remain exact.
    let grid=uv*vec2f(dims)-.5;
    let cell=vec2i(floor(grid));
    let f=fract(grid);
    var offsets=array<vec2i,4>(vec2i(0,0),vec2i(1,0),vec2i(0,1),vec2i(1,1));
    let weights=vec4f((1.-f.x)*(1.-f.y),f.x*(1.-f.y),(1.-f.x)*f.y,f.x*f.y);
    let region=country_region(primary,fixed);
    var color=painted;
    var own_coverage=1.;
    for (var i=0u;i<4u;i+=1u) {
        let tap=cell+offsets[i];
        let weight=weights[i];
        if all(tap==at) || weight<=0. {continue;}
        let pixel=ids(tap,dims);
        if all(country_region(pixel,fixed)==region) {continue;}
        var neighbor=base;
        if fixed {
            // Filter the stroke only. QWG handles water and unassigned
            // texels must not outline pinholes or borrow a foreign flag.
            if region.w==0u || fixed_admin_id(pixel)==0u {continue;}
            own_coverage-=weight;
            continue;
        } else if pixel.x!=0u {
            let datum=country_ink(pixel.x);
            neighbor=legacy_country_fill(base,ll,uv,tap,dims,pixel,mpp,regional,relief,datum);
            if pixel.x==u32(view.selection.x) {
                neighbor=mix(neighbor,vec3f(1.,.78,.31),.24);
            }
        }
        own_coverage-=weight;
        color+=(neighbor-painted)*weight*strength;
    }
    let d=abs(own_coverage-.5);
    let border=1.-smoothstep(.025,.22,d);
    return mix(color,vec3f(.16,.145,.13),border*strength*.72);
}

// Resolve once in the cached ground pass. One texel stores two independent
// channels, built density and a wider transition to cultivated outskirts.
// Read the same road centreline and park axes used by placement.
fn town_point(at:u32) -> vec2f {
    return vec2f(bitcast<f32>(city_water[at]),bitcast<f32>(city_water[at+1u]));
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

// Decode to areas before interpolating. A rice fraction must not bleed
// from an almost empty cell into a neighbouring wheat-growing region.
fn hyde_cell(p:vec2i,root:u32,dir:u32)->vec3f {
    let tile=vec2u(vec2i((p.x+4320)%4320,clamp(p.y,0,2159)));
    let page=city_water[root+dir+tile.y/12u*360u+tile.x/12u];
    if page==0u {return vec3f(0.);}
    let idx=tile.y%12u*12u+tile.x%12u;
    let bits=city_water[root+page+idx/4u]>>((idx%4u)*8u);
    let q=vec2f(vec2u(bits,bits>>3u)&vec2u(7u))/7.;
    return vec3f(q*q,q.x*q.x*f32((bits>>6u)&3u)/3.);
}

fn hyde_cover(ll:vec2f)->vec3f {
    let size=arrayLength(&city_water);
    if size<64806u {return vec3f(0.);}
    let root=city_water[size-4u];
    let dir=city_water[root+64801u];
    if dir==0u {return vec3f(0.);}
    // North to south, twelve centres per degree, across sparse page seams.
    let pixel=(vec2f(ll.x,-ll.y)+vec2f(180.,90.))*12.-.5;
    let p=vec2i(floor(pixel));
    let f=smoothstep(vec2f(0.),vec2f(1.),fract(pixel));
    return mix(mix(hyde_cell(p,root,dir),hyde_cell(p+vec2i(1,0),root,dir),f.x),
               mix(hyde_cell(p+vec2i(0,1),root,dir),hyde_cell(p+vec2i(1,1),root,dir),f.x),f.y);
}

fn fields_1900(base:vec3f,ll:vec2f,world:vec3f,mpp:f32,snow_cover:f32,suitable:f32)->vec3f {
    if mpp>=145. || suitable<=.001 || view.road_layer.x==4u {return base;}
    let area=hyde_cover(ll);
    let amount=area.x+.60*area.y;
    if amount<=.005 {return base;}
    let arable=area.x/amount;
    let rice=area.z/max(.001,area.x);
    let broad=ground_field(world*(EARTH/1410.));
    let fine=ground_field(world.zxy*(EARTH/230.))*(1.-smoothstep(42.,130.,mpp));
    let moisture=clamp(.46+.64*broad+.33*fine+.19*rice,0.,1.);
    let phase=local_season(ll.y);
    // Two green growing cycles in the tropics, with no winter rest.
    let cycle=1.+.32*sin(PI*(phase+.48*broad));
    let season=select(phase,cycle,abs(ll.y)<23.5);
    let delta=abs(vec4f(0.,1.,2.,3.)-season);
    let w=1.-smoothstep(vec4f(.20),vec4f(.80),min(delta,4.-delta));
    let spring=mix(vec3f(.37,.277,.191),vec3f(.51,.649,.281),moisture);
    let summer=mix(vec3f(.355,.548,.207),vec3f(.204,.478,.241),moisture);
    let harvest=mix(vec3f(.787,.562,.229),vec3f(.886,.753,.34),moisture);
    let fallow=mix(vec3f(.69,.598,.443),vec3f(.556,.482,.356),moisture);
    let crop=spring*w.x+summer*w.y+harvest*w.z+fallow*w.w;
    let meadow=vec3f(.495,.599,.312)*w.x+vec3f(.329,.492,.245)*w.y
        +vec3f(.57,.55,.301)*w.z+vec3f(.598,.539,.405)*w.w;
    // In winter the terrain already contains continuous drift and shade.
    // Let the rows disappear beneath that same snow rather than repainting
    // individual field cells white a second time.
    let snow=snow_cover*clamp(.79+.13*broad+.06*fine,.52,.98);
    // Keep the seasonal colour of dry low-latitude pasture through the
    // close zoom. Cultivated rows and irrigated rice retain more green.
    let straw=(1.-smoothstep(20.,35.,abs(ll.y)))*smoothstep(.006,.142,base.r-base.g)
        *(1.-.57*arable)*(1.-clamp(rice,0.,1.));
    let tint=mix(mix(meadow,crop,arable),base,max(snow,.81*straw));
    let light=clamp(dot(base,vec3f(.28,.57,.15))-.48,-.24,.24);
    let density=smoothstep(.005,.47,amount*(1.+.58*broad+.24*fine));
    let opacity=.73*density*suitable*(1.-smoothstep(65.,145.,mpp))*(1.-.63*snow_cover);
    return mix(base,tint*(1.+.63*light+.095*fine+.055*broad),opacity);
}

fn corridor_list(ll:vec2f,root:u32)->u32 {
    let directory=city_water[root+64800u];
    if directory==0u {return 0u;}
    let cell=vec2u(clamp(floor((ll+vec2f(180.,90.))*16.),vec2f(0.),vec2f(5759.,2879.)));
    let page=city_water[root+directory+cell.y/16u*360u+cell.x/16u];
    if page==0u {return 0u;}
    let row=city_water[root+page+cell.y%16u];
    let bit=1u<<(cell.x%16u);
    if (row&bit)==0u {return 0u;}
    return city_water[root+page+(row>>16u)+countOneBits(row&(bit-1u))];
}

// Between the two ground functions only. The cache still receives RGB.
struct TownSurface {
    color: vec3f,
    frontage: f32,
    stone: vec3f,
    dense: f32,
}

// Ferry, sea and shore transfers never enter the land index.
fn district_ground(base:vec3f,ll:vec2f,world:vec3f,wet:f32,mpp:f32) -> vec3f {
    if wet>=.65 || mpp>=250. || view.road_layer.x==4u {return base;}
    let surface=town_ground(base,ll,world,wet,mpp);
    let town=surface.color;
    if mpp>=145. {return town;}
    let root=city_water[arrayLength(&city_water)-4u];
    let list=corridor_list(ll,root);
    if list==0u {return town;}
    let metres=vec2f(cos(radians(ll.y)),1.)*111195.;
    var best=vec2f(1e15);
    var grade=vec2u(0u);
    var road_axis=vec2f(0.);
    var rail_axis=vec2f(0.);
    var road_delta=vec2f(0.);
    var rail_delta=vec2f(0.);
    var station=0.;
    let runs=city_water[root+list];
    for(var i=0u;i<runs;i++){
        let run=city_water[root+list+1u+i];
        var p=root+(run&0x3fffffu);
        let end=p+3u*(run>>22u);
        var a=(town_point(p)-ll)*metres;
        for(;p<end;p+=3u){
            let b=(town_point(p+3u)-ll)*metres;
            let dir=b-a;
            let len2=max(dot(dir,dir),.001);
            let t=clamp(-dot(a,dir)/len2,0.,1.);
            let delta=a+dir*t;
            a=b;
            let dist=dot(delta,delta);
            let info=city_water[p+2u];
            let kind=info>>31u;
            if dist>best[kind] || (dist==best[kind] && grade[kind]>=(info>>30u)) {continue;}
            best[kind]=dist;
            grade[kind]=info>>30u;
            let axis=dir*inverseSqrt(len2);
            if kind==0u {
                road_axis=axis;
                road_delta=delta;
            } else {
                rail_axis=axis;
                rail_delta=delta;
                station=f32(info&0x3fffffffu)+t*sqrt(len2);
            }
        }
    }
    let px=min(72.,mpp);
    let aa=max(6.,px*.68);
    let fade=(1.-smoothstep(95.,145.,mpp))*(1.-smoothstep(.01,.48,wet));
    let rw=select(max(19.,px*.69),max(31.,px*.94),grade.x==1u);
    let twin=grade.y==3u;
    let ballast=select(max(25.,px*.81),max(39.,px*1.12),twin);
    var road=sqrt(best.x);
    let rail=sqrt(best.y);
    // Displace the road only along shared alignments. A crossing keeps its junction.
    let parallel=smoothstep(.83,.98,abs(dot(road_axis,rail_axis)));
    if parallel>0. && road<310. && rail<310. {
        let normal=vec2f(-rail_axis.y,rail_axis.x);
        let separation=dot(road_delta-rail_delta,normal);
        let offset=max(0.,rw+ballast+px*.48-abs(separation));
        let side=select(-1.,1.,separation>=-1.);
        road_delta+=normal*side*parallel*offset;
        road=length(road_delta);
    }
    let edge=1.-smoothstep(rw-aa*.32,rw+aa,road);
    let core=1.-smoothstep(rw*.48,rw*.83+aa*.28,road);
    let fill=select(vec3f(.623,.505,.364),vec3f(.752,.680,.553),grade.x==1u);
    var lots=town;
    // Reuse the nearest finished street, including its rail setback.
    // The perpendicular and the signed side both flip if a segment is
    // reversed, so the lit side stays continuous along joined streets.
    let reach=88.+68.*surface.dense;
    if surface.frontage>0. && grade.x==1u && road<rw+reach && rail>ballast+aa {
        let normal=vec2f(-road_axis.y,road_axis.x);
        let side=dot(road_delta,normal)/max(aa,road);
        let sun=side*dot(normal,vec2f(-.54,.42));
        let end=1.-smoothstep(0.,rw,abs(dot(road_delta,road_axis)));
        let gap=road-rw;
        let curb=1.-smoothstep(0.,32.,gap);
        let band=1.-smoothstep(22.,88.,gap);
        let flags=mix(town,fill,.29)*(.78+.27*sun+.16*curb);
        // Beyond the flags pick up the courtyard stone, never the road
        // fill. Only overlapping lots carry this tone back to the houses.
        let link=surface.dense*(1.-smoothstep(54.,reach,gap));
        let yard=mix(town,surface.stone*(.84+.15*sun),.68*link);
        let weight=surface.frontage*fade*smoothstep(-aa*.32,aa,gap)*end;
        lots=mix(town,mix(yard,flags,band),weight);
    }
    var color=mix(lots,mix(vec3f(.382,.337,.285),fill,core),edge*fade*.93);
    alpine_normal*=1.-edge*fade;
    if rail<ballast+aa {
        let bed=1.-smoothstep(ballast-aa*.44,ballast+aa,rail);
        alpine_normal*=1.-bed*fade;
        let sleeper=smoothstep(.15,.88,cos(station*.05236))*(1.-smoothstep(34.,64.,mpp));
        let line=abs(rail-select(.0,ballast*.51,twin));
        let track=1.-smoothstep(ballast*.10,ballast*.25+aa*.54,line);
        let gravel=mix(vec3f(.454,.435,.389),vec3f(.268,.219,.174),sleeper);
        let rim=1.-smoothstep(.0,.48+aa/ballast,abs(line/ballast-.32));
        let steel=mix(vec3f(.17,.19,.20),vec3f(.656,.686,.67),rim*.35);
        color=mix(color,mix(gravel,steel,track),bed*fade);
    }
    return color;
}

// Natural relief supplies suitability and elevation for this fragment.
// Apply historical town limits here, after the surveyed surface weights
// are known. Modern built cover extends far beyond the 1900 settlements.
var<private> farm_site:vec2f;
var<private> survey_share:f32;
fn town_ground(base:vec3f,ll:vec2f,world:vec3f,wet:f32,mpp:f32) -> TownSurface {
    if wet>=.65 || mpp>=310. || view.road_layer.x==4u {return TownSurface(base,0.,vec3f(0.),0.);}
    let root=city_water[arrayLength(&city_water)-4u];
    let bin=vec2u(clamp(floor(ll)+vec2f(180.,90.),vec2f(0.),vec2f(359.,179.)));
    var link=city_water[root+bin.y*360u+bin.x];
    var cover=vec2f(0.);
    var stone=vec3f(0.);
    var plaza=0.;
    var park_distance=10.;
    var road_distance=1e6;
    var edge=1e6;

    loop {
        if link==0u {break;}
        let head=root+city_water[root+link];
        link=city_water[root+link+1u];
        let origin=town_point(head);
        let factors=town_point(head+2u);
        let side=city_water[head+4u];
        let radius=bitcast<f32>(city_water[head+6u]);
        let dl=ll-origin;
        let local=vec2f(dl.x-round(dl.x/360.)*360.,dl.y)*factors;
        let metres=111195./factors.y;
        let d=local*metres;
        let r=length(d);
        let interval=bitcast<f32>(city_water[head+10u]);
        let station=r/interval;
        let uv=local+f32(side-1u)*.5;
        let inside=all(uv>=vec2f(0.)) && all(uv<vec2f(f32(side-1u)));
        if !inside && station>=24. {continue;}
        let parks=head+11u+city_water[head+7u]*2u;
        let roads=parks+city_water[head+8u]*4u;
        let count=city_water[head+9u];
        let mask=roads+count*50u;
        edge=min(edge,r-radius);
        if station<24. {
            for(var j=0u;j<count;j++){
                let path=roads+j*50u;
                let gate=town_point(path);
                let limit=length(gate);
                let at=path+u32(station)*2u;
                let start=select(town_point(at),vec2f(0.),station<1.);
                var curve=mix(start,town_point(at+2u),fract(station));
                if limit>0. {
                    if r>=limit {road_distance=min(road_distance,distance(d,gate));continue;}
                    let left=limit-floor(station)*interval;
                    if left<interval {curve=mix(start,gate,fract(station)*interval/max(.01,left));}
                }
                // Interpolated chords fall inside the sampled radius at bends.
                let center=curve*(r/max(.01,length(curve)));
                road_distance=min(road_distance,distance(d,center));
            }
        }
        if !inside {continue;}
        let packed=city_water[mask];
        let texel=vec2f(vec2u(packed&255u,(packed>>8u)&255u))+uv+.5;
        let weight=textureSampleLevel(layouts,linear,texel/256.,i32(packed>>16u)+2,0.).ag;
        // A neighbouring district's diffuse fringe cannot complete a
        // sparse plot. Keep both channels and the paving from one entry.
        if weight.x>cover.x || (weight.x==cover.x && weight.y>cover.y) {
            cover=weight;
            stone=unpack4x8unorm(city_water[head+5u]).rgb;
        }
        for(var k=head+11u;k<parks;k+=2u){
            let dist=length(local-town_point(k))*metres;
            plaza=max(plaza,1.-smoothstep(145.,355.,dist));
        }
        for(var k=parks;k<roads;k+=4u){
            let v=d-town_point(k);
            let axis=town_point(k+2u);
            let pos=vec2f(dot(v,axis),dot(v,vec2f(-axis.y,axis.x))/.62)/dot(axis,axis);
            park_distance=min(park_distance,length(pos));
        }
    }
    // District::lot packs local density in A and wider lot influence in G.
    // Leave gaps between outlying rows open to the recorded fields. The
    // wider mask alone must never lay stone across a valley or a park.
    let open=(1.-smoothstep(.035,.61,cover.x))*(1.-.28*cover.y);
    var ground=fields_1900(base,ll,world,mpp,farm_site.y,farm_site.x*open);
    if edge>=8500. && cover.x<.001 {return TownSurface(ground,0.,vec3f(0.),0.);}
    let fade=(1.-smoothstep(100.,250.,mpp))*(1.-smoothstep(.02,.65,wet));
    // Skip the three detail fields outside the influence of any town feature.
    if cover.x==0. && plaza==0. && park_distance>2.5 && road_distance>300. {
        return TownSurface(mix(base,ground,fade),0.,vec3f(0.),0.);
    }
    let drift=ground_field(world*(EARTH/790.));
    let fine=ground_field(world.zxy*(EARTH/186.)+vec3f(1.6,4.7,2.2));
    let grain=ground_field(world.yzx*(EARTH/91.));
    let lane=1.-smoothstep(.012,.085+.001*mpp,abs(fine+.29*drift));
    let urban=cover.x*(.54+.46*cover.y);
    let court=clamp(.65+.53*drift+.32*fine+.14*lane,.22,.97);
    let paving=stone*(.95+.093*grain+.14*drift)+lane*.057+.073*fine;
    // Preserve the local snow and relief between buildings. The roads
    // and plazas below remain readable across the partly covered yards.
    let snow=farm_site.y;
    ground=mix(ground,paving,urban*court*(1.-.66*snow));
    let lawn=vec3f(.28,.39,.23)+.096*drift+.058*fine;
    let park=1.-smoothstep(.79,1.16,park_distance+drift*.31+fine*.18);
    ground=mix(ground,lawn,park*(.91-.70*snow));
    let main=max(urban,.24*cover.y);
    let half_width=mix(14.,39.+drift*9.,main);
    let shoulder=max(9.,mpp*.73);
    let stripe=1.-smoothstep(half_width-shoulder,half_width+shoulder,road_distance);
    let verge=1.-smoothstep(half_width+9.,half_width+38.,road_distance);
    let flagstone=mix(stone,vec3f(.72,.69,.59),.52)+grain*.036+lane*.022;
    let avenue=mix(vec3f(.636,.568,.484),flagstone,urban);
    ground=mix(ground,stone*.91+grain*.035,verge*main*(.30-.20*snow));
    ground=mix(ground,avenue,stripe*(.49+.39*main)*(1.-smoothstep(6800.,8500.,edge)));
    ground=mix(ground,flagstone,plaza*(.83-.32*snow));
    alpine_normal*=1.-clamp(max(max(cover.x,park),max(plaza,max(verge,stripe)))*fade,0.,1.);
    let frontage=select(0.,smoothstep(.24,.87,urban)*(1.-.74*snow),
        wet==0. && park==0. && park_distance>1. && plaza==0.);
    // A single full lot contributes at most 179/255. Preserve its gaps,
    // and leave the surveyed share of each pixel to the historical map.
    let dense=smoothstep(.71,.99,urban)*(1.-survey_share);
    return TownSurface(mix(base,ground,fade),frontage,stone*(1.+.075*drift+.046*grain),dense);
}

struct NaturalGround {
    terrain: vec4f,
    dry_bank: vec4f,
    edge_pigment: vec4f,
    shelf: f32,
    missing_bank: f32,
    lake_mask: f32,
};

fn natural_ground(ll:vec2f,pixel:vec2f,world:vec3f,shore:Shore,under:vec3f,hints:BankHints) -> NaturalGround {
    var shelf=0.;
    var missing_bank=0.;
    var dry_bank=vec4f(0.);
    // Share the existing overview lookup with the distant water paint.
    let lake_pixel=shore.sample==0u && overview_lake(ll);
    var detail=0.;
    let base=natural_surface_detail(ll,&detail);
    var pigment=vec4f(0.);
    let terrain=water_surface(ll,shore,base,detail,under,0.,pixel,&shelf,&missing_bank,&dry_bank,lake_pixel,hints,&pigment);
    let lake_mask=select(0.,1.,lake_pixel);
    let mpp=view.viewport.z*EARTH;
    if view.close_sample.x>0. && mpp<LAND_DETAIL_MPP {
        let foreshortening=mix(max(.25,dot(world,view.chart_forward.xyz)),1.,view.viewport.w);
        let close=close_terrain(ll,mpp/(foreshortening*max(.3,view.chart_origin.z)),terrain);
        if any(close.rgb!=terrain.rgb) {
            pigment.a=0.;
            dry_bank.a=0.;
            missing_bank=0.;
        }
        return NaturalGround(close,dry_bank,pigment,shelf,missing_bank,lake_mask);
    }
    return NaturalGround(terrain,dry_bank,pigment,shelf,missing_bank,lake_mask);
}

// Fragment-local until the ground bake. No clock or camera-space axis
// belongs in the cache. Only mountain faces and exposed mobile sand
// contribute a signed east/north response. Uncovered pixels stay zero.
var<private> alpine_normal:vec2f;

fn alpine_view()->bool {
    return view.settings.y==0. && view.settings.w<.5 && view.map_style.y>.5
        && view.road_layer.x==0u && view.road_layer.y==0u && view.chart_origin.w==0.
        && view.selection.y==0. && view.selection.z==0. && view.viewport.z*EARTH<125.;
}

fn alpine_light(color:vec3f,world:vec3f)->vec3f {
    if all(abs(alpine_normal)<vec2f(.0001)) {return color;}
    let sun=sun_world();
    let day=smoothstep(-.045,.20,dot(world,sun));
    let east=vec3f(world.z,0.,-world.x)/max(.001,length(world.xz));
    let north=cross(world,east);
    // Leave the projected sun unnormalized so the turn vanishes at zenith.
    let turn=dot(alpine_normal,vec2f(dot(sun,east),dot(sun,north)));
    let change=day*turn*inverseSqrt(1.+2.8*turn*turn);
    let room=1.-smoothstep(.77,1.,max(color.r,max(color.g,color.b)));
    let shade=smoothstep(.04,.32,dot(color,OIL_LUMA));
    return clamp(color+vec3f(.196,.167,.123)*(max(0.,change)*room)
        +vec3f(.188,.156,.112)*(min(0.,change)*shade),vec3f(0.),vec3f(1.));
}

fn bank_relief(ground:NaturalGround,ll:vec2f,world:vec3f,mpp:f32,survey_streets:bool,shore:Shore) -> vec3f {
    // The relief pass uses dry albedo for glaciers and the remaining
    // unassigned share for banks. Keep water out of the dry pigment.
    // Apply its colour change to the dry area only, once, in every pass.
    let terrain=ground.terrain;
    let dry=ground.dry_bank.a>0. && mpp<820.;
    let source=select(terrain,vec4f(ground.dry_bank.rgb,0.),dry);
    // Beyond the close bank pass only the seasonal wash needs the
    // unmixed dry pigment. Keep all other relief on its original input.
    let surface=landscape_relief(source.rgb,ll,world,source.a,mpp,survey_streets,
        ground.shelf,ground.missing_bank,ground.dry_bank);
    if terrain.a>0. || shore.wet>0. || shore.basin>1u || dry || ground.edge_pigment.a>0.
        || ground.missing_bank>0. || survey_share>0. {
        alpine_normal=vec2f(0.);
    }
    let weight=(1.-terrain.a)*(1.-smoothstep(.48,.65,terrain.a));
    if !dry {return surface;}
    let pigment=terrain.rgb+(surface-source.rgb)*weight;
    // A subpixel inland reach may contribute only the diagonal part of
    // the screen filter against bright relief. Use the actual difference
    // from this pixel's lit dry bank. Below .48 coverage the dry component
    // cancels exactly, so the correction vanishes with the wet fraction.
    if terrain.a<.38 && shore.basin==3u && (shore.sample&3u)==1u && mpp<405.
        && ground.shelf==0. && ground.missing_bank==0. && view.settings.y<.5
        && view.map_style.y>.5 && view.chart_origin.w==0. && view.road_layer.x==0u {
        let bright=smoothstep(.47,.79,min(surface.r,surface.g));
        let feather=1.-smoothstep(.11,.38,terrain.a);
        let scale=(.43+.45*smoothstep(55.,125.,mpp))*(1.-smoothstep(245.,405.,mpp));
        let contrast=clamp(surface-pigment,vec3f(0.),vec3f(.13));
        return pigment-contrast*(bright*feather*scale);
    }
    return pigment;
}

fn lit_surface(rgb:vec3f,world:vec3f,normal:vec3f,water:f32,lighting:f32,mpp:f32) -> vec3f {
    let color=theme_grade_color(rgb,world,water);
    var solar=lighting;
    if map_theme().realistic < .5 {
        solar=mix(lighting,oil_s(7000.,12500.,mpp),oil_dry(water));
    }
    return mix(color,solar_ground(color,normal,water),solar);
}

fn economic_paper(color:vec3f,water:f32,mpp:f32) -> vec3f {
    let paper=mix(color,vec3f(.24,.31,.32),.29);
    return mix(color,paper,(1.-water)*smoothstep(2040.,5000.,mpp*80.));
}

fn cacheable_land(shore:Shore) -> bool {
    return view.water_clock!=0u && (shore.sample&3u)==1u && shore.wet==0.
        && water_weight(shore.sample)==1.;
}

// A temporary pan may filter dry pigment only. Check the source texels
// individually: filtered alpha could round a small invalid weight to zero.
fn dry_pan_color(pixel:vec2f,ll:vec2f) -> vec4f {
    let invalid=vec4f(0.,0.,0.,1.);
    let shift=tile.edge_ready.zw;
    let lo=vec2i(pixel)+vec2i(floor(shift));
    let hi=vec2i(pixel)+vec2i(ceil(shift));
    if any(lo<vec2i(0)) || any(hi>=vec2i(view.viewport.xy)) {return invalid;}
    // The current QPK footprint must itself be dry and complete. With no
    // close survey or lower LOD contribution this also excludes bank relief.
    let level=u32(view.map_style.z);
    if view.close_sample.x!=0. || natural_lod_weight(level)!=1. {return invalid;}
    let page=natural_page(natural_uv(ll),level,false);
    if page.coverage!=1. || natural_page_sample(page,vec2f(0.)).a!=0. {return invalid;}
    let a=textureLoad(city_data,lo,0);
    let d=textureLoad(city_data,hi,0);
    if a.a!=0. || d.a!=0. {return invalid;}
    let f=fract(shift);
    if lo.y==hi.y {return vec4f(mix(a.rgb,d.rgb,f.x),0.);}
    if lo.x==hi.x {return vec4f(mix(a.rgb,d.rgb,f.y),0.);}
    let b=textureLoad(city_data,vec2i(hi.x,lo.y),0);
    let c=textureLoad(city_data,vec2i(lo.x,hi.y),0);
    if b.a!=0. || c.a!=0. {return invalid;}
    return vec4f(mix(mix(a.rgb,b.rgb,f.x),mix(c.rgb,d.rgb,f.x),f.y),0.);
}

fn shade_map(ll:vec2f, uv:vec2f, pixel:vec2f, normal_world:vec3f, normal_view:vec3f, shore:Shore,
             survey_streets:bool, grid_world:vec3f, world_dx:vec3f, world_dy:vec3f,hints:BankHints) -> vec3f {
    let draw_grid=view.settings.y>2.5 && view.map_style.w>0.;
    let coarse_grid=draw_grid && view.map_style.w>=25000.;
    let dims=vec2f(tile.administration.zy);
    let du=1./dims;
    let lat=radians(ll.y);
    let metres=(tile.extent.zw-tile.extent.xy)*111195.*vec2f(max(.035,cos(lat)),1.);
    let dx=max(1.,metres.x*du.x);
    let dy=max(1.,metres.y*du.y);
    let base_mpp=view.viewport.z*EARTH;
    let use_natural=view.map_style.y>.5;
    var data=vec4f(0.);
    var z=0.;
    var color=vec3f(.50,.48,.40);
    var terrain=vec4f(0.);
    var forest=0.;
    var relief_light=1.;
    let has_cover=tile.options.y==1.;
    if !use_natural || view.selection.y>0. {
        data=raw(uv);
        z=height(data);
        var grad=vec2f(0.);
        if !use_natural {
            grad=vec2f(
                height(raw(uv+vec2f(du.x,0.)))-height(raw(uv-vec2f(du.x,0.))),
                height(raw(uv+vec2f(0.,du.y)))-height(raw(uv-vec2f(0.,du.y)))
            )/(2.*vec2f(dx,dy));
        }
        let slope=length(grad);
        let south=select(0.,182.5,ll.y<0.);
        let day=(view.settings.x+south)%365.;
        let cold=.5+.5*cos((day-24.)*.0172142);
        let warm=1.-cold;
        let season_strength=smoothstep(13.,42.,abs(ll.y));
        let lag=max(z,0.)*.015+(abs(ll.y)-46.)*2.7;
        let leaves=smoothstep(79.,127.,day-lag);
        let fall=smoothstep(260.,308.,day+lag*.56);
        let dormant=max(1.-leaves,smoothstep(301.,338.,day+lag*.4));
        let green=mix(vec3f(.55,.64,.39),vec3f(.39,.53,.32),warm);
        let broad=mix(green,mix(vec3f(.65,.46,.26),vec3f(.48,.43,.33),dormant),max(fall,dormant)*season_strength);
        let pine=mix(vec3f(.31,.43,.36),vec3f(.35,.50,.36),warm);
        let crop=mix(vec3f(.66,.64,.48),vec3f(.76,.70,.50),warm);
        let meadow=vec3f(.61,.66,.47);
        let rock=mix(vec3f(.53,.54,.51),vec3f(.78,.74,.65),clamp(z/3900.,0.,1.));
        let log_height=log(1.+max(z,0.)/400.)/log(16.);
        color=mix(mix(vec3f(.41,.45,.37),vec3f(.50,.48,.40),smoothstep(.08,.60,log_height)),
            vec3f(.60,.57,.50),smoothstep(.60,.98,log_height));
        var urban=0.;
        if has_cover {
            let cover_uv=uv;
            let footprint=du*clamp(base_mpp/min(dx,dy),0.,4.)*.45;
            let v=textureSampleLevel(material_data,linear,cover_uv,0.)*.40
                +(textureSampleLevel(material_data,linear,cover_uv+footprint,0.)+textureSampleLevel(material_data,linear,cover_uv-footprint,0.)
                +textureSampleLevel(material_data,linear,cover_uv+vec2f(footprint.x,-footprint.y),0.)
                +textureSampleLevel(material_data,linear,cover_uv+vec2f(-footprint.x,footprint.y),0.))*.15;
            forest=v.x;
            urban=v.z;
            let bare=(1.-smoothstep(.01,.12,v.x))*v.w;
            color=meadow*max(0.,1.-v.x-v.y-v.z)+mix(pine,broad,clamp(.35+v.w*.65,0.,1.))*v.x+
                   crop*v.y+vec3f(.74,.65,.60)*v.z;
            color=mix(color,rock,bare*.75);
            color=mix(color,rock,smoothstep(.31,1.38,slope)*.48*(1.-urban));
        }
        let southward=grad.y/max(.13,slope);
        if !use_natural {
            let snowline=snow_limits(ll.y,.46).y;
            let snow=smoothstep(snowline-190.,snowline+320.,z-160.*southward)*(1.-.53*forest);
            color=mix(color,vec3f(.85,.90,.91),snow*.91);
        }
        let sun=normalize(vec3f(-.69,-.72,1.));
        let normal=normalize(vec3f(-grad*1.5,1.));
        relief_light=clamp(.92+.58*(dot(normal,sun)-sun.z),.48,1.12);
        color *= relief_light;
    }
    // Pages 5 and 6 hold dry colour only. Their owner texture is a
    // placeholder, even where the current shore requires a fresh draw.
    let economic_page=view.settings.y==2. && view.settings.z==0. && view.administration.x!=0u
        && (tile.administration.x==5u || tile.administration.x==6u);
    var dry_cached=false;
    if use_natural {
        // The current QWG sample and chart derivatives still drive all ink.
        if (draw_grid || economic_page) && tile.administration.x==5u && cacheable_land(shore) {
            let old=pixel+tile.edge_ready.zw;
            if all(old>=vec2f(.5)) && all(old<=view.viewport.xy-.5)
                && all(old-tile.edge_ready.xy==pixel-view.chart_origin.xy) {
                let cached=textureLoad(city_data,vec2i(old),0);
                if cached.a==0. {
                    color=cached.rgb;
                    dry_cached=true;
                }
            }
        } else if (draw_grid || economic_page) && tile.administration.x==6u && cacheable_land(shore) {
            let cached=dry_pan_color(pixel,ll);
            if cached.a==0. {
                color=cached.rgb;
                dry_cached=true;
            }
        }
        var reused=dry_cached;
        if tile.administration.x==4u && view.chart_forward.w>.5 {
            let old=pixel*tile.edge_ready.xy+tile.edge_ready.zw;
            if all(old>=vec2f(.5)) && all(old<=view.viewport.xy-.5) {
                // Only reuse interiors. Redraw mixed coverage from current QWG.
                let cached=textureSampleLevel(city_data,linear,old/view.viewport.xy,0.);
                let dry=cached.a<=.60 && shore.wet==0. && (shore.sample&3u)==1u;
                let wet=cached.a==1. && shore.wet==1. && (shore.sample&2u)!=0u;
                // A full QWG water pixel cannot receive political ink. On
                // the regional chart its solar lighting weight is zero.
                if wet && !coarse_grid {return theme_grade_color(cached.rgb,normal_world,1.);}
                if dry || wet {
                    color=cached.rgb;
                    terrain=vec4f(color,select(0.,1.,wet));
                    relief_light=cached.a*2.;
                    reused=true;
                }
            }
        }
        if !reused {
            let ground=natural_ground(ll,pixel,normal_world,shore,color,hints);
            terrain=ground.terrain;
            color=bank_relief(ground,ll,normal_world,base_mpp,survey_streets,shore);
            color=district_ground(color,ll,normal_world,terrain.a,base_mpp);
            if view.chart_origin.w <= .5 {
                color=land_pigment(color,normal_world,terrain.a,base_mpp);
                color=natural_water_color(color,ll,normal_world,pixel,ground.lake_mask,terrain.a,base_mpp,shore);
                color=mix(color,ground.edge_pigment.rgb,ground.edge_pigment.a);
            }
            relief_light=clamp(.57+dot(terrain.rgb,vec3f(.30,.55,.15))*.68,.70,1.19);
        }
    } else if tile.options.y>=5. {
        let level = log2(max(1.,base_mpp/min(dx,dy)));
        let source = textureSampleLevel(material_data,linear,uv,level);
        let encoding = tile.options.y-5.;
        var coverage = source.a;
        var observed = source.rgb;
        var form = 1.;
        if encoding>=6. {
            coverage = smoothstep(.01,.075,source.a);
            form = source.a/.57;
        } else if encoding<5. {
            coverage = smoothstep(.01,.075,source.a);
            form = .4+source.a;
            observed *= form;
        }
        let relief = mix(1.,form,.78);
        color = mix(color,mix(vec3f(.60,.588,.512)*relief,observed,.75),coverage);
        relief_light = mix(relief_light,relief,coverage);
    } else if tile.options.y>1.5 {
        let print=textureSampleLevel(material_data,linear,uv,0.);
        if tile.options.y>2.5 {
            let form=mix(1.,print.a/.57,.78);
            let coverage=smoothstep(.01,.075,print.a);
            color=mix(color,mix(vec3f(.60,.588,.512)*form,print.rgb,.75),coverage);
            relief_light=mix(relief_light,form,coverage);
        }else{
            color=mix(color,mix(vec3f(.60,.588,.512),print.rgb,.75),print.a);
        }
    }
    let legacy_ground_weight=1.-smoothstep(92.,150.,base_mpp);
    if has_cover && legacy_ground_weight>0. && (!use_natural || view.selection.y>0.) {
        let m=ll*111195.*vec2f(cos(lat),1.);
        let detail=(noise(m/43.)-.5)*(1.-smoothstep(9.,43.,base_mpp));
        let grain=(noise(m/239.)-.5)*.022+detail*.039;
        if !use_natural {color+=grain*legacy_ground_weight;}
        for (var i=0u;i<u32(view.selection.y);i++) {
            let edit=view.edits[i];
            let d=(ll-edit.area.xy)*111195.*vec2f(cos(lat),1.)/edit.area.zw;
            if length(d)>1.22 { continue; }
            let a=(1.-smoothstep(.68,1.06,length(d)+.17*(noise(m/160.)-.5)))*forest;
            var ground=mix(vec3f(.63,.53,.43),vec3f(.73,.65,.53),noise(m/171.));
            if edit.state.x>1.5 { ground=mix(ground,vec3f(.72,.66,.57),.48); }
            if edit.state.y>0. {
                let scenario_ink=textureSampleLevel(layouts,linear,d/2.4+.5,i32(edit.state.y)-1,0.);
                let fade=1.-smoothstep(23.,62.,base_mpp);
                let source=max(scenario_ink.x,scenario_ink.y);
                if edit.state.x>1.5 {
                    ground=mix(ground,vec3f(.83,.79,.68),scenario_ink.z*fade*(1.-source));
                    ground=mix(ground,vec3f(.49,.35,.29),scenario_ink.w*fade*(1.-source));
                }
                ground=mix(ground,vec3f(.77,.74,.64),scenario_ink.x*fade);
                ground=mix(ground,vec3f(.54,.49,.43),scenario_ink.y*fade);
            }
            color=mix(color,ground,a*legacy_ground_weight);
        }
    }
    var bridges=0.;
    if tile.options.z>.5 && (!use_natural || view.selection.y>.5) {
        var buildings=textureSampleLevel(city_data,linear,uv,0.).rg;
        let detail=1.-smoothstep(16.,66.,base_mpp);
        var edge=textureSampleLevel(city_data,linear,uv-vec2f(du.x,du.y)*.82,0.).r;
        if tile.options.z==1.25 { buildings=buildings.gr; edge=0.; }
        let shadow=max(0.,edge-buildings.r)*detail;
        color=mix(color,vec3f(.36,.32,.31),shadow*.49);
        if survey_streets {color=mix(color,vec3f(.82,.76,.67),buildings.y*detail*.88);}
        color=mix(color,mix(vec3f(.68,.56,.48),vec3f(.80,.71,.62),max(0.,buildings.r-edge)),buildings.r*detail*.91);
        bridges=buildings.y*detail;
    }
    let surface_water=select(data.b,terrain.a,use_natural);
    let regional=clamp(view.viewport.w,0.,1.);
    let lighting=1.-regional;
    if !dry_cached {
        color=lit_surface(color,normal_world,normal_view,surface_water,lighting,base_mpp);
        color=alpine_light(color,normal_world);
        if view.settings.y==2. {color=economic_paper(color,surface_water,base_mpp);}
    }
    let lit_terrain=color;
    let politics=select(1.,political_opacity(base_mpp),view.settings.y<1.5);
    // The final water mix completely removes ink on opaque ocean. Avoid
    // decoding administrative neighbours there. Regional pages still need
    // their land-gap discard even when the underlying water is opaque.
    let ocean=use_natural && tile.options.w>.5 && terrain.a==1.;
    if !ocean && !economic_page && view.settings.y>.5 && view.settings.y<2.5 && politics>0. && !(view.settings.y<1.5 && water_bit(shore.sample)>0.) {
        let dims_id=political_dimensions(view.administration.x!=0u);
        let at=vec2i(floor(uv*vec2f(dims_id)));
        var id=vec4u(0u);
        if tile.administration.x==4u {
            id.z=resolved_land_piece(vec2i(pixel));
        } else {
            id=ids(at,dims_id);
        }
        if view.administration.x!=0u {
            if view.settings.z>.5 {
                // A water-masked regional page can be empty over QWG land.
                // Keep the overview at this exact point instead of painting bare ground.
                if view.settings.y<1.5 && tile.options.w<.5 && land_piece(id)==0u && use_natural {
                    discard;
                }
                let spacing=metres/vec2f(dims_id);
                // The close political view uses one continuous vector stroke
                // across pages. Keep thematic and distant outlines independent.
                let raster=select(1.,smoothstep(650.,800.,base_mpp),view.settings.y<1.5);
                let resolved=tile.administration.x==4u;
                color=admin_color(color,ll,select(at,vec2i(pixel),resolved),select(dims_id,vec2i(view.viewport.xy),resolved),
                    id,base_mpp,u32(view.map_style.x),regional,relief_light,
                    raster*select(clamp(base_mpp/max(spacing.x,spacing.y),.035,1.),1.,resolved),shore);
            }
        } else {
            let index=(u32(view.settings.y)-1u)*256u+id.x;
            let datum=unpack4x8unorm(palette[index/4u][index%4u]);
            if view.settings.y<1.5 {
                color=legacy_country_fill(color,ll,uv,at,dims_id,id,base_mpp,regional,relief_light,datum);
            } else {
                let ink=mix(vec3f(.58,.58,.52),datum.rgb,datum.a*view.settings.z);
                let economic_weight=.92*smoothstep(log(180.),log(1100.),log(max(base_mpp,1.)));
                color=mix(color,ink,economic_weight*select(0.,1.,id.x!=0u&&view.settings.z>.5));
            }
            if view.settings.z>.5 {
                let adjacent=adjacent_ids(at,dims_id,1).pixels;
                let x=adjacent[0];
                let y=adjacent[1];
                let l=adjacent[2];
                let b=adjacent[3];
                let national=(x.x!=id.x || y.x!=id.x || l.x!=id.x || b.x!=id.x) && id.x!=0u;
                let show_internal=home_admin_lines(id.x,u32(view.map_style.x)) || (id.x!=0u && base_mpp<1550.);
                var admin=false;
                if show_internal && !national && view.settings.y<1.5 && base_mpp<2400. {
                    admin=administrative_edge(id,x) || administrative_edge(id,y)
                        || administrative_edge(id,l) || administrative_edge(id,b);
                    if !admin && tile.administration.x!=0u && view.administration.w>128u
                        && historical_admin_id(id)==0u {
                        let fa=fixed_admin_id(id);
                        if fa!=0u {
                            let fx=fixed_admin_id(x);
                            let fy=fixed_admin_id(y);
                            let fl=fixed_admin_id(l);
                            let fb=fixed_admin_id(b);
                            admin=(fx!=0u && fx!=fa) || (fy!=0u && fy!=fa)
                                || (fl!=0u && fl!=fa) || (fb!=0u && fb!=fa);
                        }
                    }
                }
                if national || admin {
                    let linewidth=clamp(base_mpp/max(dx,dy),.035,1.);
                    let boundary=mix(vec3f(.22,.25,.22),vec3f(.71,.71,.62),regional);
                    let edge_alpha=select(select(.30,.50,id.x!=0u && id.x==u32(view.selection.x))
                        *(1.-smoothstep(950.,1550.,base_mpp)),.74,national);
                    let near=select(0.,country_filter_strength(base_mpp),national && view.settings.y<1.5);
                    color=mix(color,boundary,linewidth*edge_alpha*(1.-near));
                }
                if id.x!=0u && id.x==u32(view.selection.x) {
                    let edge=select(0.,1.-country_filter_strength(base_mpp),national && view.settings.y<1.5);
                    color=mix(color,vec3f(1.,.78,.31),mix(.24,.87,select(edge,1.,national && view.settings.y>=1.5)));
                }
            }
        }
        if view.settings.y<1.5 && view.settings.z>.5 {
            if view.administration.x==0u {
                color=mix(lit_terrain,color,.64);
            }
            if tile.administration.x!=4u {
                color=smooth_country_fill(color,lit_terrain,ll,uv,at,dims_id,id,view.administration.x!=0u,
                    base_mpp,regional,relief_light);
            }
        }
        // A resident QWG water centre is outside the print even where
        // shore antialiasing includes a fraction of the neighbouring land.
        color=mix(lit_terrain,color,politics);
    }
    if use_natural {
        color=mix(color,lit_terrain,terrain.a);
        color=mix(color,vec3f(.69,.67,.59),bridges*terrain.a*.82);
    } else {
        let sea=chart_coastal_water(ll,normal_world,normal_view,pixel,shore);
        let lake=mix(vec3f(.23,.46,.54),solar_ground(vec3f(.23,.46,.54),normal_view,1.),lighting);
        let water=mix(lake,sea,data.a);
        color=mix(color,water,data.b);
        color=mix(color,vec3f(.69,.67,.59),bridges*data.b*.82);
    }
    if view.settings.z>.5 && view.selection.z>0. && politics>0. {
        let fixed=view.administration.z!=0u;
        let dims=political_dimensions(fixed);
        let at=vec2i(floor(uv*vec2f(dims)));
        let pixel=ids(at,dims);
        let id=select(historical_admin_id(pixel),fixed_admin_id(pixel),fixed);
        var owner=pixel.x;
        if fixed {owner=fixed_admin_state(id).x>>24u;}
        if home_admin_lines(owner,u32(view.map_style.x)) && id==u32(view.selection.z) && (fixed || pixel.x==view.administration.y) {
            let adjacent=adjacent_ids(at,dims,1).pixels;
            let x=adjacent[0];
            let y=adjacent[1];
            let l=adjacent[2];
            let b=adjacent[3];
            let legacy_edge=historical_admin_id(x)!=id || historical_admin_id(y)!=id
                || historical_admin_id(l)!=id || historical_admin_id(b)!=id
                || x.x!=pixel.x || y.x!=pixel.x || l.x!=pixel.x || b.x!=pixel.x;
            let fixed_edge=fixed_admin_id(x)!=id || fixed_admin_id(y)!=id
                || fixed_admin_id(l)!=id || fixed_admin_id(b)!=id;
            let edge=select(legacy_edge,fixed_edge,fixed);
            let opacity=select(.08,.88*clamp(base_mpp/max(dx,dy),.12,1.),edge);
            let water=select(terrain.a,select(data.b,terrain.a,use_natural),fixed);
            color=mix(color,vec3f(.97,.77,.34),opacity*politics*(1.-water));
        }
    }
    if draw_grid && view.military_edge_v2.x!=0u {
        // The live shoreline and the overflow mask still belong to the
        // original terrain fragment, including during a water page handoff.
        var mask=shore.sample;
        if base_mpp>=4200. {mask=projected_water_sample(pixel);}
        let dry=(mask&3u)==1u || (mask==0u && military_overflow_dry(pixel));
        let grid_ll=military_edge_v2_coordinates(grid_world);
        return military_edge_v2_shade(color,grid_ll,grid_world,world_dx,world_dy,dry,coarse_grid,base_mpp);
    }
    if draw_grid {
        let chart=military_point(ll);
        var point=chart.xy;
        var step=view.map_style.w;
        var legacy=false;
        if view.military_legacy.w>0. {
            let old_point=legacy_military_point(ll);
            let offset=old_point/view.military_legacy.z-view.military_legacy.xy;
            legacy=all(offset>=vec2f(0.)) && all(offset<vec2f(1.));
            point=select(point,old_point,legacy);
            step=select(step,max(step,25000.),legacy);
        }
        let world_pixel=max(.01,view.military_chart.y*max(length(world_dx),length(world_dy)));
        let pixel_m=select(military_pixel_scale(normal_world,chart.z,world_dx,world_dy),vec2f(world_pixel),legacy);
        // Only the 50/25 km outline can extend into nearshore water.
        // Picking, fills, highlights and tactical lines retain the dry mask.
        var mask=shore.sample;
        if base_mpp>=4200. {mask=projected_water_sample(pixel);}
        let grid_land=(mask&3u)==1u || (mask==0u && military_overflow_dry(pixel));
        // The CPU picks from the QWG class (or its overflow bit), not the
        // fractional paint covering neighbouring shoreline pixels.
        let dry=grid_land;
        let closed=coarse_grid && !legacy;
        if !closed && !dry {return color;}
        let gap=abs(fract(point/step+vec2f(.5))-.5)*step/pixel_m;
        let polar_m=view.military_chart.y*radians(view.military_chart.z-abs(ll.y));
        // The seam is a meridian, not a line of constant transverse easting.
        // Use its own screen normal for line width; both incident charts then
        // agree even at oblique camera angles and at the antimeridian.
        var seam_px=1.e6;
        let near_seam=!legacy && chart.w<step+4.*max(pixel_m.x,pixel_m.y);
        if near_seam {
            let meridian=radians((chart.z+select(0.,1.,chart.x>=0.))*view.military_chart.x-180.);
            let normal=vec3f(cos(meridian),0.,-sin(meridian));
            let transverse=dot(normal_world,normal);
            let scale=view.military_chart.y*length(vec2f(dot(world_dx,normal),dot(world_dy,normal)))
                *inverseSqrt(max(.01,1.-transverse*transverse));
            seam_px=chart.w/max(.01,scale);
        }
        let clip_px=select(min(seam_px,polar_m/pixel_m.y),1.e6,legacy);
        let fade=(1.-smoothstep(3200.,5000.,base_mpp))*select(0.,1.,clip_px>=0.);
        var lines=military_grid_stroke(gap,dry);
        // The shared meridian has one stroke, matching other land edges.
        let seam=select(.54,1.,dry)*military_grid_stroke(vec2f(seam_px),dry).x;
        if near_seam && max(lines.x,lines.y)>0. {
            let earth=view.military_chart.y;
            let tan_half_band=tan(radians(view.military_chart.x*.5));
            if lines.x>0. {
                let limit=military_band_limit(chart.y,earth,tan_half_band);
                let nearest=abs(round(chart.x/step)*step);
                let clearance=limit-nearest;
                // Suppress the outside stroke and resolve subpixel overlaps.
                lines.x*=smoothstep(0.,2.4,clearance/pixel_m.x)*military_edge_ink(clearance,step);
            }
            if lines.y>0. {
                // Clip width belongs to the actual horizontal metric line,
                // not to the fragment that samples its antialiased stroke.
                let row=round(chart.y/step)*step;
                let limit=military_band_limit(row,earth,tan_half_band);
                let inner=floor(limit/step)*step;
                let edge=smoothstep(-pixel_m.x,.6*pixel_m.x,abs(chart.x)-inner);
                lines.y*=mix(1.,military_edge_ink(limit-inner,step),edge);
            }
        }
        let polar_fade=smoothstep(0.,min(.6*step,8.*pixel_m.y),polar_m);
        var stroke=0.;
        if closed && fade>0. {
            stroke=military_coarse_stroke(chart,ll.y,step,lines,seam)*polar_fade;
        } else {
            stroke=max(lines.x,lines.y);
            if !legacy {stroke=max(stroke,seam)*polar_fade;}
        }
        // Retain the full cell outline while subduing its step over water.
        color=military_grid_ink(color,stroke,fade,dry,closed);
        if !dry {return color;}
        let selected=military_mark(view.military_selected,point,u32(chart.z),legacy,pixel_m,clip_px);
        let hover=military_mark(view.military_hover,point,u32(chart.z),legacy,pixel_m,clip_px);
        color=military_cell_ink(color,hover,selected,fade);
    }
    return color;
}
// Park masks use the covered fraction of each mip texel. The masks and the
// near trees are generated together from the same paths and planting plan.
fn park_mask_level(uv:vec2f,base:u32,side:u32,level:u32) -> vec4f {
    let width=side>>level;
    let start=base+4u*(side*side-width*width)/3u;
    let point=clamp(uv*f32(width)-.5,vec2f(0.),vec2f(f32(width-1u)));
    let low=vec2u(point);
    let high=min(low+1u,vec2u(width-1u));
    let row_start=start+low.y*width;
    let row_end=start+high.y*width;
    let t=fract(point);
    let a=mix(unpack4x8unorm(city_water[row_start+low.x]),unpack4x8unorm(city_water[row_start+high.x]),t.x);
    let b=mix(unpack4x8unorm(city_water[row_end+low.x]),unpack4x8unorm(city_water[row_end+high.x]),t.x);
    return mix(a,b,t.y);
}

fn park_layout(ll:vec2f,mpp:f32) -> vec4f {
    let base=city_water[arrayLength(&city_water)-1u];
    for (var site=0u;site<city_water[base];site+=1u) {
        let header=base+1u+site*8u;
        let center=vec2f(bitcast<f32>(city_water[header]),bitcast<f32>(city_water[header+1u]));
        let scale=vec2f(bitcast<f32>(city_water[header+2u]),bitcast<f32>(city_water[header+3u]));
        let uv=(ll-center)*scale+.5;
        if any(uv<vec2f(0.)) || any(uv>=vec2f(1.)) {continue;}
        let side=city_water[header+4u];
        let first=base+city_water[header+5u];
        let mip=clamp(log2(mpp*.5),0.,log2(f32(side)));
        let level=u32(mip);
        var cover=park_mask_level(uv,first,side,level);
        if fract(mip)>.001 {
            cover=mix(cover,park_mask_level(uv,first,side,level+1u),fract(mip));
        }
        return cover;
    }
    return vec4f(0.);
}

fn park_coverage(ll:vec2f,mpp:f32) -> vec4f {
    if mpp>=42. {return vec4f(0.);}
    return park_layout(ll,mpp)*(1.-smoothstep(20.,42.,mpp));
}

fn park_pigment(cover:vec4f,earth:vec3f,mpp:f32) -> vec3f {
    let turf=vec3f(.461,.525,.344)*(1.+material_grain(earth,mpp,GRASS,18.,5.)*.39);
    let gravel=vec3f(.651,.611,.519)*(1.+material_grain(earth,mpp,GRAVEL,8.,4.)*.37);
    let water=vec3f(.250,.359,.364);
    let canopy=vec3f(.285,.393,.228);
    let lawn=max(0.,cover.a-cover.g-cover.b-cover.r*.95);
    return turf*lawn+gravel*cover.g+water*cover.b+canopy*cover.r*.95;
}

fn park_ground(color:vec3f,ll:vec2f,earth:vec3f,mpp:f32,shore:Shore) -> vec3f {
    if shore.wet>=1. || mpp>=42. {return color;}
    let cover=park_coverage(ll,mpp);
    if cover.a<=.001 {return color;}
    let visible=cover*((1.-historic_surface_page(ll,mpp).weight)*(1.-shore.wet));
    if visible.a<=.001 {return color;}
    alpine_normal*=1.-visible.a;
    return color*(1.-visible.a)+park_pigment(visible,earth,mpp);
}

// City pages carry feature coverage. Let the QPK pass own the
// continuous ground so loading a local page only reveals buildings and bridges.
struct CityRoadCell {
    point: vec2f,
    low: vec2f,
    high: vec2f,
    begin: u32,
    end: u32,
    page: u32,
    base: u32,
    cell_size: f32,
}

fn road_sources() -> u32 {
    return city_water[arrayLength(&city_water)-3u];
}

fn road_source_row(directory: u32, i: u32) -> u32 {
    // Share the runtime directory appended in render.rs.
    return directory+2u+10u*i;
}

fn road_source_point(ll: vec2f, source: u32) -> vec2f {
    let header=city_water[source];
    let origin=vec2f(bitcast<f32>(city_water[header]),bitcast<f32>(city_water[header+1u]));
    let scale=vec2f(bitcast<f32>(city_water[header+2u]),bitcast<f32>(city_water[header+3u]));
    let offset=ll-origin;
    return vec2f(offset.x-360.*round(offset.x/360.),offset.y)*scale;
}

fn city_road_cell(point: vec2f, source: u32, level: u32) -> CityRoadCell {
    let header=city_water[source];
    let low=vec2f(bitcast<f32>(city_water[header+4u]),bitcast<f32>(city_water[header+5u]));
    let high=vec2f(bitcast<f32>(city_water[header+6u]),bitcast<f32>(city_water[header+7u]));
    if any(point<low) || any(point>=high) {return CityRoadCell(point,low,high,0u,0u,0u,0u,1.);}
    let road=city_water[source+1u+level];
    let cell_size=array<f32,4>(64.,128.,256.,384.)[level];
    let cell=vec2u((point-low)/cell_size);
    let at=road+2u+2u*(cell.y*city_water[road]+cell.x);
    return CityRoadCell(point,low,high,city_water[at],city_water[at+1u],road,0u,cell_size);
}

fn city_road_edge(point: vec2f, segment: u32) -> f32 {
    let a=vec2f(bitcast<f32>(city_water[segment]),bitcast<f32>(city_water[segment+1u]));
    let b=vec2f(bitcast<f32>(city_water[segment+2u]),bitcast<f32>(city_water[segment+3u]));
    let d=b-a;
    let station=clamp(dot(point-a,d)/max(.0001,dot(d,d)),0.,1.);
    return length(point-a-station*d)-bitcast<f32>(city_water[segment+4u]);
}

struct FieldRoad {
    clearance: f32,
    station: f32,
    side: f32,
    along: vec2f,
}

fn nearest_field_road(cell: CityRoadCell, begin: u32, end: u32, previous: FieldRoad) -> FieldRoad {
    var result = previous;
    for (var i=begin;i<end;i+=6u) {
        if (city_water[i+5u]&4u)!=0u {continue;}
        let a=vec2f(bitcast<f32>(city_water[i]),bitcast<f32>(city_water[i+1u]));
        let b=vec2f(bitcast<f32>(city_water[i+2u]),bitcast<f32>(city_water[i+3u]));
        let tangent=b-a;
        let length_squared=dot(tangent,tangent);
        if length_squared<.0001 {continue;}
        let station=clamp(dot(cell.point-a,tangent)/length_squared,0.,1.);
        let offset=cell.point-a-tangent*station;
        let clearance=length(offset)-bitcast<f32>(city_water[i+4u]);
        if clearance>=result.clearance {continue;}
        let unit = normalize(tangent);
        let along = select(-unit,unit,select(unit.y,unit.x,abs(unit.x)>=abs(unit.y))>=0.);
        let normal = vec2f(-along.y,along.x);
        result=FieldRoad(clearance,dot(cell.point-offset,along),dot(offset,normal),along);
    }
    return result;
}

fn field_road(ll: vec2f, radius: f32) -> FieldRoad {
    var result = FieldRoad(radius,0.,0.,vec2f(0.));
    let sources=road_sources();
    for (var i=0u;i<city_water[sources];i++) {
        let source=road_source_row(sources,i);
        let cell=city_road_cell(road_source_point(ll,source),source,0u);
        if cell.page==0u {continue;}
        result=nearest_field_road(cell,cell.begin,cell.end,result);
        // The index includes a twelve-metre verge. A frontage that
        // reaches farther needs the adjacent cells as well.
        let beyond=max(0.,result.clearance-12.);
        if beyond<=.001 {continue;}
        let p=(cell.point-cell.low)/cell.cell_size;
        let delta=vec2f(beyond/cell.cell_size);
        let width=city_water[cell.page];
        let first=vec2u(max(vec2f(0.),floor(p-delta)));
        let last=min(vec2u(p+delta),vec2u(width-1u,city_water[cell.page+1u]-1u));
        let middle=vec2u(p);
        for (var y=first.y;y<=last.y;y++) {
            for (var x=first.x;x<=last.x;x++) {
                if all(vec2u(x,y)==middle) {continue;}
                let at=cell.page+2u+2u*(y*width+x);
                result=nearest_field_road(cell,cell.base+city_water[at],cell.base+city_water[at+1u],result);
            }
        }
    }
    return result;
}

const ROAD_MPP: f32 = 300.;

fn road_level(mpp: f32) -> u32 {
    return u32(mpp>=12.)+u32(mpp>=42.)+u32(mpp>=86.);
}

fn road_coverage(mpp: f32) -> vec4f {
    return 1.-smoothstep(vec4f(6.,24.,54.,156.),vec4f(12.,42.,86.,ROAD_MPP),vec4f(mpp));
}

fn road_pixel(distance: f32, radius: f32, footprint: f32) -> f32 {
    // Integrate the strip across the pixel. A subpixel road keeps its
    // position and loses coverage with distance.
    let near=clamp((radius-distance+footprint)/(2.*footprint),0.,1.);
    let far=clamp((-radius-distance+footprint)/(2.*footprint),0.,1.);
    return near-far;
}

fn road_source_edge(point: vec2f, source: u32) -> f32 {
    let low=vec2f(bitcast<f32>(city_water[source+6u]),bitcast<f32>(city_water[source+7u]));
    let high=vec2f(bitcast<f32>(city_water[source+8u]),bitcast<f32>(city_water[source+9u]));
    let edge=min(point-low,high-point);
    return min(edge.x,edge.y);
}

fn road_source_weight(point: vec2f, source: u32, feather: f32) -> f32 {
    return smoothstep(0.,feather,road_source_edge(point,source));
}

fn road_raster_fraction(ll: vec2f) -> f32 {
    if view.road_layer.x==1u || view.road_layer.x>=3u {return 0.;}
    if view.road_layer.x==2u {return 1.;}
    let sources=road_sources();
    let feather=bitcast<f32>(city_water[sources+1u]);
    var surveyed=0.;
    for (var i=0u;i<city_water[sources];i++) {
        let source=road_source_row(sources,i);
        let edge=road_source_edge(road_source_point(ll,source),source);
        // The bounds include an outer feather and the index is sparse at its edge.
        // Keep raster roads across that edge. Vector road ink blends above them.
        surveyed=max(surveyed,smoothstep(2.*feather,3.*feather,edge));
    }
    return 1.-surveyed;
}

fn city_street(ll:vec2f,earth:vec3f,mpp:f32,pixel:vec2f) -> vec4f {
    let overview=view.settings.y>.5;
    let level=road_level(mpp);
    let ranks=road_coverage(mpp);
    let footprint=max(.25,mpp*.57);
    var strength=0.;
    var surface=0u;
    var carriageway=0.;
    var arterial=0.;
    var light_paving=false;
    var dry=-1.;
    let sources=road_sources();
    let feather=bitcast<f32>(city_water[sources+1u]);
    for (var site=0u;site<city_water[sources];site++) {
        let source=road_source_row(sources,site);
        let point=road_source_point(ll,source);
        let support=road_source_weight(point,source,feather);
        if support<=.001 {continue;}
        let cell=city_road_cell(point,source,level);
        if cell.begin==cell.end {continue;}
        let light=city_water[source+5u]!=0u;
        for (var i=cell.begin;i<cell.end;i+=6u) {
            let style=city_water[i+5u];
            let bridge=(style&4u)!=0u;
            let rank=(style>>3u)&3u;
            if overview && rank<2u {continue;}
            let weight=ranks[rank];
            if weight<=.001 {continue;}
            let width=bitcast<f32>(city_water[i+4u]);
            let distance=city_road_edge(cell.point,i)+width;
            let ink=1.+smoothstep(5.,42.,mpp)*select(.38,2.25,rank>=2u);
            var opacity=clamp(road_pixel(distance,width,footprint)*weight*ink,0.,1.)*support;
            if opacity<=.001 {continue;}
            var land=1.;
            if !bridge {
                if dry<0. {dry=city_dry_fraction(ll,screen_shore(pixel,ll,earth));}
                land=dry;
                opacity*=land;
                if opacity<=.001 {continue;}
            }
            let paved=(style&3u)==2u && !bridge && rank>0u;
            // Treat the verge of mapped paved streets as a walkable strip
            // within the mapped width. The carriageway wins at intersections.
            let walk=select(0.,clamp(width*.25,.65,2.2)*(1.-smoothstep(2.6,6.,mpp)),paved && width>2.5);
            let lane=clamp(road_pixel(distance,width-walk,footprint)*weight*ink,0.,1.)*support*land;
            if lane>carriageway || (lane==carriageway && opacity>strength) {
                surface=style&3u;
                arterial=f32(rank)/3.;
                light_paving=light;
            }
            carriageway=max(carriageway,lane);
            strength=max(strength,opacity);
        }
    }
    if strength<=.001 {return vec4f(0.);}
    if overview {return vec4f(city_road(light_paving,arterial),strength);}
    let layers=array<i32,3>(DIRT_ROAD,GRAVEL,SETTS);
    let spans=array<f32,3>(18.,8.,5.);
    let setts=select(vec3f(.620,.601,.564),vec3f(.614,.607,.585),light_paving);
    let paints=array<vec3f,3>(vec3f(.644,.589,.483),vec3f(.627,.607,.551),
        mix(setts,city_road(light_paving,1.),arterial*.28));
    let lane_ink=paints[surface]*(1.+material_grain(earth,mpp,layers[surface],spans[surface],7.)*.68);
    let walk_ink=select(vec3f(.632,.611,.573),vec3f(.693,.661,.608),light_paving)
        *(1.+material_grain(earth,mpp,SETTS,4.,4.)*.34);
    return vec4f(mix(walk_ink,lane_ink,clamp(carriageway/strength,0.,1.)),strength);
}

fn city_ink(ll:vec2f,earth:vec3f,uv:vec2f,mpp:f32,edge_distance:f32,shore:Shore,survey_streets:bool) -> vec4f {
    let historical=tile.options.z>1.5;
    let detail=1.-smoothstep(16.,CITY_INK_MPP,mpp);
    if !historical && detail<=0. {return vec4f(0.);}
    let bias=select(0.,log2(f32(tile.administration.z)/f32(textureDimensions(city_data).x)),historical);
    let du=exp2(-bias)/vec2f(textureDimensions(city_data));
    let pixel_metres=(tile.extent.zw-tile.extent.xy)*du*111195.*vec2f(max(.08,cos(radians(ll.y))),1.);
    let mip=max(0.,log2(mpp/max(1.,min(pixel_metres.x,pixel_metres.y))));
    if view.settings.y>.5 && view.road_layer.x!=2u && mpp>280. {
        // Thematic views keep a block silhouette and use the main-road layer.
        if shore.wet>=1. || (tile.options.z>3.5 && tile.options.z<4.5) {return vec4f(0.);}
        if tile.options.z==1.25 {return vec4f(0.);}
        let blocks=textureSampleLevel(city_data,linear,uv,max(3.,mip+.8)-bias).r;
        if blocks<=.001 {return vec4f(0.);}
        let dry=city_dry_fraction(ll,shore);
        let support=smoothstep(0.,360.,edge_distance);
        return vec4f(.53,.50,.45,blocks*dry*support*.49);
    }
    let historic=historic_surface_page(ll,mpp).weight;
    let legacy_ground=1.-historic;
    if tile.options.z>4.5 && legacy_ground==0. {return vec4f(0.);}
    var buildings=textureSampleLevel(city_data,linear,uv,mip-bias).rg;
    // On road-only surveys the green BC5 plane is bound directly as BC4.
    if tile.options.z==1.25 {buildings=buildings.gr;}
    if tile.options.z>3.5 && tile.options.z<4.5 {
        let major=buildings.r;
        let local=buildings.g*(1.-smoothstep(34.,98.,mpp));
        let road=major+local*(1.-major);
        if road==0. || shore.wet>=1. {return vec4f(0.);}
        let fallback=road_raster_fraction(ll);
        if fallback<=.001 {return vec4f(0.);}
        let legacy_street=1.-historic*historic_street_weight(mpp,true);
        if legacy_street==0. {return vec4f(0.);}
        let surface=mix(city_road(true,major/max(.001,road)),vec3f(.674,.660,.631),
            smoothstep(5.,17.,mpp));
        let grain=material_grain(earth,mpp,SETTS,5.,7.);
        let dry=city_dry_fraction(ll,shore);
        return vec4f(surface*(1.+grain*.52),road*smoothstep(0.,160.,edge_distance)*legacy_street*fallback*dry);
    }
    if !survey_streets && !historical {
        buildings.g=0.;
    } else if buildings.g>.001 && tile.options.z<4.5 {
        buildings.g*=road_raster_fraction(ll);
    }
    if buildings.g==0. && legacy_ground==0. {return vec4f(0.);}
    if tile.options.z>4.5 && buildings.r==0. {return vec4f(0.);}
    let feature=max(buildings.r,buildings.g);
    if tile.options.z>2.5 && feature==0. {return vec4f(0.);}
    var edge=0.;
    var blocks=0.;
    if tile.options.z<=2.5 || feature<=.001 {
        let offset=max(1.,exp2(mip)*.46);
        edge=textureSampleLevel(city_data,linear,uv-du*offset,mip-bias).r;
        blocks=textureSampleLevel(city_data,linear,uv,max(3.,mip+.8)-bias).r;
        if tile.options.z==1.25 {edge=0.; blocks=0.;}
        if max(feature,max(edge,blocks))<=.001 {return vec4f(0.);}
    }
    let court=vec3f(.602,.589,.550)*(1.+material_grain(earth,mpp,SETTS,13.,8.)*.38);
    if tile.options.z>4.5 {
        // Known gardens trump generalized block shading. The surveyed
        // streets and the individual building meshes still draw above it.
        let coverage=buildings.r;
        let dry=city_dry_fraction(ll,shore);
        let interior=clamp(buildings.g/max(.001,coverage),0.,1.);
        let middle=smoothstep(5.,17.,mpp);
        let roofs=mix(city_roof(true)*.94,city_roof(true)*1.15,interior);
        let surface=mix(court,roofs,middle);
        let opacity=dry*coverage*mix(.48,.88,middle)*smoothstep(0.,200.,edge_distance)
            *(1.-park_coverage(ll,mpp).a)*legacy_ground;
        return vec4f(surface,opacity);
    }
    if tile.options.z>2.5 {
        // The generalized historical survey supplies the outer built area.
        let dry=city_dry_fraction(ll,shore);
        let support=smoothstep(0.,420.,edge_distance);
        let built=dry*buildings.r*mix(.17,.66,smoothstep(32.,155.,mpp))*(1.-park_coverage(ll,mpp).a)*legacy_ground;
        let street=dry*buildings.g*.43*(1.-smoothstep(54.,163.,mpp))*smoothstep(480.,7200.,edge_distance);
        let surface=mix(court,city_roof(true)*1.23,smoothstep(14.,95.,mpp));
        let alpha=built*(1.-street)+street;
        let color=surface*built*(1.-street)+city_road(true,.78)*street;
        return vec4f(color/max(.0001,alpha),alpha*support);
    }

    // London uses the area of the Ordnance Survey footprints and streets.
    // Keep the footprint average intact even after individual roofs become subpixel.
    let base=natural_surface(ll);
    var terrain=vec4f(base.rgb,shore_coverage(shore,base.a));
    if view.map_style.z>=6. {
        terrain=close_terrain(ll,mpp/max(.3,view.chart_origin.z),terrain);
    }
    let dry=1.-terrain.a;
    let support=smoothstep(0.,mix(310.,620.,blocks),edge_distance);
    let roof_alpha=dry*buildings.r*select(detail,smoothstep(2.,9.,mpp),historical)*legacy_ground;
    let shadow=dry*max(0.,edge-buildings.r)*.44*(1.-smoothstep(52.,145.,mpp))*legacy_ground;
    let paved=dry*blocks*mix(.25,.70,smoothstep(5.,19.,mpp))*(1.-smoothstep(54.,165.,mpp))*legacy_ground;
    let main=smoothstep(.18,.67,buildings.g);
    let road_weight=mix(1.-smoothstep(45.,128.,mpp),1.-smoothstep(95.,315.,mpp),main);
    let legacy_street=1.-historic*historic_street_weight(mpp,false);
    let road=dry*buildings.g*road_weight*select(1.,legacy_street,historical);
    let roof_color=mix(city_roof(false)*.91,city_roof(false)*1.10,buildings.r);
    let paving=mix(terrain.rgb,court-vec3f(.046,.044,.028),.74);
    let shadow_color=city_roof(false)*.72;
    let covered=(paved*(1.-shadow)+shadow)*(1.-roof_alpha)+roof_alpha;
    let base_color=(paving*paved*(1.-shadow)+shadow_color*shadow)*(1.-roof_alpha)+roof_color*roof_alpha;
    let alpha=covered*(1.-road)+road;
    let street_paint=smoothstep(5.,18.,mpp);
    let road_ink=mix(city_road(false,main),vec3f(.695,.672,.623),mix(street_paint,max(street_paint,.74),historic));
    let color=base_color*(1.-road)+road_ink*road;
    return vec4f(color/max(.0001,alpha),alpha*support);
}

// Same inverse as camera::chart_angle. The two endpoints avoid iteration.
fn chart_angle(r:f32,t:f32) -> f32 {
    if t<=0. {return asin(min(r,1.));}
    if t>=1. {return r;}
    let d=max(0.,1.+t*(PI*.5-1.)-r);
    var b=2.*d/(t+sqrt(t*t+2.*(1.-t)*d));
    for (var i=0; i<3; i++) {
        let s=sin(.5*b);
        b-=(t*b+2.*(1.-t)*s*s-d)/(t+(1.-t)*sin(b));
    }
    return clamp(PI*.5-b,0.,PI*.5);
}

fn chart_normal(xy:vec2f,r:f32,t:f32) -> vec3f {
    let a=chart_angle(r,t);
    let k=select(1.,sin(a)/max(r,.00000001),r>.00000001);
    return normalize(view.chart_east.xyz*(xy.x*k)+view.chart_north.xyz*(xy.y*k)+view.chart_forward.xyz*cos(a));
}

// Widen the atmosphere's half-degree footprint without filtering the
// surface climate. Reuse each cell for moisture and both rain harmonics.
fn cloud_climate_row(p:vec2i, weights:vec3f)->vec3f {
    return climate_cell(p-vec2i(1,0)).xzw*weights.x
        +climate_cell(p).xzw*weights.y
        +climate_cell(p+vec2i(1,0)).xzw*weights.z;
}

fn cloud_climate(ll:vec2f, distant:f32)->vec3f {
    // Keep the original polar sample as longitude converges. climate_cell
    // wraps the same three columns on either side of the date line.
    let width=distant*(1.-smoothstep(88.,89.75,abs(ll.y)));
    if width<=0. {return climate_at(ll).xzw;}
    let uv=(vec2f(ll.x,-ll.y)+vec2f(180.,90.))*2.;
    let p=vec2i(floor(uv));
    let f=fract(uv);
    // At full width average the four half-cell-offset bilinear samples
    // in nine reads. At either cell boundary the departing weight is zero.
    let lo=mix(max(vec2f(0.),.5-f),.5*(1.-f),width);
    let hi=mix(max(vec2f(0.),f-.5),.5*f,width);
    let mid=1.-lo-hi;
    let x=vec3f(lo.x,mid.x,hi.x);
    return cloud_climate_row(p-vec2i(0,1),x)*lo.y
        +cloud_climate_row(p,x)*mid.y
        +cloud_climate_row(p+vec2i(0,1),x)*hi.y;
}

// Same eight corners and interpolation as shifted_field. Differentiate
// the gradient planes and the quintic weights in the moving cloud frame.
fn cloud_fold(point:vec3f,origin:vec3i,along:vec3f)->vec2f {
    let cell=bitcast<vec3u>(vec3i(floor(point))+origin);
    let f=fract(point);
    let t=f*f*f*(f*(6.*f-15.)+10.);
    let h=f*(1.-f);
    let dt=30.*h*h*along;
    let key=cell.x*116831u+cell.y*24571u+cell.z*141937u;
    var edges:vec4f;
    var slopes:vec4f;
    for (var i=0u;i<4u;i++) {
        let y=i&1u;
        let z=i>>1u;
        let start=key+y*24571u+z*141937u;
        let delta=f-vec3f(0.,f32(y),f32(z));
        let left=landscape_word(start);
        let right=landscape_word(start+116831u);
        let a=ground_gradient_word(left,delta);
        let b=ground_gradient_word(right,delta-vec3f(1.,0.,0.));
        edges[i]=mix(a,b,t.x);
        slopes[i]=mix(ground_gradient_word(left,along),ground_gradient_word(right,along),t.x)
            +(b-a)*dt.x;
    }
    let bands=mix(edges.xz,edges.yw,t.y);
    let turns=mix(slopes.xz,slopes.yw,t.y)+(edges.yw-edges.xz)*dt.y;
    return vec2f(mix(bands.x,bands.y,t.z),mix(turns.x,turns.y,t.z)+(bands.y-bands.x)*dt.z);
}

// Visual weather only. CRU supplies a land climatology and a seasonal
// precipitation harmonic, not observations for individual hours. Shape the
// cloud field in Earth space to cross the date line without a texture seam.
fn weather_bands(world:vec3f, wet:f32, mpp:f32, distant:f32, rolloff:f32,
                 sun:vec3f, sunward:ptr<function,f32>, paint:ptr<function,vec3f>,
                 local_day:f32, regional_day:f32, deck:ptr<function,vec2f>)->vec4f {
    let equator=world.y-.39*sun.y;
    let tropics=1.-smoothstep(.015,.255,abs(equator));
    let belt=smoothstep(.40,.68,abs(world.y))*(1.-smoothstep(.84,.99,abs(world.y)));
    // Bound the differential drift so an old save cannot shear cloud
    // fronts into hundreds of parallel rings.
    let angle=view.sky.w-view.weather_drift.w*belt;
    let rot=mat2x2f(cos(angle),sin(angle),-sin(angle),cos(angle));
    let jet=rot*world.xz;
    let advected=vec3f(jet.x,world.y,jet.y);
    let drift=view.weather_drift.xyz;
    let blocks=vec3i(view.weather_cells.xyz);
    let origin=blocks*100;
    let wide=shifted_field(advected*5.8+drift,origin);
    let curl=shifted_field(advected.zxy*9.7+drift.yzx+wide*.93,origin.yzx);
    // Let long reaches of a front run straight between tighter folds.
    // Keep its motion and the near field in the original moving frame.
    let bend=mix(.94,.38+.49*smoothstep(-.32,.40,wide+.19*belt),distant);
    let sweep=vec3f(curl,wide,curl-wide)*bend;
    let front=advected*vec3f(12.,21.,12.)+sweep+drift;
    var folded:f32;
    if distant>0. || regional_day>0. {
        // Rotate the tangential sunlight into the drifting front. Hold the
        // local warp fixed: shear moves the fold but is not a second slope.
        // The tangent vanishes under an overhead sun.
        let ray=sun-world*dot(world,sun);
        let axis=rot*ray.xz;
        let along=vec3f(axis.x,1.75*ray.y,axis.y);
        let fold=cloud_fold(front,origin,along);
        folded=fold.x;
        let rise=fold.y;
        // Height falls towards the sun on a lit face.
        *sunward=-rise*inverseSqrt(.62+rise*rise)*(1.-.34*rolloff);
    } else {
        folded=shifted_field(front,origin);
    }
    // Let wisps run across the large folds. Scaling the entire bend by
    // both octave frequencies draws nested hooks around every turn.
    // The geographic cloud layer is already prominent before the globe
    // transition. Ease only the fine warps toward their orbital shapes
    // early, keeping the moving front and all three lattice origins fixed.
    let lead=select(0.,.78*smoothstep(1250.,4050.,mpp),view.settings.y<.5);
    let wisp=mix(distant,1.,lead);
    var offset=mix(vec3f(curl*1.25),vec3f(wide,folded,curl)-1.76*sweep.yzx,wisp);
    var fringe=front.zxy-vec3f(.83,.74,.52)*sweep.zxy*wisp;
    var regional_bank=0.;
    if view.settings.y<.5 && view.settings.w<.5 && mpp>900. && mpp<8500. {
        regional_bank=smoothstep(900.,2900.,mpp)*(1.-smoothstep(4400.,8500.,mpp));
        // Keep the front intact. Let the smaller rolls cross its folds
        // instead of stretching both scales along the same narrow hooks.
        let turn=smoothstep(-.35,.35,wide-.48*curl);
        offset=mix(offset,vec3f(wide,curl,folded)*.54-(2.76-.82*turn)*sweep.yzx,regional_bank);
        fringe-=regional_bank*(vec3f(.86,.69,.79)-vec3f(.83,.74,.52)*wisp)*sweep.zxy;
    }
    let detail=shifted_field(front.yzx*3.41+offset,blocks.yzx*341);
    // Taper the two finest scales first where the globe turns away.
    let billows=detail*(1.-.25*rolloff);
    let edge=shifted_field(fringe*8.27+detail*.66,blocks.zxy*827)*(1.-smoothstep(22000.,51000.,mpp))*(1.-.84*rolloff);
    var grain=1.;
    var spread=0.;
    var streak=0.;
    var core_loss=0.;
    var shoulder=0.;
    if distant>0. {
        let bank=.59*wide+.42*folded+.32*(wet-.5)+.122*belt+.127*tropics-.137;
        let support=smoothstep(-.17,.23,bank);
        let tail=smoothstep(-.22,.34,curl+.18*belt+.11*wide);
        // Trace one flank of the broad moving front, independent of
        // peaks in the billow field. The sheared folds taper each reach.
        let flank=wide+.24*curl+.085*folded+.026*billows;
        let ribbon=smoothstep(-.075-.07*tail,.093,flank)
            *(1.-smoothstep(.093,.175+.10*tail+.04*rolloff,flank));
        let reach=smoothstep(-.27,.22,folded+.46*curl+.38*(wet-.5)+.12*belt);
        shoulder=distant*ribbon*reach*(.53+.19*belt+.12*wet);
        grain=mix(1.,(.18+.67*support)*(1.-.49*tail),distant);
        spread=distant*(.006+.089*tail-.046*folded);
        streak=distant*support*(.09+.26*belt+.13*tail);
        // Concentrate the opaque tops in the wetter, curling folds.
        // Leave the other side as a translucent skirt over the surface.
        let tower=smoothstep(.10,.48,bank+.19*wet+.16*folded-.21*curl);
        core_loss=distant*(1.-tower)*(.42+.31*tail);
    }
    var bank_bias=0.;
    if regional_bank>0. {
        // Group neighbouring crests under one moving bank. Thin out
        // detached wisps and soften the fine ridges inside a loaded fold.
        let mass=smoothstep(-.18,.24,wide+.33*folded-.31*curl+.32*(wet-.5));
        bank_bias=regional_bank*(.124*mass-.060);
        grain*=1.-regional_bank*(.29+.38*mass);
    }
    let density=.59*wide+.42*folded+.28*billows*grain+.15*edge*grain+.32*(wet-.5)
        +.122*belt+.127*tropics-.137+bank_bias;
    var veil=smoothstep(-.115-spread,.36+.37*spread,density);
    var cumulus=smoothstep(.06,.51,density+.12*edge*grain);
    veil+=streak*veil*(1.-veil);
    veil+=shoulder*(1.-veil);
    cumulus*=1.-core_loss;
    var relief=.56+.45*billows+.31*edge+.25*folded;
    relief-=regional_bank*(.13*billows+.15*edge);
    // Reserve the broken highlights for deep folds. The thinner side
    // carries one continuous plane of light across successive crests.
    relief+=distant*(1.-cumulus)*(.15*shoulder-.21*billows-.24*edge);
    let nearby=1.-smoothstep(115.,740.,mpp);
    if nearby>0. && veil+cumulus>.001 {
        // Carry the broad front through the thin veil. A steep cutoff
        // on the same local roll in both opacity and light stamps a
        // bright spot on every crest, even inside a uniform cloud bank.
        let point=advected.zxy*1450.+vec3f(curl,wide,billows)*1.7+drift.yzx;
        var roll:f32;
        if local_day>0. {
            let ray=sun-world*dot(world,sun);
            let axis=rot*ray.xz;
            let fold=cloud_fold(point,origin.yzx,vec3f(axis.y,axis.x,ray.y));
            roll=fold.x;
            // Keep the local roll separate from the broad front during zoom.
            *deck=vec2f(cumulus,-fold.y*inverseSqrt(.75+fold.y*fold.y));
        } else {
            roll=shifted_field(point,origin.yzx);
        }
        let depth=clamp(.44*edge+.24*billows+.23*roll,-.48,.48);
        veil*=mix(1.,.61+.24*depth,nearby);
        cumulus*=mix(1.,.53+.69*depth,nearby);
        relief+=nearby*(.13*roll+.09*edge);
    }
    // Carry the broad, elongated front into the paint pass. The fourth
    // channel changes only the light on existing clouds, never coverage.
    let body=folded+.52*wide-.34*curl+.31*shoulder;
    let plume=.78*wide+.22*curl+.11*folded+.47*shoulder;
    let front_light=mix(body,plume,distant*(1.-smoothstep(.04,.68,cumulus)));
    if distant>0. && view.settings.w<.5 && veil+cumulus>0. {
        // Keep the signed fold separate from the broader turn of the
        // drifting front. Billows carry the broken edge of a stroke,
        // without tracing another contour of the cloud's opacity.
        *paint=vec3f(folded-.39*wide+.24*shoulder,
                     .83*curl+.42*wide-.22*folded,billows-.46*edge);
    }
    return vec4f(veil,cumulus,clamp(relief,0.,1.),front_light);
}

// Blend after scene geometry so cities, forests and relief inherit one sky.
// Atmospheric extinction and backscatter share one straight-alpha output.
// Only the loaded district footprints can catch warm lamplight. This is a
// surface treatment, not a map of utilities or an economic activity signal.
fn lamplight(ll:vec2f,world:vec3f,pixel:vec2f,mpp:f32) -> vec2f {
    if mpp>=245. || (screen_water(pixel)&2u)!=0u {return vec2f(0.);}
    let root=city_water[arrayLength(&city_water)-4u];
    if root==0u {return vec2f(0.);}
    let bin=vec2u(clamp(floor(ll)+vec2f(180.,90.),vec2f(0.),vec2f(359.,179.)));
    var link=city_water[root+bin.y*360u+bin.x];
    var block=vec2f(0.);
    loop {
        if link==0u {break;}
        let head=root+city_water[root+link];
        link=city_water[root+link+1u];
        let dl=ll-town_point(head);
        let extent=f32(city_water[head+4u]-1u);
        let uv=vec2f(dl.x-round(dl.x/360.)*360.,dl.y)*town_point(head+2u)+.5*extent;
        if any(uv<vec2f(0.)) || any(uv>=vec2f(extent)) {continue;}
        let mask=head+11u+city_water[head+7u]*2u+city_water[head+8u]*4u+city_water[head+9u]*50u;
        let packed=city_water[mask];
        let texel=vec2f(vec2u(packed&255u,(packed>>8u)&255u))+uv+.5;
        // Keep both weights from the same district. Its wider influence
        // (G) cannot light a pixel outside the local lot coverage (A).
        let lot=textureSampleLevel(layouts,linear,texel/256.,i32(packed>>16u)+2,0.).ag;
        if lot.x>block.x {block=lot;}
    }
    if block.x<.08 {return vec2f(0.);}
    let density=smoothstep(.21,.97,.57*block.x+.43*block.y);
    let groups=ground_field(world.zxy*(EARTH/510.));
    let pool_mask=smoothstep(-.16,.34,groups);
    var pools=(.025+.074*density)*pool_mask;
    // Keep the fine glint sample off while housing carries the highlights.
    let unresolved=select(1.,smoothstep(48.,94.,mpp),view.scene_flags.x!=0u);
    let knot=smoothstep(.20,.61,groups+.09*density);
    let cluster=pool_mask*(.23+.42*knot)*(.30+.70*density);
    let district_tail=mpp>94. && mpp<245. && view.settings.y<.5 && view.map_style.y>.5
        && view.viewport.w==1. && view.road_layer.y==0u;
    let grouped=smoothstep(46.,136.,mpp);
    var fleck=cluster;
    if district_tail {
        // At 94 m the model windows have faded out. As the remaining
        // glints merge, their replacement shares the pool's footprint.
        // Reduce the common floor while retaining the bright knots.
        let merged=(grouped-smoothstep(46.,136.,94.))/(1.-smoothstep(46.,136.,94.));
        let overlap=merged*(.38+.62*density)*(1.-.78*knot);
        fleck*=1.-.46*overlap;
        pools*=1.-.38*overlap;
    }
    if unresolved==0. {
        fleck=0.;
    } else if mpp<136. {
        let glints=ground_field(world.yzx*(EARTH/112.));
        var point=smoothstep(.45,.65,glints+.38*groups+.15*density);
        if view.settings.y<.5 && view.map_style.y>.5 && view.chart_origin.w==0.
            && view.road_layer.x==0u && mpp<94. {
            let core=smoothstep(.40,.78,glints+.16*groups+.085*density);
            let resolved=1.-smoothstep(30.,94.,mpp);
            point*=1.-.64*resolved*(1.-core);
            // A single lot peaks at 179/255 of its wider weight. Use that
            // ratio so isolated low-weight houses keep their bright centres.
            let broad=max(.35,block.y);
            let local=smoothstep(.41*broad,.70*broad,block.x);
            point*=1.-.90*resolved*(1.-local);
        }
        fleck=unresolved*mix(point,fleck,grouped);
    }
    let housing=view.scene_flags.x!=0u;
    if housing || district_tail {
        // Street faces become subpixel before the mesh lights fade. Carry
        // their strongest clusters across the handoff on dense lots only.
        let dense=smoothstep(.46,.84,density)*smoothstep(.45,.78,block.x);
        let carry=cluster*(.11+.29*knot)*smoothstep(30.,52.,mpp)*(1.-unresolved);
        // Keep the clustered windows subdued into the district fade.
        // Without resident housing, ease in to the same weight by 120.
        let handoff=select(smoothstep(94.,120.,mpp),unresolved,housing);
        let peak=handoff*(1.-smoothstep(138.,245.,mpp));
        fleck=fleck*(1.-.36*dense*peak)+dense*carry;
    }
    let windows=(.25+.31*density)*fleck;
    let amount=smoothstep(.08,.84,block.x)*(pools+windows)*(1.-smoothstep(138.,245.,mpp));
    return vec2f(amount,clamp(.48*density+.38*fleck+.31*groups,0.,1.));
}

@fragment fn atmosphere(@builtin(position) p:vec4f)->@location(0) vec4f {
    let t=view.viewport.w;
    let mpp=view.viewport.z*EARTH;
    let xy=(p.xy-view.chart_origin.xy)*view.viewport.z*vec2f(1.,-1./view.chart_origin.z);
    let r=length(xy);
    let horizon=1.+t*(PI*.5-1.);
    let sun=sun_world();
    let geographic=view.settings.y<.5;
    let distant=select(0.,(1.-t)*smoothstep(4000.,11000.,mpp),geographic);
    if r>=horizon {
        if t>=1. || r-horizon>.063 {discard;}
        let rim=chart_normal(xy/r,1.,0.);
        let day=smoothstep(-.25,.38,dot(rim,sun));
        let haze=exp(-max(0.,r-horizon)*91.)*(1.-t);
        let halo=mix(vec3f(.13,.245,.51),vec3f(.32,.73,1.),day);
        let air=mix(vec3f(.087,.173,.309),vec3f(.281,.595,.878),day);
        let fringe=mix(air,halo,haze);
        return vec4f(mix(halo,fringe,distant),haze*(.19+.53*day));
    }
    let world=chart_normal(xy,r,t);
    let incidence=dot(world,sun);
    let plain=view.road_layer.w!=0u && view.settings.y==1. && mpp<625.;
    let local_sky=1.-smoothstep(195.,625.,mpp);
    let orbit=1.-t;
    let horizon_light=pow(clamp(r/horizon,0.,1.),8.)*orbit;
    // The eastward component of sunlight changes sign between sunrise
    // and sunset. Fade the distinction toward the rotation axis.
    let rising=smoothstep(-.31,.31,world.z*sun.x-world.x*sun.z);
    // Narrow the first light inside the blue hour, leaving a wider
    // afterglow at sunset. Keep the terminator at the same incidence.
    let day=smoothstep(-.19,.14,incidence*(1.+distant*(.29*rising-.045)));
    let sky_gain=select(1.,(.67+.19*(1.-day))*local_sky,plain);
    let dusk=1.-smoothstep(.015,.18,abs(incidence+.013)*(1.+distant*(.12+.43*rising)));
    let near_light=select(0.,local_sky,geographic || plain);
    let deep=1.-smoothstep(-.82,-.12,incidence);
    let local_night=mix(.438,.563,deep);
    let strength=mix(mix(.247,.657,oil_s(950.,12700.,mpp)),local_night,local_sky);
    // Keep more of the surface contrast through the shorter air path
    // at the centre. Continue the darkening towards the antisolar point.
    let oblique=(r*r)/(horizon*horizon);
    let extinction=.18*max(0.,-incidence)+.074*oblique-.099;
    let night=(1.-day)*select(.22*orbit,strength,geographic || plain)*(1.+distant*extinction);
    let twilight=mix(vec3f(.146,.127,.295),vec3f(.057,.188,.405),rising);
    let low_sky=mix(vec3f(.048,.095,.181),mix(twilight,vec3f(.012,.069,.253),deep),near_light);
    let twilight_air=mix(vec3f(.088,.117,.268),vec3f(.042,.166,.331),rising);
    let blue_hour=mix(vec3f(.014,.043,.114),twilight_air,1.-deep)
        +vec3f(.008,.034,.077)*oblique;
    var rgb=mix(low_sky,blue_hour,distant)*night;
    var opacity=night;
    // Let the broad cool twilight continue below the warm sun-facing
    // edge. Keep the stronger amber light for the cloud crowns.
    let sunset=dusk*select(.047*orbit,.059+.14*orbit+(.073-.045*rising)*local_sky,geographic || plain)
        *mix(1.,.43+.34*day+.18*horizon_light,distant);
    let amber=mix(mix(vec3f(.174,.112,.315),vec3f(.09,.245,.531),rising),
        mix(vec3f(.983,.352,.096),vec3f(.966,.589,.346),rising),day*day);
    let horizon_tint=mix(vec3f(.93,.429,.166),vec3f(.924,.569,.436),rising*near_light);
    rgb=rgb*(1.-sunset)+mix(horizon_tint,amber,distant)*sunset;
    opacity=opacity+(1.-opacity)*sunset;
    if geographic || plain {
        let ll=degrees(vec2f(atan2(world.x,world.z),atan2(world.y,length(world.xz))));
        if night>.001 && mpp<245. {
            let light=lamplight(ll,world,p.xy,mpp);
            let lamps=light.x*(1.-day);
            let glow=mix(vec3f(1.,.547,.202),vec3f(1.,.787,.481),light.y);
            rgb=rgb*(1.-lamps)+glow*lamps;
            opacity=opacity+(1.-opacity)*lamps;
        }
        let climate=cloud_climate(ll,distant);
        // The same seasonal rainfall curve as the ground, sampled at sky time.
        let rain_angle=(view.weather_cells.w-.5)*PI/6.;
        let rainfall=dot(climate.yz*2.-1.,vec2f(cos(rain_angle),sin(rain_angle)));
        let wet=clamp(climate.x+rainfall*.67,0.,1.);
        let rolloff=distant*smoothstep(11000.,36000.,mpp*(1.+horizon_light));
        var sunward=0.;
        var paint=vec3f(0.);
        let local_day=select(0.,day*local_sky,geographic);
        let regional_day=select(0.,day*(1.-local_sky),geographic);
        var near_deck=vec2f(0.);
        let weather=weather_bands(world,wet,mpp,distant,rolloff,sun,&sunward,&paint,
                                  local_day,regional_day,&near_deck);
        let broad=oil_s(330.,9000.,mpp);
        let shower=smoothstep(.54,.98,weather.y)*smoothstep(.33,.84,wet);
        var shade=weather.x*(.088+.06*broad+.075*local_sky)*day
            *(1.+distant*(.97*weather.y-.39));
        let tops=.36*weather.x+.55*weather.y;
        var cloud=tops*mix(.041+.18*local_sky,.806,broad)+shower*.082*(1.-broad);
        let scatter=mix(vec3f(.475,.578,.68),vec3f(1.07,1.055,1.),weather.z);
        let low_sun=mix(vec3f(.48,.19,.04),vec3f(.34,.173,.106),rising*near_light);
        var lit=scatter*mix(vec3f(.185,.268,.415),vec3f(1.),day)
            +dusk*low_sun*(1.-near_light*.58*(1.-weather.z));
        if local_day>0. && tops>0. {
            let thick=smoothstep(.08,.91,near_deck.x);
            let humid=thick*smoothstep(.40,.83,wet);
            let high=smoothstep(.015,.61,incidence);
            // Estimate the change in cover a short distance towards the
            // sun. The lee side darkens at grazing incidence, but the
            // bounded turn cannot cast a shadow into a clear gap.
            let turn=near_deck.y*(.46+.54*thick);
            let attenuation=.52+.41*thick+.10*humid-(.48-.23*high)*turn;
            shade*=mix(1.,attenuation,local_day);
            // A moist, loaded bank scatters cool light underneath. Keep
            // the stronger warm return on exposed folds. Avoid lifting
            // opacity and reflected light together over a dense column.
            let face=smoothstep(-.42,.55,turn+.35*(weather.z-.55)+.16*high);
            let under=mix(vec3f(.48,.57,.67),vec3f(.24,.33,.44),.62*thick+.38*humid);
            let crown=mix(vec3f(.88,.81,.68),vec3f(.95,.96,.96),high);
            let reflected=mix(under,crown,face*(1.-.31*humid))
                +dusk*low_sun*(.18+.58*face);
            lit=mix(lit,reflected,local_day);
            let veil=tops*(.16+.047*face-.038*thick)+.018*humid*weather.x;
            cloud=mix(cloud,veil,local_day);
        }
        if regional_day>0. && distant<1. && tops>0. {
            // Resolve the broad sun-facing shoulder through the same small
            // billows. Only the ground attenuation needs its own orbit fade:
            // the orbital lighting below already replaces lit by that weight.
            let grazing=1.-smoothstep(.02,.56,incidence);
            let turn=sunward*regional_day*(.32+.68*weather.y)*(.62+.38*grazing);
            let crown=vec3f(1.04,1.025,1.)+grazing*vec3f(.055,-.022,-.109);
            if view.settings.w<.5 && mpp>900. && mpp<8500. {
                // Carry the broad front through the thin skirt. Reserve
                // the finer relief for the lit side of a loaded crown.
                let regional=smoothstep(900.,2900.,mpp)*(1.-smoothstep(4400.,8500.,mpp));
                let thick=smoothstep(.07,.91,weather.y);
                let bank=.56+.29*clamp(weather.w,-1.,1.);
                let face=clamp(sunward,-1.,1.);
                let weight=regional*smoothstep(0.,.32,regional_day);
                let diffuse=mix(vec3f(.185,.268,.415),vec3f(1.),day);
                let skirt=(bank-weather.z)*(.61-.39*thick);
                lit+=vec3f(.595,.477,.32)*diffuse*(weight*skirt);
                let low_light=weight*thick*grazing*(.36+.64*dusk);
                let warm=vec3f(.15,.073,.014)*max(face,0.);
                let cool=lit*vec3f(.35,.21,.06)*min(face,0.);
                lit+=low_light*(warm+cool);
            }
            lit+=max(vec3f(0.),crown-lit)*(.50*max(turn,0.));
            lit*=vec3f(1.)+vec3f(.32,.24,.145)*min(turn,0.);
            shade*=1.-.25*turn*(1.-distant);
        }
        rgb=rgb*(1.-shade)+vec3f(.055,.121,.196)*shade;
        opacity=opacity+(1.-opacity)*shade;
        if distant>0. && cloud>0. {
            // Keep a cool underside beneath sunlit folds. Stripe direction
            // follows the same sheared front as the moving weather field.
            let bank=smoothstep(-.35,.37,weather.w);
            let thick=smoothstep(.07,.91,weather.y);
            // The broad bank carries the light. Fine billows break up
            // only an exposed thick crown, leaving the thin skirt long.
            let height=.54*bank+.28*weather.x+.18*thick;
            let high_sun=smoothstep(.0,.55,incidence);
            var shade_tint=vec3f(.349,.484,.643);
            var sun_tint=vec3f(.925,.946,.966);
            let grazing=(1.-high_sun)*(.48*day+.52*dusk);
            // A thick bank scatters grazing light across the fold. Keep
            // its signed orientation without cutting the shadow side off
            // from the sky as the direct light moves over the crown.
            let diffusion=grazing*(.32+.68*thick);
            let facing=smoothstep(.06-.42*diffusion,.74+.19*diffusion,sunward);
            let turn=sunward*(.12+.24*thick)*(.57+.43*day+.32*dusk)*(1.-.48*diffusion);
            let load=.27+.39*height+.11*high_sun-.23*grazing+turn;
            let finish=(weather.z-.61)*thick*(.20*facing+.11*high_sun)*(1.-rolloff);
            var face=smoothstep(.01,1.01,load+finish);
            var shoulder_light=weather.x*(1.-thick)*bank*(.34+.66*face);
            if view.settings.w<.5 {
                // Follow the long fold across adjacent billows. Let the
                // middle plane run on between broken sunlit tips. Broaden
                // the transitions as the strokes approach pixel size.
                let blur=.08*rolloff+.10*diffusion;
                let plane=smoothstep(.33-blur,.57+blur,load);
                let tip=smoothstep(.72-blur,.94+blur,load+finish)*thick;
                face=.60*plane+.24*tip+.16*face;
                shoulder_light*=plane;
                shade_tint=vec3f(.292,.387,.553);
                sun_tint=vec3f(.993,.946,.838);
            }
            let crown=facing*smoothstep(.31,.87,.60*height+.40*face+finish);
            // Separate the first illuminated crests from the shaded bank
            // only during the transition. Both use the same solar angle.
            let base_day=day*(1.-.55*dusk*thick);
            let crest_day=day+.52*dusk*crown*(1.-day);
            let under=mix(vec3f(.036,.084,.172),shade_tint,base_day*(.49+.51*high_sun));
            let top=mix(vec3f(.156,.251,.403),sun_tint,crest_day*(.76+.24*high_sun));
            // Existing cloud opacity already attenuates the ground. Let
            // the broad upper deck return diffuse skylight into the lower
            // face, without a second directional cutoff or a new night glow.
            let deck=mix(shade_tint,sun_tint,.28+.35*height);
            let skylight=mix(blue_hour,deck,day+.68*dusk*(1.-day));
            let indirect=mix(under,skylight,.72*diffusion);
            var body=mix(indirect,top,face);
            if view.settings.w<.5 && day>0. {
                // Carry a broad plane across the windward shoulder. The
                // wider turn breaks its length independently of the light.
                // Leave the original twilight rim and night wash intact.
                let blur=.072*rolloff+.058*diffusion;
                let lean=load+.26*paint.x-.13*paint.y-.095*high_sun;
                let plane=smoothstep(.422-blur,.562+blur,lean);
                let sweep=smoothstep(-.21,.18,paint.y+.19*paint.x);
                let back=smoothstep(.01,.53,-sunward+.34*paint.y-.27*paint.x);
                let weight=.055+.54*plane+.17*face+.13*sweep;
                let blue=indirect*vec3f(.69,.83,1.02);
                let shoulder=mix(blue,top,weight*(1.-.47*back));
                // A thin loaded edge catches the sun on selected folds.
                // Let only the resolved part of the smaller rolls cut
                // across it. The rest of the shoulder stays unbroken.
                let cut=smoothstep(.02-blur,.22+blur,paint.z+.32*paint.y-.14*paint.x);
                let tip=smoothstep(.11,.60,sunward+.29*high_sun-.34*paint.y);
                let stroke=plane*tip*(.23+.77*thick)*(.38+.62*sweep);
                let drag=(cut-.42)*(.12+.27*stroke)*(1.-.83*rolloff);
                let cream=top*vec3f(1.12,1.08,1.015);
                let pigment=mix(shoulder,cream,stroke*(.23+.68*cut))
                    +(top-blue)*(drag*(.24+.76*thick));
                body=mix(body,pigment,day*(1.-dusk)*(1.-horizon_light));
            }
            let rim=crown*(.48+.52*thick)+.14*shoulder_light*facing;
            let crest_tint=mix(vec3f(.46,.135,.009),vec3f(.313,.202,.105),rising);
            let light=body+vec3f(.082,.076,.062)*shoulder_light*day
                +crest_tint*dusk*rim;
            let peak=max(light.r,max(light.g,light.b));
            let excess=max(0.,peak-.766);
            let shoulder=1.-excess*excess/((.235+excess)*max(.766,peak));
            lit=mix(lit,light*shoulder,distant);
        }
        rgb=rgb*(1.-cloud)+lit*cloud;
        opacity=opacity+(1.-opacity)*cloud;
    }
    let edge=smoothstep(.964,1.,r/horizon);
    let limb=horizon_light*(.13+.43*day)*mix(1.,.68+.42*edge,distant);
    let sky_color=mix(vec3f(.126,.259,.506),vec3f(.54,.795,1.),day)
        +vec3f(.41,.16,.015)*dusk*(1.-distant*(.26+.29*edge));
    rgb=rgb*(1.-limb)+sky_color*limb;
    opacity=opacity+(1.-opacity)*limb;
    return vec4f(rgb/max(opacity,.00001),opacity*sky_gain);
}

struct RiverStroke {
    @builtin(position) clip:vec4f,
    @location(0) ink:vec4f,
    @location(1) side:f32,
    @location(2) joint:vec3f,
    @location(3) runs:vec2f,
}

@vertex fn river_stroke(@location(0) pixel:vec2f,@location(1) ink:vec4f,@location(2) uv:vec2f) -> RiverStroke {
    let clip=pixel/view.viewport.xy*vec2f(2.,-2.)+vec2f(-1.,1.);
    // Only projected close and regional river quads carry a signed end marker.
    let joint=select(vec3f(0.),select(vec3f(0.,uv.y+2.,0.),vec3f(1.,0.,uv.y-2.),uv.y>0.),abs(uv.y)>1.);
    let runs=vec2f(1.-joint.x,joint.x)*(abs(uv.x)-1.);
    return RiverStroke(vec4f(clip,0.,1.),ink,sign(uv.x),joint,runs);
}

// Raster samples are at i+.5. Place public EdgeV2 outlines there so
// their interpolated sides match the grid evaluated at client position i.
// Resource fills use the original positions. Rivers have their own entry.
@vertex fn land_cell_stroke(@location(0) pixel:vec2f,@location(1) ink:vec4f,@location(2) uv:vec2f) -> RiverStroke {
    let edge=view.settings.y>2.5 && view.map_style.w>0. && view.military_edge_v2.x!=0u;
    let position=pixel+vec2f(select(0.,.5,edge));
    let clip=position/view.viewport.xy*vec2f(2.,-2.)+vec2f(-1.,1.);
    return RiverStroke(vec4f(clip,0.,1.),ink,sign(uv.x),vec3f(0.),vec2f(abs(uv.x)-1.,0.));
}

fn river_coordinates(xy:vec2f,r:f32) -> vec2f {
    let angle=chart_angle(r,view.viewport.w);
    let scale=select(1.,sin(angle)/max(r,.00000001),r>.00000001);
    // Both angular coordinates are invariant under normalization.
    let v=view.chart_east.xyz*(xy.x*scale)+view.chart_north.xyz*(xy.y*scale)
        +view.chart_forward.xyz*cos(angle);
    return degrees(vec2f(atan2(v.x,v.z),atan2(v.y,length(v.xz))));
}

// Land-use fill alone uses the surface's water coverage. The screen grid
// already holds QWG samples. Read terrain pages only during their handoff
// or outside that grid, without evaluating water colour or wave normals.
@fragment fn land_cell_ink(cell:RiverStroke) -> @location(0) vec4f {
    let pixel=cell.clip.xy;
    let xy=(pixel-view.chart_origin.xy)*view.viewport.z*vec2f(1.,-1./view.chart_origin.z);
    let r=length(xy);
    if r>=1.+view.viewport.w*(PI*.5-1.) {discard;}
    if view.settings.y>2.5 && view.map_style.w>0. {
        // Military outlines follow the QWG centre bit used for selection.
        let mask=screen_water(pixel);
        if (mask&3u)!=1u && !(mask==0u && military_overflow_dry(pixel)) {discard;}
        var ll=vec2f(0.);
        if view.military_edge_v2.x!=0u {
            ll=military_edge_v2_coordinates(military_edge_v2_world(pixel));
        } else {
            ll=river_coordinates(xy,r);
        }
        if abs(ll.y)>view.military_chart.z || abs(military_point(ll).z-cell.runs.x)>.5 {discard;}
        let d=abs(cell.side);
        let ink=mix(cell.ink.rgb,vec3f(.055,.18,.12),smoothstep(.22,.62,d));
        return vec4f(ink,cell.ink.a*(1.-smoothstep(.45,1.,d)));
    }
    if view.map_style.y<=.5 {
        let ll=river_coordinates(xy,r);
        let uv=vec2f(ll.x-tile.extent.x,tile.extent.w-ll.y)/(tile.extent.zw-tile.extent.xy);
        return vec4f(cell.ink.rgb,cell.ink.a*(1.-raw(uv).b));
    }
    let mpp=view.viewport.z*EARTH;
    var shore=Shore(0u,0u,0.);
    if view.water_clock!=0u {
        if mpp<125. {
            // Only detailed agriculture reaches the projected bank and
            // surveyed canal cutouts. Use the ground pass's exact stencil.
            let world=chart_normal(xy,r,view.viewport.w);
            let ll=degrees(vec2f(atan2(world.x,world.z),atan2(world.y,length(world.xz))));
            shore=screen_shore(pixel,ll,world);
        } else {
            let sample=screen_water(pixel);
            if sample!=0u {shore=pixel_shore(vec2i(pixel),vec2i(view.viewport.xy),sample);}
        }
        if water_weight(shore.sample)>=1. {
            return vec4f(cell.ink.rgb,cell.ink.a*(1.-shore.wet));
        }
    }
    // Match the lake fallback in water_surface, including partially
    // resident inland pages. Unknown coverage is not a dry classification.
    let ll=river_coordinates(xy,r);
    let lake=((shore.sample&3u)==3u && mpp>=625.) || (shore.sample==0u && overview_lake(ll));
    var wet=1.;
    if !lake {wet=natural_surface(ll).a;}
    return vec4f(cell.ink.rgb,cell.ink.a*(1.-shore_coverage(shore,wet)));
}

fn projected_water(pixel:vec2f) -> u32 {
    let xy=(pixel-view.chart_origin.xy)*view.viewport.z*vec2f(1.,-1./view.chart_origin.z);
    let r=length(xy);
    if r<1.+view.viewport.w*(PI*.5-1.) {
        return water_area(river_coordinates(xy,r));
    }
    return 0u;
}

// The handoff is fully saturated after 20 ticks. Older stamps and static
// water have the same weight. Preserve all 20 transition steps and classes.
var<workgroup> water_lanes: array<u32,64>;
@compute @workgroup_size(8,8)
fn raster_water(@builtin(global_invocation_id) id:vec3u,@builtin(local_invocation_index) lane:u32) {
    let size=vec2u(view.viewport.xy);
    if all(id.xy<size) {
        let sample=projected_water(vec2f(id.xy)+.5);
        let stamp=sample>>2u;
        let age=view.water_clock-stamp;
        water_lanes[lane]=(sample&3u)|select(0u,(age+1u)<<2u,stamp!=0u && age<20u);
    }
    workgroupBarrier();
    if any(id.xy>=size) || lane%4u!=0u {return;}
    if all(id.xy==vec2u(0u)) {water_output[0]=view.water_clock;}
    let word=1u+id.y*((size.x+3u)/4u)+id.x/4u;
    var grid_bits=0u;
    if view.military_chart.w<0. {grid_bits=water_output[word]&0x80808080u;}
    water_output[word]=grid_bits|water_lanes[lane]
        |(water_lanes[lane+1u]<<8u)|(water_lanes[lane+2u]<<16u)|(water_lanes[lane+3u]<<24u);
}

fn inland_water(pixel:vec2f) -> f32 {
    var sample:u32;
    if any(pixel<vec2f(0.)) || any(pixel>=view.viewport.xy) {
        // Reach overlap already has a classified on-screen pixel. Look up
        // off-screen neighbours in the same QWG table at their pixel centres.
        sample=projected_water(floor(pixel)+.5);
    } else {
        sample=screen_water(pixel);
    }
    if (sample&3u)!=3u {return 0.;}
    return water_weight(sample);
}

fn nearby_inland_water(pixel:vec2f, center:f32, adjacent:vec2f, narrow:f32) -> f32 {
    if center>=narrow {return center;}
    return max(center,narrow*max(inland_water(pixel+adjacent),inland_water(pixel-adjacent)));
}

fn parallel_water_area(pixel:vec2f, across:vec2f) -> f32 {
    let mpp=view.viewport.z*EARTH;
    let screen_per_metre=vec2f(1.,-view.chart_origin.z)/mpp;
    // A 15 arcsecond centerline can be several hundred metres away from
    // the measured channel. Keep the search in world metres when zooming.
    let stride=clamp(mpp*1.45,36.,70.);
    let across_step=across*screen_per_metre*stride;
    let tangent=vec2f(-across.y,across.x)*screen_per_metre;
    let reach=max(160.,mpp*2.);
    let along=tangent*reach;
    // At this footprint a measured narrow river can miss a pixel centre.
    let narrow=smoothstep(15.,28.,mpp)*(1.-smoothstep(85.,130.,mpp));
    let adjacent=normalize(tangent);
    let geographic=view.settings.y<.5 && view.map_style.y>.5;
    // Three direct hits at one offset must occupy distinct pixels, even
    // when pitch compresses the reach. Fade before the long scan ends.
    let separated=smoothstep(1.,1.30,max(abs(along.x),abs(along.y)));
    let direct_band=select(0.,separated*smoothstep(98.,116.,mpp)
        *(1.-smoothstep(125.,130.,mpp)),geographic);
    // Follow the three cross-sections (upstream, middle, downstream) on
    // each side independently. A chord of a bend can miss the same channel
    // at one offset, even when all three sections intersect it nearby.
    var wet:array<vec3f,2>;
    var age:array<vec3f,2>;
    let aligned=2.*stride;
    let hold=mix(aligned,240.,narrow);
    let limit=mix(aligned+stride,460.,narrow);
    // Age differences measure lateral displacement between the two ends.
    // A crossing can hit all three sections without following the reach.
    let parallel_start=min(hold,max(aligned,.75*reach));
    let parallel_end=min(limit,parallel_start+reach);
    var coverage=0.;
    let span=u32(ceil(select(560.,980.,narrow>0.)/stride));
    for (var i=0u;i<=span;i++) {
        let offset=across_step*f32(i);
        for (var side=0u;side<select(2u,1u,i==0u);side++) {
            let p=pixel+select(offset,-offset,side==1u);
            // The scan itself supplies the lateral neighbours. Probe the
            // two extra along-channel pixels at the ends only near a hit.
            let direct=vec3f(inland_water(p-along),inland_water(p),inland_water(p+along));
            var middle=nearby_inland_water(p,direct.y,adjacent,narrow);
            // A wet neighbour along the channel is weak evidence at a dry
            // centreline pixel. Keep the mapped stroke there unless another
            // cross-section finds a displaced channel.
            if geographic && i==0u {middle=max(direct.y,.28*middle);}
            var hit=vec3f(direct.x,middle,direct.z);
            if any(hit>vec3f(0.)) || any(wet[side]>vec3f(0.)) {
                hit.x=nearby_inland_water(p-along,hit.x,adjacent,narrow);
                hit.z=nearby_inland_water(p+along,hit.z,adjacent,narrow);
            } else {
                continue;
            }
            let distance=age[side]+vec3f(stride);
            let prior=wet[side]*(vec3f(1.)-smoothstep(vec3f(hold),vec3f(limit),distance));
            let refresh=hit>=prior;
            wet[side]=select(wet[side],hit,refresh);
            age[side]=select(distance,vec3f(0.),refresh);
            if i==0u {
                wet[1]=wet[0];
                age[1]=age[0];
            }
            // A short chord can cross its measured bend. At that point the
            // two ends switch banks, so neither half of the scan sees both.
            // Pair opposing ends only if a measured middle also follows
            // their chord. A transverse branch with just one hit stays put.
            let radius=f32(i)*stride;
            if side==1u && narrow>0. && radius<limit {
                let left=vec3f(radius)-age[0];
                let right=vec3f(radius)-age[1];
                let spread=left.xz+right.zx;
                let center=.5*(left.xz-right.zx);
                let tolerance=vec2f(stride*1.25);
                let edge=vec2f(stride*2.75);
                let a=wet[0].y*(vec2f(1.)-smoothstep(tolerance,edge,abs(center-left.y)));
                let b=wet[1].y*(vec2f(1.)-smoothstep(tolerance,edge,abs(center+right.y)));
                let ends=min(wet[0].xz,wet[1].zx);
                let fit=vec2f(1.)-smoothstep(vec2f(parallel_start),vec2f(parallel_end),spread);
                let pair=min(ends,max(a,b))*fit;
                coverage=max(coverage,narrow*max(pair.x,pair.y));
                if coverage>=.999 {return 1.;}
            }
            // Require both ends. A lone tributary crossing is insufficient.
            // A displaced middle should still lie close to their midpoint.
            let support=max(hit,prior);
            let ends=min(support.x,support.z);
            if ends<=coverage {continue;}
            let delta=abs(age[side].y-.5*(age[side].x+age[side].z));
            let fit=1.-smoothstep(aligned,aligned+160.,delta);
            let distant=radius>560.;
            let spread=max(age[side].x,age[side].z);
            // Near the subpixel limit, two separate wet ends cannot erase
            // QHL ink in a dry middle. Reuse the same three measurements.
            let gap=select(.24,0.,distant || geographic)*(1.-narrow)*(1.-smoothstep(aligned,aligned+stride,spread));
            let across_delta=abs(age[side].x-age[side].z);
            let follows=1.-narrow*smoothstep(parallel_start,parallel_end,across_delta);
            var overlap=min(ends,mix(gap,1.,support.y*fit))*follows;
            if distant {
                // Only the three unexpanded samples on this side and at
                // this radius qualify. Neither stale hits nor adjacent
                // pixels can strengthen a remote match.
                let window=smoothstep(560.,700.,radius)*(1.-smoothstep(840.,980.,radius));
                let measured=min(direct.x,min(direct.y,direct.z));
                overlap=max(overlap*narrow,measured*direct_band*window);
            }
            coverage=max(coverage,overlap);
            if coverage>=.999 {return 1.;}
        }
    }
    return coverage;
}

@fragment fn river_ink(stroke:RiverStroke) -> @location(0) vec4f {
    let pixel_gradient=vec2f(dpdx(stroke.side),dpdy(stroke.side));
    let along_gradient=vec2f(dpdx(stroke.joint.x),dpdy(stroke.joint.x));
    let xy=(stroke.clip.xy-view.chart_origin.xy)*view.viewport.z*vec2f(1.,-1./view.chart_origin.z);
    let r=length(xy);
    if r>=1.+view.viewport.w*(PI*.5-1.) {discard;}
    let world=chart_normal(xy,r,view.viewport.w);
    let ll=degrees(vec2f(atan2(world.x,world.z),atan2(world.y,length(world.xz))));
    // Use the same resident mixed-bank coverage as the underlying chart.
    var hints:BankHints;
    let shore=surface_shore(stroke.clip.xy,ll,world,true,false,&hints);
    let area=shore.sample&3u;
    let exact=water_weight(shore.sample)>=.999;
    var water=shore.wet;
    if !exact {water=shore_coverage(shore,natural_surface(ll).a);}
    if water>=.57 {discard;}
    var distinct=1.;
    let mpp_ground=view.viewport.z*EARTH;
    let regional=smoothstep(55.,128.,mpp_ground);
    let detail=select(0.,1.-regional,view.settings.y<.5 && view.map_style.y>.5);
    // Keep the original transverse search for ordinary bends. Steeper
    // projected elbows have an ink-only code and retain a straight search.
    let end=stroke.joint.x>.5;
    let t=min(stroke.joint.x,1.-stroke.joint.x);
    let elbow=select(stroke.joint.y,stroke.joint.z,end)/max(.5,1.-t);
    let turn=select(elbow*detail,0.,abs(elbow)>.90 || mpp_ground>=125.);
    let length_px=1./max(1e-5,length(along_gradient));
    let signed_run=length_px*t-.32;
    let run=max(0.,signed_run);
    let reach=clamp(.44*length_px-.32,.5,6.);
    let ease=1.-min(1.,run/reach);
    let bend=turn*ease*ease;
    // Only a verified shared endpoint carries a turn. Both overlapping
    // caps use the same bisector for the duplicate-channel search.
    let joint_weight=select(0.,1.-smoothstep(.48,1.12,abs(signed_run)),turn!=0.);
    let heading=mix(bend,turn,joint_weight);
    let steering=select(heading,-heading,end);
    let across=pixel_gradient+vec2f(pixel_gradient.y,-pixel_gradient.x)*steering;
    let direction=across*vec2f(1.,-view.chart_origin.z);
    // At smaller map scales the displacement is comparable to a stroke pixel.
    // The coverage above already masks the visible overlap.
    let near=1.-smoothstep(290.,440.,mpp_ground);
    if area!=0u && near>0. && dot(direction,direction)>0. {
        // Anchor the parallel-channel search on the projected centreline so
        // opposite edges of a thin stroke share the same cross-section.
        // The actual bank and survey masks still use each fragment's pixel.
        let offset=pixel_gradient*(stroke.side/max(dot(pixel_gradient,pixel_gradient),1e-6));
        let to_joint=along_gradient*(length_px*select(-signed_run,signed_run,end));
        let anchor=select(0.,1.-smoothstep(125.,130.,mpp_ground),view.settings.y<.5 && view.map_style.y>.5);
        let origin=stroke.clip.xy+detail*joint_weight*to_joint-anchor*offset;
        let overlap=parallel_water_area(origin,normalize(direction));
        // A narrow channel hit on adjacent pixels can leave a pale second
        // line. Only three supported sections can exceed the lower bound.
        let confirmed=detail*smoothstep(.68,.90,overlap);
        distinct=1.-near*mix(overlap,1.,confirmed);
    }
    if distinct<=.001 {discard;}
    // Both legs share the anchor and its projected bisector. Limit the
    // displacement rather than shortening the run on steeper bends.
    var side=stroke.side;
    var ink_gradient=pixel_gradient;
    var curl=0.;
    if elbow!=0. && run<10. && view.settings.y<.5 && view.map_style.y>.5 {
        let tangent=select(elbow,sign(elbow)*(abs(elbow)-.91)*25.,abs(elbow)>.90);
        let slope=tangent*length(pixel_gradient);
        let fade=1.-smoothstep(225.,280.,mpp_ground);
        let shared_leg=select(stroke.runs.x,stroke.runs.y,end)/max(.5,1.-t);
        var shift=0.;
        var rate=0.;
        if shared_leg>0. {
            // Two parabolas meet on the inside bisector. At distance
            // k*tangent^2 along either leg, their offset is k*tangent
            // pixels and their common tangent bisects the source turn.
            // Both flatten into the original leg at the shared run.
            let k=shared_leg/(2.+tangent*tangent);
            let u=clamp((shared_leg-signed_run)/(2.*k),0.,1.);
            let peak=slope*k;
            // Continue into the existing cap with the same derivative,
            // saturating below .60 half-widths even at steep turns.
            let tail=slope*max(0.,k*tangent*tangent-signed_run);
            let bound=1./(1.+abs(tail)/max(.01,.60-abs(peak)));
            shift=fade*(peak*u*u+tail*bound);
            rate=-fade*slope*u*bound*bound;
        } else {
            // Keep the original through-point stroke at reach boundaries.
            let leg=clamp(.48*(length_px-.64),.01,10.);
            let u=1.-min(1.,run/leg);
            let offset=-slope*signed_run*u*u;
            let bound=inverseSqrt(1.+offset*offset/.36);
            shift=fade*offset*bound;
            rate=-fade*slope*u*(3.*u-2.)*bound*bound*bound;
        }
        curl=abs(shift);
        // Split the same ink band at the bent centre. The two half-widths
        // sum to two, keeping the integrated opacity through the turn.
        let delta=stroke.side-shift;
        let half_band=select(1.+shift,1.-shift,delta>=0.);
        side=delta/half_band;
        // Filter the curved stroke inside the same quad. Its two feather
        // widths vary oppositely around the common point.
        let along=along_gradient*select(length_px,-length_px,end);
        ink_gradient=(pixel_gradient-along*(rate*(1.-abs(side))))/half_band;
    }
    var surveyed=0.;
    if view.close_sample.z>.5 {
        let mpp=view.viewport.z*EARTH/max(.3,view.chart_origin.z);
        // A negative sentinel lets the same survey coverage mask protect
        // surveyed ground and water while using only its valid footprint.
        surveyed=clamp(1.+close_terrain(ll,mpp,vec4f(0.,0.,0.,-1.)).a,0.,1.);
    }
    // A diagonal edge crosses both pixel axes. Blend toward a linear
    // coverage ramp inside the same ink band. Both ramps integrate to
    // the same width and keep the original core, caps and outer limit.
    let local_ink=select(0.,near,view.settings.y<.5 && view.map_style.y>.5);
    let diagonal=near*smoothstep(.06,.66,min(abs(ink_gradient.x),abs(ink_gradient.y)));
    let footprint=abs(ink_gradient.x)+abs(ink_gradient.y);
    let edge_blend=mix(.56*diagonal,1.,local_ink*smoothstep(.45,.98,footprint));
    let ramp=clamp((.995-abs(side))/(.995-.25),0.,1.);
    // When a pixel spans more than the feather, soften the change between
    // one and two lit rows. The antisymmetric term preserves integrated
    // width, the half-height contour and both ends of the ramp.
    let major=max(abs(ink_gradient.x),abs(ink_gradient.y));
    // Pixel coverage still needs filtering after the close bend markers
    // fade out. Bias nearly axial strokes toward a steadier two-row sum.
    let soften=local_ink*clamp(3.*(1.-.70/max(.70,major)),0.,.88);
    let coverage=mix(ramp*ramp*(3.-2.*ramp),ramp,edge_blend)
        +soften*ramp*(1.-ramp)*(1.-2.*ramp);
    // Reuse one world-space field for reflected light and paint load. Vary
    // only the feathered edge of the ink, leaving the solid core continuous.
    let grain=ground_field(world*EARTH/mix(max(480.,mpp_ground*9.),720.,detail));
    let paint=detail*(1.-map_theme().realistic);
    let load=clamp(grain*1.65,-1.,1.)*paint;
    // A close reach can straddle two pixel rows. Keep both half-covered
    // rows legible, with paint variation confined to the outer wash.
    let body=smoothstep(.16,.84,coverage);
    let pressure=mix(.22*load,.24*body+.20*load*(1.-body),local_ink);
    let edge=coverage*(1.+pressure*(1.-coverage));
    let alpha=stroke.ink.a*edge
        *(1.-smoothstep(.22,.57,water))*(1.-surveyed)*distinct;
    let centre=1.-smoothstep(.08,.74,abs(side));
    // Carry a short, broken reflection round the same common point.
    let glimmer=centre*(.52+.48*grain+.42*load+curl*(.68+.41*grain));
    var stream=stroke.ink.rgb*(.86+.20*centre)+vec3f(.055,.101,.096)*glimmer
        +vec3f(.023,.092,.119)*regional*centre;
    if local_ink>0. {
        // Ground shows through the warmer, low-chroma shoulder. Keep the
        // cool channel intact even where the broken reflection goes quiet.
        let wash=smoothstep(-.37,.41,grain);
        let bank=stroke.ink.rgb*vec3f(1.31,.83,.70)+vec3f(.047,.035,.019)*wash;
        let channel=stroke.ink.rgb*vec3f(.83,.81,.86)
            +vec3f(.021,.049,.057)*regional+vec3f(.033,.053,.045)*(wash-.5);
        let gleam=smoothstep(.03,.44,grain+.10*curl);
        let light=centre*gleam*(.65+.35*paint);
        let pigment=mix(bank,channel,body)+vec3f(.097,.114,.096)*light;
        stream=mix(stream,pigment,local_ink);
        // Carry the reflection across split pixel rows using integrated
        // coverage. Keep the original mask and the two fixed quad edges.
        if view.road_layer.x==0u && view.chart_origin.w==0. {
            let night=1.-smoothstep(-.19,.14,dot(world,sun_world()));
            let reflection=(.36+.64*body)*(.89+.22*wash);
            stream+=vec3f(.051,.147,.186)*(local_ink*night*reflection);
        }
    }
    // Match the local night wash without widening the surveyed stroke.
    if view.road_layer.w!=0u && view.settings.y==1. && view.viewport.z*EARTH<625. {
        let night=1.-smoothstep(-.19,.14,dot(world,sun_world()));
        let local=1.-smoothstep(195.,625.,view.viewport.z*EARTH);
        stream+=vec3f(.052,.143,.165)*night*local*(.74*centre+.26*glimmer);
    }
    return vec4f(stream,alpha);
}

fn map_color(p:vec4f,survey_streets:bool) -> vec4f {
    let t=view.viewport.w;
    let xy=(p.xy-view.chart_origin.xy)*view.viewport.z*vec2f(1.,-1./view.chart_origin.z);
    let r=length(xy);
    let horizon=1.+t*(PI*.5-1.);
    // The grid flag is uniform. All lanes supply the projected normal
    // before the horizon, tile, cached-water or QWG paths can discard a lane.
    let draw_grid=view.settings.y>2.5 && view.map_style.w>0.;
    let edge_grid=draw_grid && view.military_edge_v2.x!=0u;
    var grid_world=vec3f(0.);
    var world_dx=vec3f(0.);
    var world_dy=vec3f(0.);
    if draw_grid {
        if edge_grid {
            grid_world=military_edge_v2_world(p.xy);
        } else {
            grid_world=chart_normal(xy,r,t);
        }
        world_dx=dpdx(grid_world);
        world_dy=dpdy(grid_world);
    }
    let is_world=tile.options.w>.5;
    if r>=horizon {
        if !is_world {discard;}
        return vec4f(sky(p.xy),1.);
    }
    if !is_world && view.map_style.y>.5 && (view.settings.y<.5 || view.settings.y>2.5 && view.map_style.w<=0.) && tile.options.z<.5 && view.selection.y<.5 && view.selection.z<.5 {discard;}
    var v=grid_world;
    if !draw_grid || edge_grid {v=chart_normal(xy,r,t);}
    let ll=degrees(vec2f(atan2(v.x,v.z),atan2(v.y,length(v.xz))));
    if !is_world && (ll.x<tile.core.x || ll.y<tile.core.y || ll.x>=tile.core.z || ll.y>=tile.core.w) {discard;}
    let uv=vec2f((ll.x-tile.extent.x)/(tile.extent.z-tile.extent.x),
                 (tile.extent.w-ll.y)/(tile.extent.w-tile.extent.y));
    let normal_view=vec3f(dot(v,view.east.xyz),dot(v,view.north.xyz),dot(v,view.forward.xyz));
    let edge_distance=min(min(ll.x-tile.region.x,tile.region.z-ll.x)*max(.08,cos(radians(ll.y))),
                          min(ll.y-tile.region.y,tile.region.w-ll.y))*111195.;
    let blend=select(smoothstep(0.,max(select(1400.,2400.,tile.options.z>.5),view.viewport.z*EARTH*30.),edge_distance),1.,is_world);
    let rim=vec4f(ll-tile.core.xy,tile.core.zw-ll);
    let edge_fade=smoothstep(vec4f(0.),max(tile.edges,vec4f(.00001)),rim);
    let feather=select(vec4f(1.),mix(tile.edge_ready,vec4f(1.),edge_fade),tile.edges>vec4f(0.));
    let coverage=feather.x*feather.y*feather.z*feather.w;
    let mpp=view.viewport.z*EARTH;
    let city_on_natural=view.map_style.y>.5 && tile.options.z>.5 && view.selection.y<.5;
    let ink_only=tile.options.z>1.5 || (city_on_natural && (view.settings.y<.5 || mpp<360.) && view.selection.z<.5);
    var hints:BankHints;
    let shore=surface_shore(p.xy,ll,v,is_world && !ink_only,true,&hints);
    var color=vec3f(0.);
    if !ink_only {color=shade_map(ll,uv,p.xy,v,normal_view,shore,survey_streets,grid_world,world_dx,world_dy,hints);}
    if ink_only || city_on_natural {
        let ink=city_ink(ll,v,uv,mpp,edge_distance,shore,survey_streets);
        if ink_only {return vec4f(ink.rgb,ink.a*tile.options.x*coverage);}
        color=mix(color,ink.rgb,ink.a);
    }
    if (view.settings.y<.5 || mpp<360.) && (is_world || tile.options.z<.5) {
        color=park_ground(color,ll,v,mpp,shore);
    }
    if is_world {
        let edge=1.-smoothstep(0.,view.viewport.z*1.2,horizon-r);
        if edge>0. {color=mix(color,sky(p.xy),edge*.47);}
    }
    let page_blend=select(blend,coverage,tile.options.y>=5.);
    return vec4f(color,tile.options.x*page_blend);
}

// The regional chart through 15 km has no horizon or political fill. Store
// full-resolution linear ground and fractional water coverage *before*
// animation. Only the world pass reuses the otherwise unused city slot.
fn near_world(pixel:vec2f) -> vec3f {
    let xy=(pixel-view.chart_origin.xy)*view.viewport.z*vec2f(1.,-1./view.chart_origin.z);
    return chart_normal(xy,length(xy),view.viewport.w);
}

fn ground_pixel(p:vec4f) -> vec4f {
    let world=near_world(p.xy);
    let ll=degrees(vec2f(atan2(world.x,world.z),atan2(world.y,length(world.xz))));
    let mpp=view.viewport.z*EARTH;
    // The political cache discards mixed pixels and shades them at resolve.
    var hints:BankHints;
    let shore=surface_shore(p.xy,ll,world,view.chart_forward.w<=.5,true,&hints);
    let economic=view.settings.y==2. && view.settings.z==0. && view.administration.x!=0u;
    let dry_only=economic || (view.settings.y==3. && view.map_style.w>0.);
    if dry_only {
        // Alpha is a validity flag here. Never round fractional coverage to
        // a dry hit. Missing pages, partial banks and water stay in shade_map.
        if !cacheable_land(shore) {return vec4f(0.,0.,0.,1.);}
        let page=natural_page(natural_uv(ll),u32(view.map_style.z),false);
        if page.coverage!=1. || natural_page_sample(page,vec2f(0.)).a!=0. {
            return vec4f(0.,0.,0.,1.);
        }
    }
    let ground=natural_ground(ll,p.xy,world,shore,vec3f(.50,.48,.40),hints);
    let terrain=ground.terrain;
    if dry_only && terrain.a!=0. {return vec4f(0.,0.,0.,1.);}
    let surface=bank_relief(ground,ll,world,mpp,true,shore);
    let district=district_ground(surface,ll,world,terrain.a,mpp);
    var pigment=land_pigment(district,world,terrain.a,mpp);
    if dry_only {
        // Regional solar weight is zero. Apply the same wash as shade_map
        // before RGBA8 quantization. Parks and all overlays remain live.
        let graded=theme_grade_color(pigment,world,0.);
        if economic {return vec4f(economic_paper(graded,0.,mpp),0.);}
        return vec4f(graded,0.);
    }
    if view.chart_north.w>.5 {
        pigment=natural_water_color(pigment,ll,world,p.xy,ground.lake_mask,terrain.a,mpp,shore);
        pigment=mix(pigment,ground.edge_pigment.rgb,ground.edge_pigment.a);
        if view.chart_forward.w>.5 {
            // The political pass needs relief intensity on dry ground.
            // Reserve .8 for shore pixels and 1 for full water coverage.
            let light=clamp(.57+dot(terrain.rgb,vec3f(.30,.55,.15))*.68,.70,1.19);
            let alpha=select(select(.8,1.,terrain.a==1.),light*.5,terrain.a==0.);
            return vec4f(pigment,alpha);
        }
        pigment=park_ground(theme_grade_color(pigment,world,terrain.a),ll,world,mpp,shore);
    }
    return vec4f(pigment,terrain.a);
}

// One instance per survey layer. Row headers and land runs use original
// integer coordinates. Empty runs keep the previous layer's ID.
struct PieceLayer {
    @builtin(position) pos: vec4f,
    @location(0) @interpolate(flat) layer: u32,
}
@vertex fn piece_layer(@builtin(vertex_index) i:u32,@builtin(instance_index) layer:u32) -> PieceLayer {
    let p=array<vec2f,3>(vec2f(-1.,-1.),vec2f(3.,-1.),vec2f(-1.,3.));
    return PieceLayer(vec4f(p[i],0.,1.),layer*3u);
}
fn run_word(index:u32) -> vec4u {
    return textureLoad(owners,vec2i(i32(index%1024u),i32(index/1024u)),0);
}
fn run_interval(index:u32,width:u32) -> vec4u {
    if width>65535u {return run_word(index);}
    let data=run_word(index/2u);
    let span=select(data.xy,data.zw,(index&1u)!=0u);
    return vec4u(span.x&65535u,span.x>>16u,span.y,0u);
}
// Find the nearest occupied interval on each overview scanline. Only
// uncovered QWG land pays for the search. Compare distances in ground km.
fn coast_piece(ll:vec2f,grid:vec4u,cell:vec2f,packed_end:u32) -> u32 {
    let scale=vec2f(max(.001,cos(radians(ll.y))),1.)*111.2*vec2f(360.,180.)/vec2f(grid.xy);
    var best=96.*96.;
    var piece=0u;
    let width=f32(grid.x);
    for(var step=0i;step<=i32(ceil(96./scale.y));step++) {
        if f32(step-1)*scale.y>sqrt(best) {break;}
        for(var side=0i;side<2;side++) {
            if step==0 && side==1 {continue;}
            let y=i32(cell.y)+select(step,-step,side==1);
            if y<i32(grid.w) || y>=i32(packed_end) {continue;}
            let dy=max(0.,abs(cell.y-(f32(y)+.5))-.5)*scale.y;
            if dy*dy>=best {continue;}
            let row=run_word(grid.z+u32(y)-grid.w);
            if row.w==0u {continue;}
            for(var wrap=0i;wrap<3;wrap++) {
                let x=cell.x+select(0.,select(width,-width,wrap==2),wrap!=0);
                if x*scale.x < -96. || (x-width)*scale.x > 96. {continue;}
                var a=row.z;
                var b=a+row.w;
                while a<b {
                    let mid=a+((b-a)>>1u);
                    if f32(run_interval(mid,grid.x).y)<x {a=mid+1u;} else {b=mid;}
                }
                for(var i=max(a-1u,row.z);i<min(a+1u,row.z+row.w);i++) {
                    let span=run_interval(i,grid.x);
                    let dx=(x-clamp(x,f32(span.x),f32(span.y)))*scale.x;
                    let d=dx*dx+dy*dy;
                    if d<best {
                        best=d;
                        piece=span.z;
                    }
                }
            }
        }
    }
    return piece;
}
// Reconcile a land fragment with the same directed segment as the ink.
// Only the two incident displays may exchange coverage inside this strip.
fn stroke_piece(ll:vec2f,first:u32,piece:u32,display:u32) -> u32 {
    if first==0u || display==0u {return piece;}
    let frame=bitcast<vec4f>(run_word(first));
    let size=run_word(first+1u).xy;
    let center=frame.x+f32(size.x)*6.*frame.z;
    let lon=ll.x+360.*round((center-ll.x)/360.);
    let p=vec2f(lon-frame.x,frame.y-ll.y)/frame.zw;
    let bin=vec2u(p/12.);
    if any(bin>=size) {return piece;}
    let range=run_word(first+2u+bin.y*size.x+bin.x);
    var result=piece;
    var best=9.;
    for(var i=0u;i<range.y;i++) {
        let segment=bitcast<vec4f>(run_word(range.x+2u*i));
        let d=segment.zw-segment.xy;
        let r=p-segment.xy;
        let t=dot(r,d)/max(dot(d,d),1e-10);
        let normal=r-clamp(t,0.,1.)*d;
        let dist=dot(normal,normal);
        if dist>=best {continue;}
        let pair=run_word(range.x+2u*i+1u);
        if pair.x!=display && pair.z!=display {continue;}
        let side=select(pair.zw,pair.xy,d.x*r.y>d.y*r.x);
        best=dist;
        result=select(side.y,piece,side.x==display);
    }
    return result;
}

@fragment fn political_piece(input:PieceLayer) -> @location(0) vec4f {
    let area=screen_water(input.pos.xy)&3u;
    if area>=2u {discard;}
    let v=near_world(input.pos.xy);
    let ll=degrees(vec2f(atan2(v.x,v.z),atan2(v.y,length(v.xz))));
    if area==0u && overview_lake(ll) {discard;}
    let core=bitcast<vec4f>(run_word(input.layer+1u));
    if any(ll<core.xy) || any(ll>=core.zw) {discard;}
    let bounds=bitcast<vec4f>(run_word(input.layer));
    let grid=run_word(input.layer+2u);
    let uv=vec2f(ll.x-bounds.x,bounds.w-ll.y)/(bounds.zw-bounds.xy);
    let p=min(vec2u(uv*vec2f(grid.xy)),grid.xy-1u);
    let packed=run_word(grid.z-1u);
    if p.y<grid.w || p.y>=packed.y {discard;}
    let header=run_word(grid.z+p.y-grid.w);
    var a=header.x;
    var b=a+header.y;
    while a<b {
        let mid=a+((b-a)>>1u);
        let run=run_interval(mid,grid.x);
        if p.x<run.x {b=mid;}
        else if p.x>=run.y {a=mid+1u;}
        else {
            let data=palette[piece_row(run.z)];
            let state=fixed_admin_state(data.x);
            // Never substitute an occupied, contested or live unflagged government.
            if (state.x&0xff02ffffu)!=0u || state.z!=0u {
                return unpack4x8unorm(stroke_piece(ll,packed.x,run.z,state.x>>24u));
            }
            if area==1u && input.layer==0u && data.w!=0u {return unpack4x8unorm(run.z);}
            break;
        }
    }
    // Empty regional surveys cannot erase the best earlier observation.
    // DXC requires an explicit return even when the other path discards.
    if input.layer!=0u || area!=1u {discard;}
    return unpack4x8unorm(0x80000000u | coast_piece(ll,grid,uv*vec2f(grid.xy),packed.y));
}

// Paused regional political layer through the 50 km ruler. The planar
// chart uses QWG pixel_shore and screen-space IDs for the distant outline.
@fragment fn political_surface(@builtin(position) p:vec4f) -> @location(0) vec4f {
    let world=near_world(p.xy);
    let mpp=view.viewport.z*EARTH;
    let sample=screen_water(p.xy);
    var hints:BankHints;
    let shore=pixel_bank(vec2i(p.xy),vec2i(view.viewport.xy),sample,&hints);
    let old=p.xy*tile.edge_ready.xy+tile.edge_ready.zw;
    let cached=textureSampleLevel(city_data,linear,old/view.viewport.xy,0.);
    let inside=all(old>=vec2f(.5)) && all(old<=view.viewport.xy-.5);
    if inside && cached.a==1. && shore.wet==1. && (sample&2u)!=0u {
        return vec4f(theme_grade_color(cached.rgb,world,1.),1.);
    }
    let ll=degrees(vec2f(atan2(world.x,world.z),atan2(world.y,length(world.xz))));
    var rgb=cached.rgb;
    var wet=0.;
    var light=cached.a*2.;
    if !inside || cached.a>.60 || shore.wet!=0. || (sample&3u)!=1u {
        var edge=shore;
        if sample==0u {
            edge=Shore(0u,0u,0.);
        } else if mpp<125. && shore.wet>0. && shore.wet<1. {
            // Reuse the geographic pass's projected edge only on an
            // already mixed pixel. Keep the political centre class and
            // basin, including the fast paths for solid land and water.
            if shore_paint_enabled(mpp) {
                edge.wet=canal_shore(footprint_shore(p.xy,shore,mpp,&hints,false),ll).wet;
            } else {
                edge.wet=screen_shore(p.xy,ll,world).wet;
            }
        }
        let ground=natural_ground(ll,p.xy,world,edge,vec3f(.50,.48,.40),BankHints());
        let terrain=ground.terrain;
        wet=terrain.a;
        let surface=bank_relief(ground,ll,world,mpp,true,edge);
        let district=district_ground(surface,ll,world,wet,mpp);
        let pigment=land_pigment(district,world,wet,mpp);
        rgb=natural_water_color(pigment,ll,world,p.xy,ground.lake_mask,wet,mpp,edge);
        light=clamp(.57+dot(terrain.rgb,vec3f(.30,.55,.15))*.68,.70,1.19);
        // Empty transform means the stationary path skipped the intermediate
        // RGBA8 image. Match its rounding only where that image was used.
        if tile.edge_ready.x==0. {
            let dry=wet==0. && shore.wet==0. && (sample&3u)==1u;
            let water=wet==1. && shore.wet==1. && (sample&2u)!=0u;
            if dry || water {
                let encoded=unpack4x8unorm(pack4x8unorm(vec4f(rgb,light*.5)));
                rgb=encoded.rgb;
                light=encoded.a*2.;
            }
        }
    }
    let base=theme_grade_color(rgb,world,wet);
    if (sample&2u)!=0u {return vec4f(base,1.);}
    let id=vec4u(0u,0u,resolved_land_piece(vec2i(p.xy)),0u);
    let ink=admin_color(base,ll,vec2i(p.xy),vec2i(view.viewport.xy),id,mpp,
        u32(view.map_style.x),1.,light,smoothstep(650.,800.,mpp),shore);
    return vec4f(mix(base,ink,political_opacity(mpp)*(1.-wet)),1.);
}

@fragment fn near_ground(@builtin(position) p:vec4f) -> @location(0) vec4f {
    return ground_pixel(p);
}

struct AlpineGround {
    @location(0) color:vec4f,
    @location(1) slope:vec2f,
}

@fragment fn near_alpine(@builtin(position) p:vec4f) -> AlpineGround {
    let color=ground_pixel(p);
    // Integer centre keeps empty areas exactly neutral under filtering.
    return AlpineGround(color,(128.+127.*alpine_normal)/255.);
}

fn unpack_alpine(rg:vec2f)->vec2f {
    return (rg*255.-128.)/127.;
}

@fragment fn near_map(@builtin(position) p:vec4f) -> @location(0) vec4f {
    if alpine_view() {
        alpine_normal=unpack_alpine(textureLoad(material_data,vec2i(p.xy),0).rg);
    }
    return finish_ground(p,near_world(p.xy),textureLoad(city_data,vec2i(p.xy),0));
}

@fragment fn near_motion(@builtin(position) p:vec4f) -> @location(0) vec4f {
    // The world page denotes a direct draw. Projection cache pages have w=0.
    let world=near_world(p.xy);
    // The regional projection basis is unchanged. Only the cached
    // material uses these coordinates, never the water or the scene.
    let old=p.xy*tile.extent.xy+tile.extent.zw;
    var sample=vec4f(0.);
    var reuse=false;
    if tile.options.w<.5 && all(old>=vec2f(.5)) && all(old<=view.viewport.xy-.5) {
        sample=textureSampleLevel(city_data,linear,old/view.viewport.xy,0.);
        if view.chart_north.w>.5 {
            let mask=screen_water(p.xy)&3u;
            reuse=(sample.a==0. && mask==1u) || (sample.a==1. && (mask&2u)!=0u);
        } else {
            reuse=tile.options.x<.5 || (sample.a==0. && (screen_water(p.xy)&3u)==1u);
        }
        // The base page and exposed strips never use material_data for
        // slope. Reproject both attachments from the same original bake.
        if reuse && sample.a==0. && alpine_view() {
            alpine_normal=unpack_alpine(textureSampleLevel(material_data,linear,old/view.viewport.xy,0.).rg);
        }
    }
    if !reuse {sample=ground_pixel(p);}
    return finish_ground(p,world,sample);
}

fn finish_ground(p:vec4f,world:vec3f,sample:vec4f) -> vec4f {
    if view.chart_north.w>.5 {return vec4f(alpine_light(sample.rgb,world),1.);}
    let ll=degrees(vec2f(atan2(world.x,world.z),atan2(world.y,length(world.xz))));
    let mpp=view.viewport.z*EARTH;
    // Animated reflections use the coverage already stored with the ground.
    // Only the current centre class is needed here, even at a mixed bank.
    var shore:Shore;
    if shore_paint_enabled(mpp) {
        let center=screen_water(p.xy);
        shore=Shore(center,center&3u,sample.a);
    } else {
        shore=screen_shore(p.xy,ll,world);
    }
    let surface=natural_water_color(sample.rgb,ll,world,p.xy,0.,sample.a,mpp,shore);
    let color=alpine_light(theme_grade_color(surface,world,sample.a),world);
    return vec4f(park_ground(color,ll,world,mpp,shore),1.);
}

// Orthographic base page only (>= 7000 m/px). At this scale shore
// coverage, local relief, fields, edits and subpixel outline filtering
// are inactive. Keep them out of the full-screen fragment's register set.
@fragment fn political_globe(@builtin(position) p:vec4f) -> @location(0) vec4f {
    let xy=(p.xy-view.chart_origin.xy)*view.viewport.z*vec2f(1.,-1.);
    let r=length(xy);
    if r>=1. {return vec4f(sky(p.xy),1.);}
    let v=chart_normal(xy,r,0.);
    let ll=degrees(vec2f(atan2(v.x,v.z),atan2(v.y,length(v.xz))));
    let mpp=view.viewport.z*EARTH;
    var terrain=natural_surface(ll);
    let lake_pixel=overview_lake(ll);
    if lake_pixel {terrain=lake_ground(terrain);}
    let theme=map_theme();
    var rgb=terrain.rgb;
    if theme.realistic<.5 && terrain.a<=.65 && !all(rgb==vec3f(1.,0.,1.)) {
        rgb=oil_macro(rgb,v,terrain.a,mpp,theme);
    }
    rgb=natural_water_color(rgb,ll,v,p.xy,select(0.,1.,lake_pixel),terrain.a,mpp,Shore(0u,0u,0.));
    let normal=vec3f(dot(v,view.east.xyz),dot(v,view.north.xyz),dot(v,view.forward.xyz));
    let base=lit_surface(rgb,v,normal,terrain.a,1.,mpp);
    var color=base;
    if terrain.a<1. {
        let span=tile.extent.zw-tile.extent.xy;
        let uv=vec2f(ll.x-tile.extent.x,tile.extent.w-ll.y)/span;
        let dims=political_dimensions(true);
        let at=vec2i(floor(uv*vec2f(dims)));
        let spacing=span*111195.*vec2f(max(.035,cos(radians(ll.y))),1.)/vec2f(dims);
        let width=clamp(mpp/max(spacing.x,spacing.y),.035,1.);
        let light=clamp(.57+dot(terrain.rgb,vec3f(.30,.55,.15))*.68,.70,1.19);
        let ink=admin_color(base,ll,at,dims,ids(at,dims),mpp,u32(view.map_style.x),0.,light,width,Shore(0u,0u,0.));
        color=mix(ink,base,terrain.a);
    }
    let edge=1.-smoothstep(0.,view.viewport.z*1.2,1.-r);
    if edge>0. {color=mix(color,sky(p.xy),edge*.47);}
    return vec4f(color,1.);
}

@fragment fn map(input:MapTriangle) -> @location(0) vec4f {
    return map_color(input.pos,input.replacement==0u);
}

struct MarkedMap {
    @location(0) color:vec4f,
    @location(1) stroke:vec4f,
}

@fragment fn marked_map(input:MapTriangle) -> MarkedMap {
    let color=map_color(input.pos,input.replacement==0u);
    // R8 uses the same blend state as the colour attachment. A page
    // containing only city ink must leave the underlying stroke intact.
    let opacity=select(0.,color.a,military_stroke>0.);
    return MarkedMap(color,vec4f(military_stroke,0.,0.,opacity));
}

// Use the real world overview on the software adapter without streaming terrain,
// projecting water pages, or submitting landscape meshes during a HUD audit.
@fragment fn map_audit_overview(@builtin(position) p:vec4f) -> @location(0) vec4f {
    let t=view.viewport.w;
    let xy=(p.xy-view.chart_origin.xy)*view.viewport.z*vec2f(1.,-1./view.chart_origin.z);
    let r=length(xy);
    if r>=1.+t*(PI*.5-1.) {return vec4f(sky(p.xy),1.);}
    let point=chart_normal(xy,r,t);
    let ll=degrees(vec2f(atan2(point.x,point.z),atan2(point.y,length(point.xz))));
    let uv=vec2f((ll.x-tile.extent.x)/(tile.extent.z-tile.extent.x),
                 (tile.extent.w-ll.y)/(tile.extent.w-tile.extent.y));
    let terrain=raw(uv);
    let relief=smoothstep(0.,2100.,height(terrain));
    var land=mix(vec3f(.55,.61,.45),vec3f(.76,.72,.60),relief);
    let ground=land;
    if view.settings.z>.5 && view.settings.y>.5 && view.settings.y<2.5 {
        let dims=political_dimensions(false);
        let at=vec2i(floor(uv*vec2f(dims)));
        let owner=ids(at,dims).x;
        if owner!=0u {
            let index=(u32(view.settings.y)-1u)*256u+owner;
            let ink=unpack4x8unorm(palette[index/4u][index%4u]);
            land=mix(land,ink.rgb,.62*ink.a);
            let border=ids(at+vec2i(1,0),dims).x!=owner || ids(at+vec2i(0,1),dims).x!=owner;
            if border {land=mix(land,vec3f(.28,.32,.28),.42);}
            if view.settings.y<1.5 {land=mix(ground,land,political_opacity(view.viewport.z*EARTH));}
        }
    }
    let water=mix(vec3f(.25,.44,.49),vec3f(.13,.29,.37),terrain.a);
    return vec4f(mix(land,water,terrain.b),1.);
}

@fragment fn map_roads(@builtin(position) p:vec4f) -> @location(0) vec4f {
    let mpp=view.viewport.z*EARTH;
    if mpp>=ROAD_MPP || view.road_layer.x>=2u {discard;}
    let t=view.viewport.w;
    let xy=(p.xy-view.chart_origin.xy)*view.viewport.z*vec2f(1.,-1./view.chart_origin.z);
    let r=length(xy);
    if r>=1.+t*(PI*.5-1.) {discard;}
    let earth=chart_normal(xy,r,t);
    let ll=degrees(vec2f(atan2(earth.x,earth.z),atan2(earth.y,length(earth.xz))));
    let paint=city_street(ll,earth,mpp,p.xy);
    if paint.a<=.001 {discard;}
    return paint;
}
