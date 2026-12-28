// Local y is in the asset's original metres. Preserve authored differences
// between masonry, timber, iron, cargo and the wet stone of the quay.
fn facility_surface(code:f32, load:f32, paint:vec3f, normal:vec3f, p:vec3f, sun:f32) -> vec3f {
    let height=p.y;
    let roof=smoothstep(.26,.86,normal.y);
    let raised=smoothstep(-.06,.55,height);
    let key=smoothstep(-.18,.84,sun);
    let edge=smoothstep(.52,.97,sun)*raised;
    let pigment=mix(vec3f(.62,.73,.84),vec3f(1.31,1.19,.99),key);
    let glaze=paint*pigment*mix(.69,1.,raised);
    if code==7. {
        let station=mix(vec3f(1.37,.88,.66),vec3f(.70,1.05,1.31),roof);
        return glaze*station+vec3f(.111,.114,.122)*edge;
    }
    // Broad strokes are interpolated from the original faces. Follow the
    // long axis on a roof, and carry the wash up the exposed side below.
    let along=mix(p.y*.78+.19*dot(normal.xz,p.xz),p.x*.29+p.z*.66,roof);
    let pass_light=smoothstep(-.75,.98,along+.42*normal.x-.30*normal.z);
    let wash=mix(vec3f(.78,.84,.94),vec3f(1.13,1.07,.95),pass_light);
    let upper=roof*raised;
    // These small silhouettes have only a few visible pixels in plan
    // view. Separate adjacent facets with the authored slope, height
    // and albedo rather than stamping tiny lines on top of the mesh.
    // Installed mills and mines turn with their plots. Use the lateral
    // part of the same key as the walls on both faces of each pitch.
    let pitch=clamp(select(.81*normal.x-.59*normal.z,
        1.46*(sun-.73*normal.y),code==1. || code==2.),-1.,1.);
    let rake=smoothstep(-.46,.55,pitch+.26*pass_light);
    let skylight=upper*(.31+.69*rake);
    let eave=raised*(1.-roof)*(.25+.75*key);
    let cool_face=vec3f(.65,.89,1.17);
    let wood=vec3f(1.36,1.05,.77);
    let iron=mix(vec3f(.69,.84,1.06),vec3f(1.06,1.14,1.19),key);
    var light=vec3f(0.);
    var reflected=vec3f(0.);
    var coat=vec3f(1.);
    if code==1. {
        // Hot masonry at the foot of a working steel shop. The grade
        // comes from settled shifts, never from district registration.
        let shop=raised*(1.-smoothstep(1.,2.6,height))*(1.-roof);
        let shaft=smoothstep(3.6,4.9,height);
        // The monitor pitches have normal.y near .57. Include the full
        // slope, but keep the brick gable ends and the doors below it.
        let monitor=smoothstep(.19,.55,normal.y)*smoothstep(1.42,1.63,height)*(1.-shaft);
        let ridge=monitor*smoothstep(.83,.98,normal.y);
        let brick=smoothstep(.046,.078,paint.r-paint.b);
        let collar=smoothstep(5.1,5.36,height)*(1.-brick);
        let stack=shaft*(1.-roof)*brick;
        light=vec3f(1.25,.245,.032)*load*(shop+.13*edge);
        coat=mix(vec3f(1.34,.91,.77),iron*vec3f(.72,.94,1.15),monitor);
        coat=mix(coat,vec3f(1.38,.84,.62)*(.71+.39*key),stack);
        // Cooler iron collars frame the original coal-black mouths.
        coat=mix(coat,vec3f(.34,.43,.53),collar);
        let gleam=monitor*(.07+.68*rake)+.43*ridge;
        reflected=vec3f(.266,.355,.439)*gleam
            +vec3f(.152,.084,.044)*stack*key
            +vec3f(.068,.029,.016)*eave*brick*(1.-shaft);
    } else if code==2. || code==3. {
        let tower=smoothstep(1.2,4.5,height);
        let ore=select(vec3f(.71,.85,.98),vec3f(1.35,.78,.50),code==3.);
        let frame=select(iron,wood,code==3.);
        coat=mix(mix(ore,cool_face,upper*.54),frame,tower);
        light=vec3f(.155,.128,.085)*(edge+.32*load)*tower;
        // The ochre wheel rims and cross-braces catch light against
        // dark supports. Keep the cool reflection off low coal piles.
        let ochre=clamp(4.*(paint.r-paint.b),0.,1.);
        let return_light=mix(vec3f(.014,.022,.030),vec3f(.577,.320,.072),ochre);
        reflected=vec3f(.123,.187,.261)*skylight*(1.-tower)*smoothstep(1.,1.6,height)
            +return_light*tower*(.42+.58*key)+vec3f(.078,.044,.019)*eave;
        if code==2. {
            // Preserve the negative space through the sheaves and let
            // the winding house stand out from the low coal heaps.
            let drum=smoothstep(4.,4.7,height)*smoothstep(.14,.35,paint.b);
            // The slate pitches start above the piles and end below
            // the paired winding wheels. Keep the iron struts dark.
            let shed=smoothstep(1.38,1.91,height)*(1.-smoothstep(2.82,3.08,height));
            let slate=shed*roof*smoothstep(.025,.056,paint.b);
            let masonry=smoothstep(.04,.085,paint.r-paint.b)*(1.-tower);
            coat=mix(coat,vec3f(1.43,.91,.72),masonry);
            coat*=.66+.34*smoothstep(.03,.14,paint.r);
            reflected+=vec3f(.19,.24,.28)*drum*(.27+.73*key)
                +vec3f(.171,.222,.258)*slate*(.23+.77*rake)
                +vec3f(.094,.037,.015)*masonry*eave;
        }
    } else if code==4. {
        let ledge=smoothstep(-.13,.48,normal.y)*(.64+.36*pass_light);
        coat=mix(vec3f(.76,.65,.64),vec3f(1.41,1.10,.86),ledge);
        light=vec3f(.071,.041,.025)*load*edge;
        reflected=vec3f(.116,.073,.038)*ledge*(.21+.79*rake);
    } else if code==5. || code==8. {
        let river=code==8.;
        let quay=select(vec3f(.57,.75,.87),vec3f(.87,.78,.61),river);
        let deck=select(iron,wood,river);
        coat=mix(quay,wood,raised);
        coat=mix(coat,deck,upper);
        light=select(vec3f(.145,.154,.169),vec3f(.12,.086,.049),river)*edge
            +vec3f(.064,.051,.034)*(1.-raised)*roof;
        let rim=select(vec3f(.094,.155,.218),vec3f(.146,.093,.039),river);
        // Lift the ochre boom but leave its iron stays dark against the quay.
        let crane=smoothstep(1.6,3.1,height);
        let boom=crane*smoothstep(.10,.37,paint.r-paint.b);
        let stay=crane*(1.-smoothstep(.04,.12,paint.r));
        light*=1.-.85*stay;
        reflected=rim*skylight*(1.-stay)+vec3f(.581,.321,.064)*boom*(.58+.42*key);
    } else if code==6. {
        let bin=mix(wood,vec3f(1.24,1.22,1.06),smoothstep(.14,2.4,height));
        coat=mix(bin,cool_face,upper);
        reflected=vec3f(.273,.212,.101)*eave+vec3f(.141,.179,.219)*skylight;
    } else if code==9. {
        coat=mix(vec3f(1.14,1.16,1.08),vec3f(1.48,.83,.57),upper);
        reflected=vec3f(.132,.108,.083)*eave+vec3f(.140,.063,.029)*skylight;
    } else if code==10. {
        coat=mix(wood,vec3f(.79,.88,.91),upper);
        reflected=vec3f(.105,.072,.030)*eave+vec3f(.085,.094,.087)*skylight;
    } else {
        // The four village meshes are selected by the existing regional
        // kit. Keep the low courtyard distinct from the pitched roofs.
        var tiles=vec3f(1.24,.84,.70);
        var walls=vec3f(1.04,1.06,1.08);
        if code==11. {
            tiles=vec3f(.66,.81,1.08);
            walls=vec3f(1.20,1.09,.91);
        } else if code==12. {
            tiles=vec3f(1.41,.88,.64);
            walls=vec3f(1.19,1.18,1.04);
        } else if code==13. {
            tiles=mix(cool_face,vec3f(1.31,.83,.62),smoothstep(.018,.13,paint.r-paint.b));
        } else {
            walls=wood;
        }
        coat=mix(vec3f(.83,.84,.75),mix(walls,tiles,roof),raised);
        reflected=.083*walls*eave+.074*tiles*skylight;
    }
    let body=glaze*coat*wash*(1.+.32*pitch*upper)+reflected;
    // Compress sunlit pigment before adding the existing active-work
    // contribution. No passive finish receives a workload signal.
    let peak=max(body.r,max(body.g,body.b));
    return body/(1.+.89*max(0.,peak-.43))+light;
}
