struct Output {
    @builtin(position) position: vec4f,
    @location(0) normal: vec3f,
    @location(1) color: vec4f,
    @location(2) @interpolate(flat) lod_range:vec2f,
    @location(3) model_height: f32,
    @location(4) @interpolate(flat) waterline: f32,
    @location(5) local_metres: vec3f,
    @location(6) @interpolate(flat) city_material: vec2f,
};

@group(0) @binding(0) var materials: texture_2d_array<f32>;
@group(0) @binding(1) var material_sampler: sampler;

struct CityBatch {
    clip_from_page: mat4x4f,
    fit: mat4x4f,
    inverse_size_and_opacity: vec4f,
    material: vec4f,
};
@group(1) @binding(0) var<uniform> city_batch: CityBatch;
@group(1) @binding(1) var<storage,read> model_words: array<f32>;

fn read_xyz(i:u32) -> vec3f {
    return vec3f(model_words[i],model_words[i+1u],model_words[i+2u]);
}

@vertex fn packed_vertex(
    @location(0) words:vec2u,
    @location(3) column_x: vec4f,
    @location(4) column_y: vec4f,
    @location(5) column_z: vec4f,
    @location(6) origin: vec4f,
    @location(7) style:vec4f,
    @location(8) scale_and_mpp:vec4f,
) -> Output {
    let color=vec4f(read_xyz(words.y+3u),model_words[words.y+6u]);
    return project_model(read_xyz(words.x),read_xyz(words.y),color,
        mat4x4f(column_x,column_y,column_z,origin),style,scale_and_mpp);
}

@vertex fn model_vertex(
    @location(0) position: vec3f,
    @location(1) normal: vec3f,
    @location(2) color: vec4f,
    @location(3) column_x: vec4f,
    @location(4) column_y: vec4f,
    @location(5) column_z: vec4f,
    @location(6) origin: vec4f,
    @location(7) style:vec4f,
    @location(8) scale_and_mpp:vec4f,
) -> Output {
    return project_model(position,normal,color,mat4x4f(column_x,column_y,column_z,origin),style,scale_and_mpp);
}

fn project_model(position:vec3f,normal:vec3f,color:vec4f,clip_from_model:mat4x4f,
                 style:vec4f,scale_and_mpp:vec4f) -> Output {
    let foot=clip_from_model*vec4f(position.x,0.,position.z,1.);
    return Output(clip_from_model * vec4f(position, 1.)+vec4f(floor_offset(foot.xy),0.), normal, color, style.xy, position.y, style.z,
                  position*scale_and_mpp.xyz, vec2f(style.w,scale_and_mpp.w));
}

@vertex fn city_vertex(
    @location(0) position: vec3f,
    @location(1) normal: vec3f,
    @location(2) color: vec4f,
    @location(3) horizontal_axes: vec4f,
    @location(4) origin: vec3f,
    @location(5) dimensions: vec3f,
) -> Output {
    let inverse=city_batch.inverse_size_and_opacity;
    let local=position*inverse.xyz+city_batch.fit[3].xyz;
    let horizontal=horizontal_axes.xy*local.x+horizontal_axes.zw*local.z+origin.xz;
    var fitted=vec3f(horizontal.x,dimensions.y*local.y+origin.y,horizontal.y);
    var shading_normal=normal;
    if city_batch.material.x<=0.5 {
        if origin.y>0. {
            let scaled=normal/(dimensions*dimensions);
            let xz=horizontal_axes.xy*scaled.x+horizontal_axes.zw*scaled.z;
            shading_normal=normalize(vec3f(xz.x,dimensions.y*scaled.y,xz.y));
        }
        if position.y<0. {fitted.y=0.;}
    }
    let foot=city_batch.clip_from_page*vec4f(fitted.x,0.,fitted.z,1.);
    return Output(city_batch.clip_from_page*vec4f(fitted,1.)+vec4f(floor_offset(foot.xy),0.),shading_normal,color,vec2f(0.,inverse.w),position.y,0.,
                  position*dimensions*inverse.xyz,city_batch.material.xy);
}

fn model_visible(input: Output) -> bool {
    if input.waterline > 0.5 && input.model_height < 0.0 { return false; }
    if input.lod_range.x>0. || input.lod_range.y<1. {
        // Complementary coverage lets both opaque LODs share the depth buffer.
        let p=vec2u(input.position.xy)%4u;
        let bayer=array<u32,16>(0u,8u,2u,10u,12u,4u,14u,6u,3u,11u,1u,9u,15u,7u,13u,5u);
        let rank=(f32(bayer[p.y*4u+p.x])+.5)/16.;
        return rank>=input.lod_range.x && rank<input.lod_range.y;
    }
    return true;
}

@fragment fn model_fragment(input: Output) -> @location(0) vec4f {
    let metre_dx=dpdx(input.local_metres);
    let metre_dy=dpdy(input.local_metres);
    if !model_visible(input) { discard; }
    return shade_model(input, metre_dx, metre_dy);
}

@fragment fn city_overview_fragment(input: Output) -> @location(0) vec4f {
    let metre_dx=dpdx(input.local_metres);
    let metre_dy=dpdy(input.local_metres);
    let coverage=mix(1.,input.color.a,smoothstep(5.,20.,input.city_material.y));
    if coverage<=.001 || !model_visible(input) { discard; }
    return vec4f(shade_model(input,metre_dx,metre_dy).rgb,coverage);
}

@fragment fn opaque_city_fragment(input: Output) -> @location(0) vec4f {
    return shade_model(input, dpdx(input.local_metres), dpdy(input.local_metres));
}

fn shade_model(input: Output, metre_dx: vec3f, metre_dy: vec3f) -> vec4f {
    let sun = normalize(vec3f(-0.38, 0.84, 0.39));
    let light = 0.46 + 0.54 * max(0., dot(normalize(input.normal), sun));
    var linear = clamp(input.color.rgb * light, vec3f(0.), vec3f(1.));
    if input.city_material.x<0. {
        // AUTHORED_LANDMARK in render.rs. Collect warm light on the
        // raised facets while keeping the original vertex pigments.
        let side=smoothstep(.46,.99,light);
        let roof=smoothstep(.28,.90,input.normal.y);
        let lit_face=mix(vec3f(.64,.77,1.03),vec3f(1.14,1.058,.906),side);
        let return_light=vec3f(.036,.027,.013)*side*side*(1.-.54*roof);
        let coat=linear*lit_face+return_light;
        let peak=max(coat.r,max(coat.g,coat.b));
        let excess=max(0.,peak-.46);
        linear=coat*(1.-excess*excess/((.36+excess)*max(.46,peak)));
    } else if input.city_material.x>0.5 {
        let axis=abs(input.normal);
        let roof=axis.y>.37;
        let side=axis.x>axis.z;
        let wall=vec2f(select(input.local_metres.x,input.local_metres.z,side),input.local_metres.y);
        let wall_dx=vec2f(select(metre_dx.x,metre_dx.z,side),metre_dx.y);
        let wall_dy=vec2f(select(metre_dy.x,metre_dy.z,side),metre_dy.y);
        let span=select(5.,9.,roof);
        let uv=select(wall,input.local_metres.xz,roof)/span;
        let dx=select(wall_dx,metre_dx.xz,roof)/span;
        let dy=select(wall_dy,metre_dy.xz,roof)/span;
        let layer=select(11,10,roof);
        let art=textureSampleGrad(materials,material_sampler,uv,layer,dx,dy).rgb;
        let average=textureLoad(materials,vec2i(0),layer,i32(textureNumLevels(materials))-1).rgb;
        let luma=vec3f(.24,.65,.11);
        let grain=dot(art-average,luma)/max(.18,dot(average,luma));
        let paris=input.city_material.x>1.5;
        // Projected walls below a few pixels contribute to the block tone
        // instead of flashing as bright fragments at the footprint handoff.
        let middle=smoothstep(3.75,11.,input.city_material.y);
        let facade=mix(city_wall(paris),city_roof(paris)*1.16,middle);
        let palette=select(facade,city_roof(paris),roof);
        let pigment=clamp(dot(input.color.rgb,luma)-select(.35,.25,roof),-.19,.20);
        let slate=select(vec3f(.038,.023,.0),vec3f(.008,.009,.017),paris);
        let finish=palette*(1.+grain*mix(.72,.22,middle))+pigment*.19+slate*pigment;
        let facing=smoothstep(.48,.98,light);
        let plane=mix(vec3f(.81,.87,.96),vec3f(1.,.976,.91),facing);
        let wash=select(vec3f(1.),plane,roof);
        linear=pow(clamp(finish*wash,vec3f(.02),vec3f(1.)),vec3f(2.2))*mix(.91,1.08,light);
    }
    let srgb = select(linear * 12.92, 1.055 * pow(linear, vec3f(1. / 2.4)) - 0.055, linear > vec3f(0.0031308));
    return vec4f(srgb, input.color.a);
}
