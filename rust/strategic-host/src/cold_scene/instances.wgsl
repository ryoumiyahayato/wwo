struct InstanceOut {
    @builtin(position) position: vec4<f32>,
    @location(0) rgba: vec4<f32>,
    @location(1) @interpolate(flat) tint: f32,
    @location(2) height: f32,
}

// The two 12-bit swatches fit in the exact integer range of a matrix f32.
@group(1) @binding(0) var<storage,read> city_profiles: array<f32>;

struct InstanceProfile {
    width:f32,
    depth:f32,
    tint:f32,
    regional:bool,
    housing:bool,
}

fn instance_profile(x:f32, z:f32, tint:f32) -> InstanceProfile {
    // -1 through -4 identify tree species. Static city rows reference
    // the opening upload by ordinal. Traffic, forest and smoke are live.
    if x > -16. { return InstanceProfile(x,z,tint,false,false); }
    let i = u32(-x - 16.) * 3u;
    // Only static roof profiles use this sign. Restore the entire original
    // finish for geometry, contact shadows and the garden's -0.76 tag.
    let finish=city_profiles[i+2u];
    let regional=finish<= -1.;
    let width=city_profiles[i];
    return InstanceProfile(abs(width),city_profiles[i+1u],
        select(finish,-finish,regional),regional,width<0.);
}

fn swatch(code:u32) -> vec3f {
    let channels=vec3f(vec3u(code,code>>4u,code>>8u)&vec3u(15u));
    return (48.+8.*channels)/255.;
}

// Frontage wings scale X and Z independently. Recover their orientation
// from a single axis in chart metres so thin wings and full blocks agree.
fn wing_axis(x:vec2f) -> vec2f {
    return x*vec2f(relief.chart.x*relief.chart.w,relief.chart.y);
}

// Local X is up cross forward. Local Z therefore turns clockwise from
// X in the unpitched chart. Both the mesh and its footprint use this key.
fn plot_key(e:vec2f, solar:bool) -> vec2f {
    var chart=vec2f(-.54,-.42);
    if solar {
        let lanes=vec2u(relief.pad.y,relief.pad.y>>11u)&vec2u(2047u);
        chart=(vec2f(lanes)-1024.)/1023.;
    }
    return vec2f(dot(chart,e),chart.x*e.y-chart.y*e.x);
}

fn wing_brush() -> f32 {
    // ReliefGrid.pad.x is the map theme. Keep the close oil treatment
    // off the natural map and fade it before the distant city view.
    return select(0.,1.-smoothstep(52.,120.,relief.chart.z),relief.pad.x==0u);
}

const HALITE_FINISH: f32 = 16.;
const STONE_ARCH_FINISH: f32 = 17.;
// A residential face can reuse the flat tint and interpolated height.
// Other architecture keeps tint 1 and traffic uses values up to 8.
const HOUSE_NIGHT: f32 = 9.;

// Both the original piles and the fitted mantles use these kit coordinates.
fn pile_radius_squared(p:vec2f) -> f32 {
    let a=(p-vec2f(-.76,2.46))/1.33;
    let b=(p-vec2f(1.94,1.48))/1.21;
    return min(dot(a,a),dot(b,b));
}

// At most two adjacent poses contribute. The circular distance also
// interpolates the transition from fallow to spring.
fn pose_weights(phase:f32)->vec4f {
    let d=abs(vec4f(0.,1.,2.,3.)-phase);
    return 1.-smoothstep(vec4f(.20),vec4f(.80),min(d,4.-d));
}

// The three cold forest meshes have an 80-vertex base followed by disjoint
// trees. Keep each trunk, its branches and all crown facets on one transform.
fn forest_tree(vertex:u32,phase:f32)->u32 {
    if phase== -1. {return (vertex-80u)/84u;}
    if phase== -2. || phase== -3. {
        if vertex<368u {return (vertex-80u)/144u;}
        return 2u+(vertex-368u)/126u;
    }
    if vertex<514u {return min(2u,(vertex-80u)/144u);}
    return 3u+(vertex-514u)/144u;
}

@vertex
fn vs(@builtin(vertex_index) vertex:u32,
      @location(0) p: vec3f, @location(1) n: vec3f, @location(2) color: vec4f,
      @location(3) raw_x: vec4f, @location(4) upright: vec3f,
      @location(5) raw_z: vec4f, @location(6) raw_origin: vec4f) -> InstanceOut {
    let profile=instance_profile(raw_x.w,raw_z.w,raw_origin.w);
    let x=vec4f(raw_x.xyz,profile.width);
    let z=vec4f(raw_z.xyz,profile.depth);
    let origin=vec4f(raw_origin.xyz,profile.tint);
    let y=vec4f(0.,upright);
    // Phase -4 reuses just the central tree of global_forest_broadleaf
    // v2. Its disjoint vertices start at 658 after the base and four trees.
    if origin.w<0. && x.w== -4. && vertex<658u {
        return InstanceOut(vec4f(0.,0.,2.,1.),vec4f(0.),origin.w,0.);
    }
    // Live finishes occupy the origin tint only on moving rows. Static
    // city swatches are looked up with a negative profile index.
    let service = raw_x.w > 0. && origin.w >= 2. && origin.w <= 8.;
    let district = origin.w > 1. && !service;
    let grove = origin.w < 0.;
    let wild=grove && raw_x.w> -16.;
    let forest_coat=select(0.,floor(z.w*.5),wild);
    let forest_band=floor((forest_coat+32.)/65.);
    let closure=forest_band/15.;
    var rise = p.y;
    var plan = p.xz;
    var normal = normalize(n);
    var warmth=0.;
    if grove && vertex>=80u {
        // The height, footprint and turn are shared by a tree's entire
        // mesh. Only compress within the surveyed clearance. Garden trees
        // retain the authored proportions and original rotation range.
        let tree=f32(forest_tree(vertex,x.w));
        let v=fract(vec3f(7.13,11.71,17.43)*(-origin.w)+tree*vec3f(.618,.414,.732))-.5;
        let a=select(.36,.84,wild)*v.x;
        let turn=mat2x2f(cos(a),sin(a),-sin(a),cos(a));
        let footprint=select(vec2f(1.),vec2f(.83,.88)+vec2f(.33,.23)*v.zx,wild);
        plan=turn*(plan*footprint);
        let size=1.+select(.34,.42+.48*closure,wild)*v.y;
        // Give open trees a broad, low top. A few tall crowns rise
        // through a closed stand. Draw the upper branches of the lower
        // stratum together, without moving a trunk or widening the site.
        let shaped=wild && x.w!= -3.;
        let upper=max(0.,rise-1.31-.49*v.x);
        let subordinate=smoothstep(-.44,.32,v.z-.32*v.y);
        let cut=select(0.,select(.35-.19*closure,.58,x.w== -1.)*subordinate,shaped);
        let lean=select(0.,(.08+.17*subordinate)*closure,shaped);
        let t=clamp(upper*.62,0.,1.);
        let width=1.-lean*t*t*(3.-2.*t);
        let grad=-lean*3.72*t*(1.-t);
        let vertical=normal.y-dot(normal.xz,p.xz)*grad/width;
        plan*=width;
        rise=.055+(rise-.055-upper*cut)*size;
        let facing=turn*(normal.xz/(footprint*width));
        let stretch=size*(1.-select(0.,cut,upper>0.));
        normal=normalize(vec3f(facing.x,vertical/stretch,facing.y));
        warmth=clamp((-origin.w-1.)*4.+v.z,-1.,1.);
    }
    if service && origin.w == 7. {
        // BROAD_BARGE has passed the additional 1.30 beam water check.
        let beam=1.30-.30*smoothstep(45.,60.,relief.chart.z);
        plan.x*=beam;
        normal=normalize(vec3f(normal.x/beam,normal.yz));
    }
    if service && (origin.w == 5. || origin.w == 8.) && relief.chart.z < 75. {
        // ship_wake_plane has two strips. Their authored inner/outer X
        // pairs run from (.11,.39) to (5.4,7.6) metres. Separate the
        // edges geometrically, since both fade to zero at the trailing tip.
        let trail=clamp(-p.z/max(.01,z.w),0.,1.);
        let outer=abs(p.x)>mix(.25,6.5,trail);
        let barge=origin.w==8.;
        let inner_edge=mix(.11,select(.38,.32,barge)*x.w,trail);
        let outer_edge=mix(select(.63,.49,barge)*x.w,x.w,trail);
        // Widen inside the tested half-beam before the single floor lookup.
        // Keep the stern, course, open centre and authored foam coordinates.
        let wing=sign(p.x)*select(inner_edge,outer_edge,outer);
        plan.x=mix(wing,p.x,smoothstep(45.,75.,relief.chart.z));
    }
    let foot = origin.xyz + x.xyz * plan.x + z.xyz * plan.y;
    let position = foot + y.xyz * rise + floor_offset(foot.xy);
    // Project a single key light onto the rotated axes of every district.
    let stone_arch=raw_x.w<= -16. && raw_z.w==STONE_ARCH_FINISH;
    let solar=relief.pad.y!=0u && raw_x.w<= -16. && !stone_arch && (district || raw_z.w>0. || origin.w==.5);
    var basis=vec2f(x.x,z.x);
    if district || solar { basis=wing_axis(x.xy); }
    let east = normalize(basis);
    let key_axis=plot_key(east,solar);
    let sun=dot(normal,vec3f(key_axis.x,.73,key_axis.y));
    // The forest matrix marks its buried plinth with a negative tint.
    // Bespoke metropolitan anchors use a dedicated tint. Standalone
    // census landmarks use static finish 15, outside the worksite range.
    let monument=raw_x.w<= -16. && raw_z.w==15.;
    let site = origin.w == .5 || monument;
    let architecture = origin.w == 0. || district || site;
    let height = rise - select(0.,.055,grove);
    let ambient = mix(vec3f(.49,.54,.63),vec3f(.68,.70,.73),smoothstep(0.,6.,height));
    let light = ambient + vec3f(.65,.58,.46)*max(0.,sun);
    let ao = mix(.58,1.,smoothstep(-.035,.72,height));
    let lit = color.rgb*light;
    // Soft shoulder in linear space keeps pale masonry below clipping.
    let masonry = lit*ao*vec3f(.94,.93,.89)/(1.+.58*max(0.,max(lit.r,max(lit.g,lit.b))-.24));
    var shaded = select(lit,masonry*.80,architecture);
    var opacity=color.a*y.w;
    if grove {
        // Negative phase denotes evergreen needles (-1) or tropical (-2).
        // Preserve the original brown trunk and fork geometry. Let light
        // through the crown in winter while retaining snow on upper facets.
        let canopy=smoothstep(.09,.40,height)*select(0.,1.,color.g>color.r);
        // The two static garden values are footprint radii in model
        // space. Only streamed woodland carries leaf phase and snow.
        let garden=raw_x.w<= -16.;
        let exposure=forest_coat-65.*forest_band;
        let cover=select(z.w-2.*forest_coat,0.,garden);
        let snow=smoothstep(.08,.78,normal.y)*cover;
        var leaves=color.rgb;
        var dormant=0.;
        if garden {
            leaves=vec3f(.066,.126,.039)*(.73+1.17*color.g);
        } else if x.w>=0. {
            let w=pose_weights(x.w);
            dormant=w.w;
            let autumn=mix(vec3f(.49,.29,.041),vec3f(.29,.073,.022),smoothstep(.89,1.10,-origin.w));
            leaves=mat4x3f(vec3f(.144,.292,.055),vec3f(.034,.126,.026),autumn,vec3f(.115,.079,.045))*w;
            let variation=.73+1.65*color.g;
            leaves*=variation;
            opacity*=1.-.63*w.w*canopy*(1.-snow);
        } else if x.w== -1. {
            leaves=mix(color.rgb,vec3f(.034,.068,.025),.78);
        } else if x.w== -2. {
            leaves=vec3f(.038,.161,.043)*(.68+1.43*color.g);
        } else if x.w== -4. {
            leaves=vec3f(.071,.145,.024)*(.73+1.65*color.g);
        } else if x.w== -3. {
            // Olive date-palm fronds on the mixed tropical cluster.
            leaves=vec3f(.087,.225,.044)*(.62+1.9*color.g);
        }
        let hue=select(vec3f(.24,.095,-.15),vec3f(.14,.012,-.11),garden);
        leaves*=vec3f(1.)+warmth*hue;
        let crown=smoothstep(.42,2.94,height);
        let pine=x.w== -1.;
        if garden {
            let tip=crown*smoothstep(-.21,.68,sun);
            leaves*=mix(.74,1.06,crown);
            leaves+=select(vec3f(.053,.068,.019),vec3f(.074,.086,.025),pine)*tip;
            let crown_light=light*.81+vec3f(.13,.15,.18);
            shaded=mix(lit,(leaves+vec3f(.008,.014,.009))*crown_light,canopy);
        } else if canopy>0. {
            // Project landscape.wgsl's LANDSCAPE_SUN into the rotated
            // stand. Its local Z points south before the random turn.
            let axis=vec2f(-.59*east.x+.54*east.y,-.59*east.y-.54*east.x);
            let aspect=exposure/32.;
            let facing=dot(plan,axis);
            let oil=wing_brush();
            let needle=select(0.,1.,pine);
            let shoulder=smoothstep(.47,2.20,height+.14*warmth);
            // One oblique break crosses the whole stand. Let tall
            // branches meet it first. Keep the lower storey together
            // even when individual upward normals catch the light.
            let sweep=facing+.54*aspect+.27*shoulder+.18*warmth-.16*closure;
            let plane=smoothstep(-1.07+.72*oil,1.10-.63*oil,sweep);
            let facet=smoothstep(-.29,.91,dot(normal.xz,axis)+.60*normal.y);
            let grain=mix(.19+.31*crown+.13*needle,.08+.14*crown,oil);
            let key=mix(plane,facet,grain*(1.-.38*closure*(1.-crown)));
            let shelter=closure*(1.-shoulder);
            let direct=key*(.19+.81*shoulder)*clamp(.93+.83*aspect,.10,1.22);
            let sky=(.73+.24*shoulder-.22*shelter)*(.91+.36*aspect);
            let cool=oil*(1.-plane);
            let crown_light=vec3f(.46-.14*cool,.56-.08*cool,.67+.12*cool)*sky
                +vec3f(.87+.13*oil,.73,.50)*direct;
            // Open woodland and humid broadleaf can carry the same
            // leaf phase. Use the packed moist closure for their colour
            // difference, without assigning either a new season.
            let green=(1.-dormant)*(1.-needle);
            leaves+=mix(vec3f(.023,.005,-.005),vec3f(-.009,.007,.022),closure)*green;
            // Resolve the fine needle facets in natural light. In oil
            // let selected shoulders carry a warm broken patch across
            // the lit side, without tipping every crown in yellow.
            let leaf_patch=smoothstep(.34,.89,facet+.32*warmth-.13*closure);
            let tip=plane*shoulder*mix(.55*facet,leaf_patch*(.49+.51*crown),oil);
            let tint=mix(vec3f(.046,.037,.017),vec3f(.082,.048,.010),oil);
            leaves+=tint*tip*(1.-.64*dormant-.62*needle);
            let scatter=(1.-oil)*shoulder*(1.-plane)*facet*(1.-.55*closure)*(1.-dormant);
            leaves+=select(vec3f(.016,.029,.006),vec3f(.006,.013,.009),pine)*scatter;
            // Keep the seasonal coat on upward faces. Snow in the lower
            // tier shares the shadow instead of lifting the entire grove.
            let frosted=mix(leaves,vec3f(.49,.556,.584),snow*(.35+.54*shoulder));
            let bounce=mix(vec3f(.007,.012,.014),vec3f(.019,.019,.008),plane)
                *(1.-.42*shelter-.34*dormant);
            shaded=mix(lit,(frosted+bounce)*crown_light,canopy);
        }
    }
    if service && (origin.w == 5. || origin.w == 8.) {
        // Both strips start at the stern and run down -Z. Interpolate
        // the original coverage before remapping it at the pixel centre.
        // Keep the camera fade independent of the subpixel foam.
        let trail=-p.z/max(.01,z.w);
        let across=p.x/max(.01,x.w);
        var fade=y.w;
        if origin.w==8. { fade*=.87*(1.-smoothstep(45.,60.,relief.chart.z)); }
        return InstanceOut(vec4f(position,1.),vec4f(color.a,fade,across,lit.g),origin.w,trail);
    } else if service && (origin.w == 6. || origin.w == 7.) {
        // unit_river_barge: oxblood waterline, copper sides and a flat
        // oak deck. The cabin and stack sit behind the three loaded bays.
        let top=smoothstep(.20,.78,normal.y);
        let key=.65+.35*smoothstep(-.36,.84,sun);
        let iron=vec3f(.011,.018,.026);
        let copper=mix(vec3f(.036,.008,.004),vec3f(.38,.095,.024)*key,
            smoothstep(.14,.63,p.y));
        let hull=mix(copper,vec3f(.49,.244,.074)*key,top);
        var finish=hull;
        let loaded=p.z>= -.65 && p.z<3.80 && abs(p.x)<1.10 && p.y<1.48;
        if loaded {
            // Keep the original ochre and stone rows, with light on the
            // upper faces and darker edges where the boxes meet the deck.
            let cargo=select(vec3f(.54,.58,.57),vec3f(.84,.436,.094),p.x<0.);
            finish=cargo*key*(.34+.66*top)+.18*lit;
        } else if p.y>.65 && p.z< -.70 {
            let cabin=vec3f(.73,.649,.454)*key;
            let slate=vec3f(.052,.092,.134)*key;
            finish=mix(.72*cabin+.34*lit,slate,top);
            if p.y>=1.43 && p.z< -2.90 {
                finish=select(iron,vec3f(.47,.071,.022)*key,color.r-color.b>.06);
            }
        } else if p.y>.65 {
            finish=iron+.26*lit;
        }
        let detail=1.-smoothstep(45.,60.,relief.chart.z);
        let tint=select(1.,6.+detail,loaded);
        return InstanceOut(vec4f(position,1.),vec4f(mix(lit,finish,detail),opacity),tint,p.z);
    } else if service && origin.w == 4. {
        // ocean_liner_1900: local +Z is the pointed bow. Shade the long
        // foredeck and the short afterdeck differently even in plan view.
        let along=p.z/max(.01,z.w);
        let level=height/max(.01,x.w);
        let sky=smoothstep(.16,.81,normal.y);
        let key=smoothstep(-.36,.84,sun);
        let bow=smoothstep(.39,.86,along);
        let stern=1.-smoothstep(-.88,-.30,along);
        let waterline=smoothstep(.08,.61,level);
        let cabin=smoothstep(.67,.95,level);
        let paint=lit/(1.+.48*max(lit.r,max(lit.g,lit.b)));
        // Keep the water contact dark. A cool upper sheer and a warmer
        // foredeck separate the bow from the short, shaded stern.
        let sheer=vec3f(.052,.083,.112)*(.46+.54*key+.68*bow);
        let hull=vec3f(.002,.004,.009)+waterline*(.24*paint+sheer)*(1.-.43*stern);
        let teak=paint*(.59+.23*key-.26*stern)+vec3f(.52,.257,.072)*bow;
        // Separate the lit roof from the shaded promenade. Apply the
        // longitudinal tint per fragment across the long cabin faces.
        let wall=paint*(.42+.22*key)+vec3f(.12,.145,.158);
        let roof=paint*(.50+.18*key)+vec3f(.42,.408,.35);
        shaded=mix(mix(hull,teak,sky),mix(wall,roof,sky),cabin);
        // Retain the four original dark caps and oxide-red barrel faces.
        let funnel=smoothstep(1.39,1.67,level);
        let oxide=smoothstep(.033,.14,color.r-color.b);
        let barrel=vec3f(.72,.086,.023)*(.79+.21*key)+.31*paint;
        shaded=mix(shaded,mix(vec3f(.004,.006,.010),barrel,oxide),funnel);
        // The opaque liner has one fade per instance. Store it in the
        // flat slot below the grove range. Interpolate signed X and Z
        // across the long deck triangles in the two remaining scalars.
        // The relief header is vertex-only. Use disjoint Z ranges for
        // the flat chart and the tilted view without packing the fade.
        let across=p.x/max(.01,x.w);
        let bias=select(2.,6.,relief.chart.w>=1.);
        return InstanceOut(vec4f(position,1.),vec4f(shaded,across),-2.-opacity,along-bias);
    } else if service && origin.w == 3. {
        // unit_steam_train has two slate roofs aft of the tender, with
        // a copper-coloured cab and the boiler at the positive Z end.
        let sky=smoothstep(.19,.82,normal.y);
        let key=smoothstep(-.39,.86,sun);
        let body=smoothstep(.41,.68,height);
        let roof=sky*smoothstep(1.55,1.78,height);
        let car=1.-smoothstep(.20,.33,p.z);
        let engine=smoothstep(2.59,2.79,p.z);
        let boiler=smoothstep(4.04,4.39,p.z);
        let slate=mix(vec3f(.17,.232,.305),vec3f(.32,.372,.405),
            smoothstep(-3.87,-3.74,p.z))*(.54+.55*key);
        let coach=mix(lit*vec3f(1.52,1.14,.86),slate+.42*lit,roof);
        let coal=vec3f(.006,.008,.012)+.22*lit;
        let copper=lit*vec3f(1.51,1.15,.89)+vec3f(.48,.167,.042)*roof*(.60+.40*key);
        let brass=smoothstep(.06,.25,color.r-color.b);
        // Keep the high stack dark against the curved boiler.
        let iron=lit*(.78+.36*key)+vec3f(.078,.102,.124)*sky*(1.-smoothstep(2.05,2.29,height));
        let nose=iron+vec3f(.60,.32,.057)*brass*(.55+.45*key);
        let train=mix(mix(coal,coach,car),mix(copper,nose,boiler),engine);
        // Keep local Z through rasterization. The real 0.12-unit opening
        // between the roofs usually falls between pixel centres.
        return InstanceOut(vec4f(position,1.),vec4f(mix(.40*lit,train,body),opacity),3.,p.z);
    } else if service {
        // The waterline sits at local Y zero. Keep a dark side under
        // the promenade even where the deck spans just a few pixels.
        let level=height/max(.01,x.w);
        let top=smoothstep(.22,.86,normal.y);
        let upper=smoothstep(.66,1.12,level);
        let side=(1.-top)*(1.-upper);
        let enamel=lit/(1.+.91*max(lit.r,max(lit.g,lit.b)));
        let steel=vec3f(.006,.012,.021)+.24*enamel;
        let deck=enamel*(.64+.24*top+.10*upper);
        let rim=top*smoothstep(.46,.92,sun)*smoothstep(.48,1.,level);
        shaded=mix(deck,steel,side)+vec3f(.068,.059,.044)*rim;
    } else if stone_arch {
        // The stone deck spans X +/-1.42 at Y 1.89. Measure its projected
        // width perpendicular to the span, including pitch and foreshortening.
        let along=normalize(z.xy*relief.chart.xy);
        let pixels=1.42*abs(dot(x.xy*relief.chart.xy,vec2f(-along.y,along.x)));
        let resolved=smoothstep(1.4,3.8,pixels);
        let key=plot_key(normalize(wing_axis(x.xy)),relief.pad.y!=0u);
        let top=smoothstep(.76,.96,normal.y)*smoothstep(1.72,1.88,height);
        let cap=smoothstep(1.90,2.21,height);
        let across=key.x*p.x/1.42;
        let paving=lit*vec3f(1.58,1.70,1.98)*(1.+.16*across+.14*cap);
        // Keep the existing stone colours on piers and recessed arches.
        // A single sample on a narrow crossing may see only the fascia.
        let face=dot(normal.xz,key);
        let shelter=(.65+.35*smoothstep(.06,1.82,height))*(1.-.36*max(0.,-normal.y));
        let wall=color.rgb*vec3f(.64,.69,.79)*(.82+.39*face)*shelter;
        let side=mix(.70*lit+vec3f(.080,.074,.065),wall,resolved);
        shaded=mix(lit,mix(side,paving,top),1.-smoothstep(52.,94.,relief.chart.z));
    } else if raw_x.w<= -16. && raw_z.w>0. && !site {
        var pigment=color.rgb;
        if raw_z.w==1. {
            // Local steel-shop paint only. Leave the brick classification
            // range, the chimney caps and the separate load term intact.
            let hall=1.-smoothstep(3.6,4.9,height);
            let oxide=max(0.,pigment.r-pigment.b-.08);
            let face=smoothstep(-.40,.51,sun-.73*normal.y);
            let pitch=smoothstep(.19,.55,normal.y)*smoothstep(1.42,1.63,height);
            pigment+=vec3f(-.33,.13,.09)*oxide*hall;
            // The zinc ridge caps the two sloping iron faces. Carry their
            // shared key light down to the eaves, leaving the foundation
            // darker than the brickwork above the original ground datum.
            let ridge=smoothstep(.84,.98,normal.y)*smoothstep(2.80,3.59,height);
            let footing=smoothstep(-.05,.61,height);
            let lift=mix((.72+.31*face)*(.47+.53*footing),.38+.98*face+.30*ridge,pitch);
            pigment+=vec3f(min(pigment.r,min(pigment.g,pigment.b))*(lift-1.)*hall);
        }
        // Reuse the winding house, iron braces and ochre sheaves.
        let halite=raw_z.w==HALITE_FINISH;
        var miniature=0.;
        if raw_z.w==1. || raw_z.w==5. || raw_z.w==8. {
            // Recover the ground scale from the horizontal axis, independent
            // of the roof stretch. Only the confined 16 and 29 plots qualify.
            let metres=length(wing_axis(x.xy))*.5*relief.chart.z/max(.01,relief.chart.w);
            if metres>0. && metres<33. {
                miniature=select(.55,1.,metres<22.)*(1.-smoothstep(48.,78.,relief.chart.z));
            }
        }
        shaded=facility_surface(select(raw_z.w,2.,halite),raw_origin.w,pigment,normal,p,sun,miniature);
        if halite {
            let kit=p.xz-(vec2f(3.955,2.55)-vec2f(x.w,z.w));
            if height>=0. && height<=1.38 && pile_radius_squared(kit)<=1.001 {
                // Cool salt in shade, warm broken facets toward the sun.
                // Retain the dark contact edge even against snow.
                let face=smoothstep(-.29,.68,sun);
                let rise_light=smoothstep(.02,1.14,height);
                shaded=mix(vec3f(.12,.19,.28),vec3f(.93,.89,.78),face)*(.30+.70*rise_light);
            }
        } else if raw_z.w==2. && height>=0. && height<=1.38 {
            // Only the two coal mounds. Let their upper facets reflect the
            // sky and the plot key, leaving the dark toe and workload intact.
            let kit=p.xz-(vec2f(3.955,2.55)-vec2f(x.w,z.w));
            if pile_radius_squared(kit)<=1.001 {
                let rise_light=smoothstep(.24,1.06,height);
                let sky=smoothstep(.04,.87,normal.y);
                let face=smoothstep(-.43,.51,sun-.73*normal.y);
                let detail=1.-smoothstep(48.,88.,relief.chart.z);
                shaded+=vec3f(.093,.125,.157)*rise_light*detail*(.23+.77*sky)*(.15+.85*face);
            }
        } else if raw_z.w>=11. && raw_z.w<=14. {
            // The village is one multi-house mesh. Carry the same broad
            // light across it while keeping the pitch of each small roof.
            if profile.regional {
                let tiles=village_roof(raw_z.w,shaded,color.rgb,normal.y,height);
                shaded=mix(tiles,shaded,smoothstep(48.,78.,relief.chart.z));
            }
            let local=plan/max(vec2f(.01),vec2f(x.w,z.w));
            let exposure=smoothstep(-.83,.83,dot(local,key_axis));
            let slope=smoothstep(-.38,.43,sun-.73*normal.y);
            let foot=smoothstep(.01,.91,height);
            let pitch=smoothstep(.19,.70,normal.y)*foot;
            let shade=mix(.48,.94+.26*exposure,foot);
            let tile=mix(vec3f(.66,.75,.87),vec3f(1.24,1.10,.92),slope);
            shaded=shaded*shade*mix(vec3f(1.),tile,pitch)
                +vec3f(.057,.052,.037)*pitch*exposure;
        }
    } else if district {
        // The packed finish belongs only to raised, upward-facing facets.
        // Keep the plinth on the same stone swatch as the ground below it.
        let code = u32(origin.w);
        let paving = swatch(code);
        var roof = swatch(code>>12u);
        if profile.regional && normal.y>.18 && color.g<=color.r {
            // The dry kit keeps the street's three original clay grades.
            // Leave verdigris, vertical walls and the plinth untouched.
            let grade=clamp((255.*roof.r-136.)/32.,0.,1.);
            let stone_roof=mix(vec3f(.54,.385,.27),vec3f(.74,.65,.50),grade);
            roof=mix(stone_roof,roof,smoothstep(52.,120.,relief.chart.z));
        }
        let upper = smoothstep(.18,.65,normal.y)*smoothstep(.025,.21,height);
        let value = dot(color.rgb,vec3f(.2126,.7152,.0722));
        // Retain the original timber, plaster and brick colour on the
        // verticals and pick up reflected light from the local paving.
        let wall = vec3f(.225,.207,.18)+.29*paving+.43*color.rgb;
        let stone = mix(wall,paving,smoothstep(.25,.85,normal.y));
        // Each wing already faces its street. Remove the shared vertical
        // light from the pitch contrast so opposite roof faces separate
        // even at shallow angles. Keep flat tops on the sky value.
        let depth_axis=wing_axis(z.xy);
        var rake=sun-.73*normal.y;
        var sky_normal=normal.y;
        if raw_x.w<= -16. && raw_z.w==0. && upper>0. && normal.y<.996 && relief.chart.z<120. {
            // frontages::draw scales each wing independently. View::matrix
            // puts -cos(pitch)/(4*height*mpp) in the upright depth axis.
            // Recover all three lengths in wing_axis units (2*cos/mpp).
            // Inverse scale only the light normal. The original pitch
            // still identifies plaster, paving and the roof itself.
            let rise_axis=8.*y.z*relief.chart.y;
            let scale2=vec3f(dot(basis,basis),rise_axis*rise_axis,dot(depth_axis,depth_axis));
            let corrected=normalize(normal*inverseSqrt(max(scale2,vec3f(1e-12))));
            let gain=upper*(1.-smoothstep(52.,120.,relief.chart.z));
            rake=mix(rake,dot(corrected.xz,key_axis),gain);
            sky_normal=mix(sky_normal,corrected.y,gain);
        }
        let pitch=smoothstep(-.32,.39,rake);
        // Let the long eave carry one wash across separate roof facets.
        // A return wing can run along Z instead of the street's X axis.
        let brush=wing_brush();
        let wing=plan/max(vec2f(.01),vec2f(x.w,z.w));
        var wash=wing;
        var frontage=0.;
        var small_plot=0.;
        if raw_x.w<= -16. && raw_z.w==0. && raw_origin.w>1. {
            // Invert frontages::parcel_frame. A single light gradient now
            // crosses the street wing, side returns and rear of this yard.
            // Keep the real pitch normals for the smaller changes of plane.
            let frame=u32(raw_origin.w);
            let center=vec2f(vec2u(frame,frame>>6u)&vec2u(63u))/31.-1.;
            let extent=vec2f(vec2u(frame>>12u,frame>>18u)&vec2u(63u))/63.;
            let parcel=center+wing*extent;
            frontage=1.-smoothstep(52.,120.,relief.chart.z);
            wash=mix(wing,parcel,frontage*(.65+.29*brush));
        } else {
            let width=basis*x.w;
            let depth=depth_axis*z.w;
            let wx=dot(width,width);
            let wz=dot(depth,depth);
            // Use the existing width in chart metres, independent of
            // zoom. Street wings above already share one parcel wash.
            // Outer homes occupy .59-.81 of the 272 m street module.
            let metres=sqrt(max(wx,wz))*relief.chart.z/relief.chart.w;
            small_plot=(1.-smoothstep(168.,242.,metres))*(1.-smoothstep(52.,120.,relief.chart.z));
            let along_x=smoothstep(.31,.69,wx/max(.000001,wx+wz));
            let sweep=mix(vec2f(1.46,.39),vec2f(.39,1.46),along_x);
            wash*=mix(vec2f(1.),sweep,brush);
        }
        let side=dot(wash,key_axis);
        let exposure=smoothstep(-.69,.69,side);
        let facet=mix(pitch,.72,smoothstep(.90,.996,sky_normal));
        let pitch_gain=select(0.,.10*(1.-smoothstep(52.,120.,relief.chart.z)),solar);
        let plane=mix(facet,exposure,.33+.27*brush+frontage*(.15*brush-.07)-pitch_gain);
        // Keep the regional tiles. Put the extra contrast in their own
        // pigment and reduce the small albedo changes between triangles.
        let tiles=roof*(.75+.43*plane+.13*value+brush*(.38*plane-.16-.07*value))
            +mix(vec3f(.026,.038,.057),vec3f(.122,.134,.139),plane);
        let key=mix(smoothstep(-.57,.55,sun),exposure,.22+.20*brush);
        let skylight=mix(vec3f(.66,.73,.82),vec3f(1.12,1.06,.97),key);
        let masonry_face=stone*skylight*(.21+.79*ao);
        // Only the actual horizontal footing picks up the plot stone.
        // No new surface joins the gaps between separate wings.
        let flags=smoothstep(.83,.99,normal.y)*(1.-upper);
        let court=paving*(.67+.42*exposure);
        let lower=mix(masonry_face,court,flags*(.40+.47*brush));
        // Separate the lit pitch from the shaded wall using the existing
        // roof pigment. Only the mesh's lowest faces take the contact tone.
        let slope_tone=.38*(facet-.5)+.21*(exposure-.5);
        let wall_tone=.16*(key-.5)-.34*(1.-ao);
        // Pick out the exposed gables on small plots and carry a cooler
        // self-shadow under their eaves. Preserve the district swatches.
        let gable=mix(vec3f(.79,.84,.91),vec3f(1.16,1.09,.99),facet);
        let cladding=mix(vec3f(.75,.79,.83),vec3f(1.08,1.03,.94),key*ao);
        let pigment=mix(lower,tiles,upper)*(1.+frontage*mix(wall_tone,slope_tone,upper));
        let paint=pigment*mix(vec3f(1.),mix(cladding,gable,upper),small_plot);
        shaded=pow(paint,vec3f(2.2));
        if profile.housing && (relief.pad.y>>22u)!=0u {
            // A street kit can contain sixteen houses in five pixels.
            // The block centre is not the centre of each pitched roof.
            // Carry one run of windows around a street corner, anchored
            // to the fixed plot and the actual raised faces of its kit.
            let night=f32(relief.pad.y>>22u)/1023.;
            let end=select(-1.,1.,(u32(-raw_x.w-16.)&1u)!=0u);
            let along=end*wing.x;
            let run=smoothstep(-.26,.44,.55*along-wing.y)*smoothstep(-.96,.08,along);
            let facing=smoothstep(-.48,.42,.55*end*normal.x-normal.z);
            let close=1.-smoothstep(52.,120.,relief.chart.z);
            // Keep direct light on the street wall. A pitched face carries
            // a weaker return, falling towards the ridge even in plan view.
            let upright_face=1.-smoothstep(.16,.43,abs(normal.y));
            let eave=smoothstep(.18,.47,normal.y)*(1.-smoothstep(.955,.999,normal.y));
            let ridge=smoothstep(.54,1.,height);
            // Keep the street end legible when the wall projects to less
            // than a pixel. Follow the same run and taper across the pitch.
            let street=close*smoothstep(.48,.95,facing)*smoothstep(.37,.88,run);
            let wall=upright_face*mix(.48-.23*close,1.+.09*street,facing);
            let distant=smoothstep(26.,48.,relief.chart.z);
            let return_light=mix(.21,.43,facing)*(1.-close*(.08+.44*ridge));
            let reflected=eave*mix(return_light,.64+.05*distant-.29*ridge,street);
            let aperture=run*smoothstep(.08,.48-.16*street,height)*max(wall,reflected);
            return InstanceOut(vec4f(position,1.),vec4f(shaded,opacity),HOUSE_NIGHT+night,aperture);
        }
    } else if monument {
        // Census miniatures carry their own stone, roof, bridge and water
        // colours. Modulate the original linear pigment on each face.
        let span=max(vec2f(.01),vec2f(x.w,z.w));
        let level=height/max(span.x,span.y);
        let across=dot(plan/span,key_axis);
        let sky=clamp(normal.y,0.,1.);
        let horizontal=smoothstep(.88,.995,sky);
        // Remove the common vertical light from the two roof pitches.
        // A pitched face and a wall below it still share the same sun.
        let facing=smoothstep(-.37,.42,dot(normal.xz,key_axis));
        let high=smoothstep(.035,.24,level);
        let crown=smoothstep(.31,.89,level);
        let exposure=smoothstep(-.78,.78,across);
        let slope=smoothstep(.12,.65,sky);
        let wall=.29+.69*facing;
        let pitch=.39+.91*facing;
        let planes=mix(mix(wall,pitch,slope),.76+.27*exposure,horizontal);
        // Recess the low courts and the skirt. Preserve the value
        // differences between adjacent stones on raised terraces.
        let court=.36+.26*exposure;
        let footing=horizontal*(1.-high);
        let rise_light=.57+.43*high+.13*crown;
        let diffuse=mix(planes*rise_light,court,footing);
        let lip=high*slope*(.25+.75*facing)*(.47+.53*crown);
        let trim=lip*(1.-.71*horizontal);
        let coat=color.rgb*(diffuse+.16*trim);
        let peak=max(coat.r,max(coat.g,coat.b));
        let excess=max(0.,peak-.74);
        shaded=coat*(1.-excess*excess/((.26+excess)*max(.74,peak)));
    } else if site {
        // Metropolitan anchors retain their linear vertex pigments.
        // The vertical part of the key would otherwise saturate both
        // slopes of a shallow roof, leaving only a pale disc.
        let span=max(vec2f(.01),vec2f(x.w,z.w));
        let level=height/max(span.x,span.y);
        let raised=smoothstep(.01,.19,level);
        let crest=smoothstep(.31,1.08,level);
        let facing=smoothstep(-.31,.36,sun-.73*normal.y);
        let sky=smoothstep(.07,.70,normal.y);
        let flat=smoothstep(.91,.997,normal.y);
        let across=clamp(.5+.65*dot(plan/span,key_axis),0.,1.);
        let key=mix(facing,.42+.35*across,flat);
        // Recess skirts and low courts. Let the mesh's pitched planes
        // and sunward tower faces carry the strongest colour contrast.
        let lift=(.50+.50*raised)*(.80+.20*ao);
        let ambient_face=vec3f(.31,.36,.46)+.12*sky;
        // The lateral key distinguishes pitches but omits the vertical
        // component of the shared light. Restore part of it on raised
        // upward faces only, leaving low courts and vertical walls alone.
        let overhead=raised*sky*max(0.,sun)*(.37+.28*crest);
        let direct=vec3f(1.13,1.04,.90)*(key*(.83+.44*sky+.43*crest)+overhead);
        let lip=raised*key*(.12+.46*crest+.42*sky)*(1.-.76*flat);
        let coat=color.rgb*(ambient_face+direct)*lift+vec3f(.076,.063,.042)*lip;
        let peak=max(coat.r,max(coat.g,coat.b));
        let excess=max(0.,peak-.56);
        shaded=coat*(1.-excess*excess/((.23+excess)*max(.56,peak)));
    }
    // Linear baseColorFactor * COLOR_0 was packed per primitive at cold upload.
    return InstanceOut(vec4f(position,1.),vec4f(shaded,opacity),select(origin.w,1.,architecture || service),height);
}

// Interpolate in linear space before encoding for the UNORM map surface.
fn encode(input: InstanceOut) -> vec4f {
    var linear = input.rgba.rgb;
    var tint=abs(input.tint);
    if input.tint>HOUSE_NIGHT {
        // Keep fractional coverage of subpixel wall and eave triangles.
        // The same blue night atmosphere still covers these amber faces.
        let warm=(input.tint-HOUSE_NIGHT)*smoothstep(.035,.76,input.height);
        let amber=mix(vec3f(.79,.46,.19),vec3f(1.,.58,.12),smoothstep(.39,.78,input.height));
        linear=mix(linear,amber,.88*warm);
        tint=1.;
    }
    let rgb = select(1.055*pow(linear,vec3f(1./2.4))-.055,12.92*linear,linear<=vec3f(.0031308));
    return vec4f(rgb*tint,input.rgba.a);
}

fn forest_color(input: InstanceOut) -> vec4f {
    let leaf=smoothstep(.035,.58,input.height);
    let rgba=encode(input);
    return vec4f(mix(vec3f(.22,.21,.14),rgba.rgb,leaf),rgba.a*leaf);
}

// Bound only for the three indirect forest meshes. A discarded fragment
// leaves both the existing ground colour and the depth buffer untouched.
@group(2) @binding(0) var military_mask:texture_2d<f32>;
@fragment fn marked_forest(input: InstanceOut) -> @location(0) vec4f {
    if input.height<=0. || textureLoad(military_mask,vec2i(input.position.xy),0).r>=.57 {
        discard;
    }
    return forest_color(input);
}

@fragment
fn solid(input: InstanceOut) -> @location(0) vec4f {
    if input.tint>=6. && input.tint<=7. {
        // The two actual gaps between the forward bays are subpixel.
        let seam=1.-smoothstep(.07,.39,abs(abs(input.height-1.57)-.76));
        let finish=input.rgba.rgb*(1.-.71*seam*(input.tint-6.));
        return encode(InstanceOut(input.position,vec4f(finish,input.rgba.a),1.,0.));
    }
    if input.tint==3. {
        // Fall off towards the couplers, without interrupting the chassis.
        let seam=1.-smoothstep(.10,.46,abs(input.height+3.805));
        let joint=1.-smoothstep(.08,.34,abs(input.height-.25));
        let finish=input.rgba.rgb*(1.-.79*max(seam,joint));
        return encode(InstanceOut(input.position,vec4f(finish,input.rgba.a),1.,0.));
    }
    if input.tint<0. {
        if input.height<=0. {
            // Only the liner shares this range with the buried tree
            // bases. Ordinary opaque faces and visible leaves bypass it.
            if input.tint<= -2. {
                let plan_view=select(0.,1.,input.height < -4.);
                let along=input.height+2.+4.*plan_view;
                let across=abs(input.rgba.a);
                let bow=smoothstep(.36,.78,along);
                let stern=1.-smoothstep(-.81,-.37+.13*plan_view,along);
                // The four raked funnels meet the roof at local Z about
                // -42, -12, 18 and 48 m. From overhead the openings are
                // 1.75 m aft of those roots. Filter their contact on the
                // pale roof only, preserving the red barrels and dark caps.
                let z=along*105.+42.+1.75*plan_view;
                let station=clamp(round(z/30.),0.,3.);
                let offset=vec2f((z-30.*station)/6.5,across*1.92);
                let contact=1.-smoothstep(.16+.21*plan_view,1.06+.46*plan_view,dot(offset,offset));
                let pale=smoothstep(.16,.44,input.rgba.g);
                let fore=mix(vec3f(1.),vec3f(1.14,.86,.56)-plan_view*vec3f(.06,.14,.24),bow);
                let deck=fore*mix(vec3f(1.),vec3f(.34,.46,.59)-plan_view*vec3f(.18,.21,.24),stern);
                // Let the mesh taper the bow. Darken only the outer rail,
                // keeping the white promenade clear of the waterline tone.
                let side=smoothstep(.71-.25*plan_view,.99-.22*plan_view,across);
                let wash=mix(vec3f(1.),deck,max(pale,smoothstep(.48,.71,abs(along))));
                let shade=mix(vec3f(.61),vec3f(.83,.93,.96),plan_view)*contact*pale;
                let finish=wash*(vec3f(1.)-shade)*mix(vec3f(1.),vec3f(.17,.21,.26),side);
                let hull=vec4f(input.rgba.rgb*finish,-input.tint-2.);
                return encode(InstanceOut(input.position,hull,1.,0.));
            }
            discard;
        }
        return forest_color(input);
    }
    return encode(input);
}

@fragment
fn wake(input: InstanceOut) -> @location(0) vec4f {
    if input.tint==5. || input.tint==8. {
        // Lift weak coverage on the liner and barge strips without
        // filling the gap between them or their transparent outer edges.
        let a=input.rgba.x;
        let crest=a/(.048+.952*a);
        let trail=input.height;
        let outer_foam=smoothstep(.02,.32,abs(input.rgba.z)-.46*trail);
        let root=1.-smoothstep(.08,.48,trail);
        let veil=1.-smoothstep(.48,1.,trail);
        let white=clamp(.22*input.rgba.w+.52*crest+.24*outer_foam+.14*root,0.,1.);
        let froth=mix(vec3f(.57,.81,.86),vec3f(.97,.99,.98),white);
        return vec4f(froth,input.rgba.y*crest*veil*(.72+.16*outer_foam+.10*root));
    }
    let foam=encode(input);
    return vec4f(mix(foam.rgb,vec3f(.84,.934,.962),.27),min(1.,1.16*foam.a));
}

// Shadow-pass tags outside the grove and smoke tint ranges.
const HAMLET_CONTACT: f32 = -13.;
const STATION_CONTACT: f32 = -14.;
const PORT_CONTACT: f32 = -15.;
const WHARF_CONTACT: f32 = -16.;
const MILL_CONTACT: f32 = -17.;
const MINE_CONTACT: f32 = -18.;
const MONUMENT_CONTACT: f32 = -19.;
// Streamed forest shadows alone use the interval [-21,-20] for snow.
const FOREST_CONTACT: f32 = -20.;

@vertex
fn base(@builtin(vertex_index) index: u32, @location(3) raw_x: vec4f, @location(4) upright: vec3f,
        @location(5) raw_z: vec4f, @location(6) raw_origin: vec4f) -> InstanceOut {
    let profile=instance_profile(raw_x.w,raw_z.w,raw_origin.w);
    let x=vec4f(raw_x.xyz,profile.width);
    let z=vec4f(raw_z.xyz,profile.depth);
    let origin=vec4f(raw_origin.xyz,profile.tint);
    let y=vec4f(0.,upright);
    let corners = array<vec2f,6>(vec2f(-1.,-1.),vec2f(1.,-1.),vec2f(1.,1.),
        vec2f(1.,1.),vec2f(-1.,1.),vec2f(-1.,-1.));
    let uv = corners[index];
    if raw_origin.w == -2. && raw_x.w >= 2. {
        // Fixed stack. The three strips share one continuous age coordinate.
        let age = (raw_z.w + .5*(1.+uv.y))/3.;
        let p = raw_origin.xyz + floor_offset(upright.xy) + uv.x*raw_x.xyz + uv.y*raw_z.xyz;
        return InstanceOut(vec4f(p,1.),vec4f(uv.x,age,raw_x.w-2.,upright.z),-2.,1.);
    }
    let span=select(vec2f(x.w,z.w),vec2f(select(1.52,.72,x.w== -4.)),origin.w<0. && origin.w!= -2.);
    let shaft=raw_z.w==2. || raw_z.w==HALITE_FINISH;
    let works=raw_x.w<= -16. && (raw_z.w==1. || shaft || raw_z.w==5. || raw_z.w==8.);
    let station=raw_x.w<= -16. && raw_z.w==7.;
    let village=raw_x.w<= -16. && raw_z.w>=11. && raw_z.w<=14.;
    let fitted=works || station || village;
    var offset = (uv.x*x.xyz*span.x + uv.y*z.xyz*span.y)*select(1.38,1.,fitted);
    var opacity = y.w;
    if fitted {
        // Stay inside the rotated, water-tested footprint. The station
        // wings have unequal scales, so recover east from one world axis.
        let east=normalize(wing_axis(x.xy));
        let down=-plot_key(east,relief.pad.y!=0u);
        var tag=select(PORT_CONTACT,WHARF_CONTACT,raw_z.w==8.);
        if shaft { tag=MINE_CONTACT; }
        if raw_z.w==1. { tag=MILL_CONTACT; }
        if station { tag=STATION_CONTACT; }
        if village { tag=HAMLET_CONTACT; }
        let position=vec4f(origin.xyz+offset+floor_offset(origin.xy+offset.xy),1.);
        return InstanceOut(position,vec4f(uv,down),tag,opacity);
    }
    if origin.w<0. && origin.w!= -2. {
        // Offset the grove shadow down-sun in the ground plane, independent
        // of the randomly rotated cluster axes.
        let east=normalize(vec2f(x.x,z.x));
        let drift=vec2f(.58*east.x-.46*east.y,.58*east.y+.46*east.x);
        offset+=x.xyz*drift.x+z.xyz*drift.y;
        if raw_x.w> -16. {
            // Keep the projected quad fixed. Its root is at -shift in UV,
            // much closer to the edge for a single crown than for a stand.
            let shift=drift/(1.38*span.x);
            let coat=floor(z.w*.5);
            let closure=floor((coat+32.)/65.)/15.;
            let snow=z.w-2.*coat;
            let position=vec4f(origin.xyz+offset+floor_offset(origin.xy+offset.xy),1.);
            let row=vec4f(uv,dot(uv,shift),opacity*(.91+.22*closure));
            return InstanceOut(position,row,FOREST_CONTACT-snow,dot(shift,shift));
        }
    } else if raw_x.w<= -16. && origin.w>1. {
        // Weight the existing corners away from the roof's key light.
        // Street wings keep their short contact falloff below, without
        // moving the quad into the yard or across a neighbouring parcel.
        let east=normalize(wing_axis(x.xy));
        let down=-plot_key(east,relief.pad.y!=0u);
        let shade=dot(uv,down);
        opacity*=1.18+.77*shade;
        if raw_z.w==0. && raw_origin.w>1. {
            // Weight the original shadow towards the foot of the unlit
            // wall. Leave the quad, courtyard opening and edge fade intact.
            opacity*=1.+(.10+.20*shade)*(1.-smoothstep(52.,120.,relief.chart.z));
        }
    }
    let position=vec4f(origin.xyz+offset+floor_offset(origin.xy+offset.xy),1.);
    if raw_x.w<= -16. && (raw_z.w==15. || origin.w==.5) {
        // Reuse the plinth's original quad. Interpolate distance down-sun
        // in the same local frame as the miniature's roof pitches.
        let east=normalize(select(vec2f(x.x,z.x),wing_axis(x.xy),relief.pad.y!=0u));
        let down=-plot_key(east,relief.pad.y!=0u);
        return InstanceOut(position,vec4f(uv,dot(uv,down),opacity),MONUMENT_CONTACT,0.);
    }
    let contact=raw_x.w<= -16. && origin.w>1.;
    var brush=0.;
    if contact { brush=wing_brush(); }
    return InstanceOut(position,vec4f(uv,select(0.,1.,contact),opacity),origin.w,brush);
}

// Footprints from world_kit_v1/source/models.py, before XZ centring.
// The roof monitors and winding gear sit inside the walls below them.
fn work_walls(p:vec2f, a:vec4f, b:vec4f) -> f32 {
    let first=abs(p-a.xy)-a.zw;
    let second=abs(p-b.xy)-b.zw;
    let gap=min(max(first.x,first.y),max(second.x,second.y));
    return 1.-smoothstep(-.04,.87,gap);
}

fn works_contact(p:vec2f,kind:f32) -> f32 {
    if kind==MILL_CONTACT {
        // Three contiguous bays and the low block under the side canopy.
        let wall=work_walls(p,vec4f(-.60,.68,2.775,2.22),vec4f(3.34,-.16,.535,1.455));
        let stack=vec2f(abs(p.x+.875)-.975,p.y+2.73);
        let foot=1.-smoothstep(.40,1.38,dot(stack,stack));
        return max(wall,foot);
    }
    if kind==PORT_CONTACT {
        // Two shoreline stores share a plinth. Leave a channel between
        // that block and the seaward crane pier.
        return work_walls(p,vec4f(-2.02,-1.23,1.57,2.95),vec4f(1.05,.94,1.32,2.98));
    }
    if kind==WHARF_CONTACT {
        // Short pile shoes, not a solid slab under the timber fingers.
        let a=abs(p-vec2f(1.08,.22))-vec2f(.74,2.87);
        let b=abs(p-vec2f(3.04,-.56))-vec2f(.74,2.09);
        let wall=abs(p-vec2f(-1.42,-1.11))-vec2f(1.445,2.86);
        let piles=1.-smoothstep(.012,.43,min(dot(a,a),dot(b,b)));
        return max(piles,1.-smoothstep(-.04,.71,max(wall.x,wall.y)));
    }
    // The four legs land on a common brick base beside the winding house.
    let wall=work_walls(p,vec4f(.45,-1.,1.12,1.065),vec4f(-2.7,-.64,1.14,1.795));
    let piles=1.-smoothstep(.68,2.52,pile_radius_squared(p));
    return max(wall,.84*piles);
}

@fragment
fn shadow(input: InstanceOut) -> @location(0) vec4f {
    let d = abs(input.rgba.xy);
    if input.tint==MONUMENT_CONTACT {
        // The plinth ends near .725. Keep the old rounded outer limit
        // and concentrate contact at the foot of the shaded walls.
        let radius=mix(max(d.x,d.y),length(d),.45);
        let side=smoothstep(-.23,.46,input.rgba.z);
        let foot=1.-smoothstep(.67,.88+.12*side,radius);
        return vec4f(.051,.042,.035,(.12+.47*side)*foot*input.rgba.w);
    }
    if input.tint>=MINE_CONTACT && input.tint<=HAMLET_CONTACT {
        let uv=input.rgba.xy;
        let down=input.rgba.zw;
        let side=smoothstep(-.52,.56,dot(uv,down));
        let rim=1.-smoothstep(.80,1.,max(d.x,d.y));
        if input.tint==STATION_CONTACT || input.tint==HAMLET_CONTACT {
            let station=input.tint==STATION_CONTACT;
            let local=abs(uv-down*select(.21,.12,station));
            let r=mix(max(local.x,local.y),length(local),select(.71,.12,station));
            let core=1.-smoothstep(.48,1.08,r);
            return vec4f(.084,.071,.055,(.31+.34*side)*core*rim*input.height);
        }
        // Reconstruct the original kit coordinates from its centred
        // world_kit_v1 bounds. Each offset also registers the fittings.
        var p=uv*vec2f(3.5925,3.11555)-vec2f(.3625,-.56555);
        if input.tint==MILL_CONTACT {
            p=uv*vec2f(3.8935,3.14597)-vec2f(-.4615,.12097);
        } else if input.tint==PORT_CONTACT {
            p=uv*vec2f(4.07429,4.0825)-vec2f(-.40929,.1725);
        } else if input.tint==WHARF_CONTACT {
            p=uv*vec2f(3.475,3.6625)-vec2f(-.565,.3825);
        }
        let foot=works_contact(p,input.tint);
        let projected=works_contact(p-down*1.47,input.tint);
        let depth=.51*foot+.34*projected*(1.-.62*foot);
        let ink=mix(vec3f(.128,.114,.098),vec3f(.038,.036,.035),foot);
        return vec4f(ink,depth*(.78+.44*side)*rim*input.height);
    }
    if input.tint == -2. {
        if input.height > .5 {
            let age=input.rgba.y;
            let cycle=6.2831853*(age-input.rgba.z);
            let roll=sin(2.*cycle);
            let lateral=input.rgba.x-.15*age*sin(cycle);
            let width=.22+age*(.62+.10*roll);
            let core=1.-smoothstep(.05,1.,abs(lateral)/width);
            let density=smoothstep(0.,.08,age)*(1.-smoothstep(.28,1.,age));
            let ash=mix(vec3f(.20,.19,.18),vec3f(.56,.54,.50),age);
            return vec4f(ash,input.rgba.w*core*density*(.81+.13*roll));
        }
        return vec4f(.76,.74,.69,input.rgba.w*(1.-smoothstep(.04,1.,length(d))));
    }
    if input.tint<=FOREST_CONTACT {
        // Recover squared distance to the stand's foot and the component
        // across the cast direction from the two interpolated dot products.
        let r2=dot(d,d);
        let along=input.rgba.z;
        let shift2=input.height;
        let root2=r2+2.*along+shift2;
        let cross2=r2*shift2-along*along;
        let foot=1.-smoothstep(0.,.33*(1.-shift2),root2);
        let crown=1.-smoothstep(0.,.84,r2+4.*cross2);
        // Thin the outer veil inside the old unit disc. Snow cools the
        // diffuse crown shadow more than the sheltered ground at the foot.
        let rim=1.-smoothstep(.56,1.,r2);
        let snow=FOREST_CONTACT-input.tint;
        let ink=mix(vec3f(.087,.085,.058),vec3f(.155,.188,.248),snow*(1.-.58*foot));
        let depth=.34*foot+(.23-.07*snow)*crown;
        return vec4f(ink,depth*rim*input.rgba.w);
    }
    if input.tint < 0. {
        let r=length(d);
        let veil=1.-smoothstep(.04,1.,r);
        return vec4f(.115,.105,.072,.44*veil*input.rgba.w);
    }
    // A wing's outer wall lands at 1/1.38 of the quad. Let the soft
    // contact follow its corners without filling the courtyard.
    let contact=input.rgba.z>.5;
    let radius=mix(max(d.x,d.y),length(d),select(.45,.18,contact));
    let end=select(1.,select(.78,.90,contact),input.tint>1.);
    let fade=1.-smoothstep(select(.35,.54+.13*input.height,contact),end,radius);
    let ink=select(vec4f(.048,.035,.027,.56),vec4f(.090,.078,.066,.42),contact);
    return vec4f(ink.rgb,ink.a*fade*input.rgba.w);
}
