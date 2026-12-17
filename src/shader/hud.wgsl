// HUD: glyphs, rounded shapes and frosted panels over the finished frame.
struct Hud{size:vec4f}
@group(1) @binding(0) var<uniform> hud:Hud;
@group(1) @binding(1) var glyph:texture_2d<f32>;
@group(1) @binding(2) var frost:texture_2d<f32>;
struct V{
    @builtin(position) pos:vec4f,@location(0) uv:vec2f,@location(1) color:vec4f,
    @location(2) @interpolate(flat) kind:f32,@location(3) @interpolate(flat) ext:vec4f
}
@vertex fn vs_hud(@location(0) p:vec2f,@location(1) uv:vec2f,@location(2) c:vec4f,@location(3) k:f32,@location(4) e:vec4f)->V{
    return V(vec4f(p.x*2./hud.size.x-1.,1.-p.y*2./hud.size.y,0.,1.),uv,c,k,e);
}
fn box(p:vec2f,b:vec2f,r:f32)->f32{let q=abs(p)-b+r;return length(max(q,vec2f(0.)))+min(max(q.x,q.y),0.)-r;}
@fragment fn fs_hud(i:V)->@location(0) vec4f{
    let k=i.kind;
    if k<.5{return i.color;}
    if k<1.5{return vec4f(i.color.rgb,i.color.a*i.uv.y);}
    if k<2.5{return vec4f(i.color.rgb,i.color.a*textureSampleLevel(glyph,edge,i.uv,0.).r);}
    if k<3.5{let u=i.uv*2.-1.;let d=sat(1.-dot(u,u));return vec4f(i.color.rgb,i.color.a*d*d);}
    if k>8.5{
        let step_uv=vec2f(0.,i.ext.x);
        return vec4f(textureSampleLevel(glyph,edge,i.uv,0.).r,
                     textureSampleLevel(glyph,edge,i.uv+step_uv,0.).r,
                     textureSampleLevel(glyph,edge,i.uv+step_uv*2.,0.).r,i.color.a);
    }
    // Corner shade: falls off smoothly in both directions.
    if k>7.5{let u=smoothstep(vec2f(0.),vec2f(1.),i.uv);return vec4f(i.color.rgb,i.color.a*u.x*u.y);}
    let d=box(i.uv,i.ext.xy,i.ext.z);let w=max(fwidth(i.uv.x),fwidth(i.uv.y));
    var a=sat(.5-d/w);
    if k>5.5&&k<6.5{a=sat(.5-d/w)*sat(.5+(d+i.ext.w)/w);}
    if k>6.5{
        let s=i.pos.xy*hud.size.zw;let t=1.5/vec2f(textureDimensions(frost));
        var c=vec3f(0.);
        for(var y=-1;y<=1;y++){for(var x=-1;x<=1;x++){c+=textureSampleLevel(frost,edge,s+vec2f(f32(x),f32(y))*t,0.).rgb;}}
        let back=encode(filmic(c/9.*F.bnc.w*1.12));
        // A faint light edge at the top gives the glass some thickness.
        let shine=.035*smoothstep(3.,0.,i.uv.y+i.ext.y);
        return vec4f(mix(back,i.color.rgb,i.color.a)+shine,a*i.ext.w);
    }
    return vec4f(i.color.rgb,i.color.a*a);
}
