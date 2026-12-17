// Full-screen passes: ambient occlusion, resolve, bloom and the final grade.
@group(1) @binding(0) var srcTex:texture_2d<f32>;
@group(1) @binding(1) var auxTex:texture_2d<f32>;
@vertex fn vs_full(@builtin(vertex_index) i:u32)->@builtin(position) vec4f{
    return vec4f(f32((i<<1u)&2u)*2.-1.,f32(i&2u)*2.-1.,0.,1.);
}
fn spot(px:vec2f,z:f32)->vec3f{return F.eye.xyz+viewray(px)*lineardepth(z);}
// Half resolution obscurance with a 4 x 4 rotation pattern that the blur removes exactly.
@fragment fn fs_ao(@builtin(position) pos:vec4f)->@location(0) vec4f{
    let size=vec2i(textureDimensions(depthTex));let c=vec2i(pos.xy)*2;
    let z=read_depth(c);if z>=1.{return vec4f(1.);}
    let p=spot(vec2f(c)+.5,z);let n=normalize(textureLoad(srcTex,c,0).rgb*2.-1.);
    let reach=lineardepth(z);let scale=F.lens.x*F.res.x*.5/reach;
    let cell=vec2u(pos.xy)&vec2u(3u);let turn=f32(((cell.y*4u+cell.x)*7u)&15u)/16.;
    var sum=0.;let rad=2.1;
    for(var i=0;i<12;i++){
        let f=(f32(i)+.5+turn*.5)/12.5;let a=(f32(i)*.38197+turn)*6.28318;
        let o=vec2f(cos(a),sin(a))*sqrt(f)*rad*scale;
        let q=clamp(vec2i(vec2f(c)+.5+o),vec2i(0),size-1);
        let w=spot(vec2f(q)+.5,read_depth(q))-p;let d=dot(w,w);
        sum+=max(dot(w,n)-.02-reach*.0002,0.)/(d+.06)*pow(sat(1.-d/(rad*rad*1.6)),2.)*sqrt(d+.06);
    }
    return vec4f(pow(sat(1.-sum*2.15/12.),1.35));
}
@fragment fn fs_ao_blur(@builtin(position) pos:vec4f)->@location(0) vec4f{
    let c=vec2i(pos.xy);let size=vec2i(textureDimensions(srcTex));let z=lineardepth(read_depth(c*2));
    var s=0.;var k=0.;
    for(var y=-2;y<2;y++){for(var x=-2;x<2;x++){
        let q=clamp(c+vec2i(x,y),vec2i(0),size-1);let d=abs(lineardepth(read_depth(q*2))-z);
        let w=max(0.,1.-d*.9)+.0001;s+=textureLoad(srcTex,q,0).r*w;k+=w;
    }}
    return vec4f(s/k);
}
// Rough wet ground smears reflections towards the viewer.
@fragment fn fs_streak(@builtin(position) pos:vec4f)->@location(0) vec4f{
    let t=1./vec2f(textureDimensions(srcTex));let uv=pos.xy*t;var s=vec3f(0.);var k=0.;
    for(var i=-8;i<=8;i++){
        let f=f32(i);let w=exp(-f*f*.032);let o=vec2f(sin(f*2.4)*1.1,f*2.6)*t;
        s+=min(textureSampleLevel(srcTex,edge,uv+o,0.).rgb,vec3f(8.))*w;k+=w;
    }
    return vec4f(s/k,1.);
}
fn at(uv:vec2f)->vec3f{return textureSampleLevel(srcTex,edge,uv,0.).rgb;}
fn tame(c:vec3f)->vec4f{let w=1./(1.+max(c.r,max(c.g,c.b)));return vec4f(c*w,w);}
fn down(pos:vec2f,first:bool)->vec3f{
    let t=1./vec2f(textureDimensions(srcTex));let uv=pos*2.*t;
    let a=at(uv+t*vec2f(-2.,-2.));let b=at(uv+t*vec2f(0.,-2.));let c=at(uv+t*vec2f(2.,-2.));
    let d=at(uv+t*vec2f(-2.,0.));let e=at(uv);let f=at(uv+t*vec2f(2.,0.));
    let g=at(uv+t*vec2f(-2.,2.));let h=at(uv+t*vec2f(0.,2.));let i=at(uv+t*vec2f(2.,2.));
    let j=at(uv+t*vec2f(-1.,-1.));let k=at(uv+t*vec2f(1.,-1.));let l=at(uv+t*vec2f(-1.,1.));let m=at(uv+t*vec2f(1.,1.));
    if first{
        var s=tame((j+k+l+m)*.25)*.5+tame((a+b+d+e)*.25)*.125+tame((b+c+e+f)*.25)*.125+tame((d+e+g+h)*.25)*.125+tame((e+f+h+i)*.25)*.125;
        return s.rgb/s.w;
    }
    return e*.125+(a+c+g+i)*.03125+(b+d+f+h)*.0625+(j+k+l+m)*.125;
}
@fragment fn fs_down_first(@builtin(position) p:vec4f)->@location(0) vec4f{return vec4f(down(p.xy,true),1.);}
@fragment fn fs_down(@builtin(position) p:vec4f)->@location(0) vec4f{return vec4f(down(p.xy,false),1.);}
fn tent(uv:vec2f)->vec3f{
    let t=1./vec2f(textureDimensions(srcTex));
    return (at(uv)*4.+(at(uv+vec2f(t.x,0.))+at(uv-vec2f(t.x,0.))+at(uv+vec2f(0.,t.y))+at(uv-vec2f(0.,t.y)))*2.
        +at(uv+t)+at(uv-t)+at(uv+vec2f(t.x,-t.y))+at(uv+vec2f(-t.x,t.y)))/16.;
}
// Alpha blends the wider level into the sharper one that is already in the target.
@fragment fn fs_up(@builtin(position) p:vec4f)->@location(0) vec4f{
    return vec4f(tent(p.xy*.5/vec2f(textureDimensions(srcTex))),.62);
}
@fragment fn fs_final(@builtin(position) pos:vec4f)->@location(0) vec4f{
    let out=F.look;let uv=pos.xy/vec2f(F.post.z,F.post.w);
    let aspect=vec2f(F.res.x*F.res.w,1.);
    var c=at(uv);
    let off=abs(uv.y-out.w);let blur=out.z*smoothstep(.20,.62,off);
    if blur>.05{
        var s=c;var k=1.;
        for(var i=0;i<14;i++){
            let a=f32(i)*2.39996+dither(pos.xy)*1.2;let r=sqrt((f32(i)+.6)/14.);
            let w=1.;s+=min(at(uv+vec2f(cos(a),sin(a))*r*blur*.0075/aspect),vec3f(30.))*w;k+=w;
        }
        c=s/k;
    }
    let b=textureSampleLevel(auxTex,edge,uv,0.).rgb;
    let noon=smoothstep(.03,.44,F.hor.z)*(1.-smoothstep(.15,.55,F.back.w));
    c=mix(c,b,mix(.16,.095,noon))+b*mix(.05,.022,noon);
    let d=(uv-vec2f(.5,.48))*vec2f(1.05,.95);c*=1.-.62*smoothstep(.10,.62,dot(d,d)*1.25);
    c=filmic(c*F.bnc.w*1.12);
    c=max(vec3f(0.),(c-vec3f(.20))*(1.+.06*noon)+vec3f(.20));
    // Cool shadows, warm highlights, slightly richer colour.
    let l=dot(c,vec3f(.2126,.7152,.0722));
    c=mix(vec3f(l),c,1.14);c+=(vec3f(-.006,.002,.014)*(1.-l)+vec3f(.012,.004,-.012)*l)*smoothstep(0.,.1,l);
    return vec4f(encode(clamp(c,vec3f(0.),vec3f(1.)))+(dither(pos.xy+37.)-.5)/255.,1.);
}
