// Local y is in the asset's original metres. Preserve authored differences
// between masonry, timber, iron, cargo and the wet stone of the quay.
fn facility_surface(code:f32, load:f32, paint:vec3f, normal:vec3f, height:f32, sun:f32) -> vec3f {
    let roof=smoothstep(.26,.86,normal.y);
    let raised=smoothstep(-.06,.55,height);
    let key=smoothstep(-.18,.84,sun);
    let edge=smoothstep(.52,.97,sun)*raised;
    let pigment=mix(vec3f(.62,.73,.84),vec3f(1.31,1.19,.99),key);
    let glaze=paint*pigment*mix(.69,1.,raised);
    var light=vec3f(0.);
    var coat=vec3f(1.);
    if code==1. {
        // Hot masonry at the foot of a working steel shop. The grade
        // comes from settled shifts, never from district registration.
        let shop=raised*(1.-smoothstep(1.,2.6,height))*(1.-roof);
        let stack=smoothstep(2.6,5.2,height)*(1.-roof);
        light=vec3f(1.25,.245,.032)*load*(shop+.13*edge)+vec3f(.164,.166,.168)*roof*edge;
        coat=mix(vec3f(1.73,.87,.57),vec3f(.76,1.10,1.42),roof);
        coat=mix(coat,vec3f(1.78,.64,.39),stack);
    } else if code==2. || code==3. {
        let tower=smoothstep(1.2,4.5,height);
        let ore=select(vec3f(.71,.85,.98),vec3f(1.35,.78,.50),code==3.);
        coat=mix(ore,vec3f(1.28,1.12,.88),tower);
        light=vec3f(.155,.128,.085)*(edge+.32*load)*tower;
    } else if code==4. {
        coat=mix(vec3f(.91,.74,.67),vec3f(1.28,1.07,.91),roof);
        light=vec3f(.071,.041,.025)*load*edge;
    } else if code==5. {
        let quay=mix(vec3f(.61,.76,.84),vec3f(1.44,1.07,.68),raised);
        coat=mix(quay,vec3f(.77,.99,1.31),raised*roof);
        light=vec3f(.188,.174,.151)*edge+vec3f(.060,.044,.029)*(1.-raised)*roof;
    } else if code==6. {
        coat=mix(vec3f(1.16,1.12,.86),vec3f(1.15,.89,.74),roof);
    } else {
        coat=mix(vec3f(1.37,.88,.66),vec3f(.70,1.05,1.31),roof);
        light=vec3f(.111,.114,.122)*edge;
    }
    return glaze*coat+light;
}
