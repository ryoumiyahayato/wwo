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
        light=vec3f(.92,.189,.025)*load*shop+vec3f(.125,.139,.144)*roof*edge;
        coat=mix(vec3f(1.47,.83,.61),vec3f(.87,1.13,1.41),roof);
        coat=mix(coat,vec3f(1.62,.68,.46),stack);
    } else if code==2. || code==3. {
        let tower=smoothstep(1.2,4.5,height);
        let ore=select(vec3f(.71,.85,.98),vec3f(1.35,.78,.50),code==3.);
        coat=mix(ore,vec3f(1.28,1.12,.88),tower);
        light=vec3f(.155,.128,.085)*(edge+.32*load)*tower;
    } else if code==4. {
        coat=mix(vec3f(.91,.74,.67),vec3f(1.28,1.07,.91),roof);
        light=vec3f(.071,.041,.025)*load*edge;
    } else if code==5. {
        coat=mix(vec3f(.67,.85,.97),vec3f(1.09,1.02,.93),raised);
        light=vec3f(.100,.128,.151)*edge;
    } else if code==6. {
        coat=mix(vec3f(1.16,1.12,.86),vec3f(1.15,.89,.74),roof);
    } else {
        coat=mix(vec3f(1.12,.94,.80),vec3f(.86,1.01,1.14),roof);
        light=vec3f(.043,.047,.052)*edge;
    }
    return glaze*coat+light;
}
