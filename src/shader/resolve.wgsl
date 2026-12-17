// Weighting by brightness keeps lit edges smooth after tone mapping.
@group(1) @binding(3) var msTex:texture_multisampled_2d<f32>;
@fragment fn fs_resolve(@builtin(position) pos:vec4f)->@location(0) vec4f{
    var s=vec3f(0.);var k=0.;
    for(var i=0;i<4;i++){let c=textureLoad(msTex,vec2i(pos.xy),i).rgb;let w=1./(1.+max(c.r,max(c.g,c.b)));s+=c*w;k+=w;}
    return vec4f(s/k,1.);
}
