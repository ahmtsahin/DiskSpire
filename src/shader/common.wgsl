// Shared uniforms, noise, light sources and atmosphere. Prepended to every scene shader.
struct Frame{
    vp:mat4x4f,sunvp:mat4x4f,
    eye:vec4f,right:vec4f,up:vec4f,back:vec4f,lens:vec4f,res:vec4f,
    sun:vec4f,sunc:vec4f,zen:vec4f,hor:vec4f,amb:vec4f,bnc:vec4f,lamp:vec4f,
    land:vec4f,fire:vec4f,firec:vec4f,spot:vec4f,spotc:vec4f,look:vec4f,post:vec4f
}
// .w components: eye time, right focus distance, up stars, back street lamps, sun shadow texel,
// sunc wetness, hor haze, amb lit windows, bnc exposure, lamp neon, land outer road line.
@group(0) @binding(0) var<uniform> F:Frame;
@group(0) @binding(1) var noiseTex:texture_2d<f32>;
@group(0) @binding(2) var wrap:sampler;
@group(0) @binding(3) var edge:sampler;
const FLOOR=.58;
fn sat(x:f32)->f32{return clamp(x,0.,1.);}
fn pcg3(p:vec3u)->vec3f{
    var v=p*1664525u+1013904223u;
    v.x+=v.y*v.z;v.y+=v.z*v.x;v.z+=v.x*v.y;
    v=v^(v>>vec3u(16u));
    v.x+=v.y*v.z;v.y+=v.z*v.x;v.z+=v.x*v.y;
    return vec3f(v)*(1./4294967295.);
}
fn cell3(c:vec2f,s:u32)->vec3f{return pcg3(vec3u(bitcast<u32>(i32(c.x)+8192),bitcast<u32>(i32(c.y)+8192),s));}
fn noise(p:vec2f,level:f32)->vec4f{return textureSampleLevel(noiseTex,wrap,p,level);}
fn dither(p:vec2f)->f32{return fract(52.9829189*fract(dot(p,vec2f(.06711056,.00583715))));}
// Direction through a pixel, one unit long along the view axis.
fn viewray(px:vec2f)->vec3f{
    let n=vec2f(px.x*F.res.z*2.-1.,1.-px.y*F.res.w*2.);
    return F.right.xyz*((n.x-F.lens.z)/F.lens.x)+F.up.xyz*((n.y-F.lens.w)/F.lens.y)-F.back.xyz;
}
fn lineardepth(z:f32)->f32{return F.post.y/max(1.-z/F.post.x,1e-6);}
// Signed distance to the shore, negative on land.
fn coast(p:vec2f)->f32{
    let q=abs(p)-F.land.xy+F.land.z;
    return length(max(q,vec2f(0.)))+min(max(q.x,q.y),0.)-F.land.z;
}
// Street lamps stand on a fixed lattice, so the closest ones are found without a list.
fn lamps(p:vec3f,n:vec3f)->vec3f{
    if F.back.w<.01{return vec3f(0.);}
    let h=1.02-p.z;
    let a=vec3f(3.-fract(p.x/6.)*6.,6.-fract((p.y+.45)/12.)*12.,h);
    let b=vec3f(6.-fract((p.x+.45)/12.)*12.,3.-fract(p.y/6.)*6.,h);
    let i=dot(a,a);let j=dot(b,b);
    let e=sat(dot(n,a)/sqrt(i)+.05)/(.42+i*.46)+sat(dot(n,b)/sqrt(j)+.05)/(.42+j*.46);
    return F.lamp.rgb*e*smoothstep(3.6,1.,max(abs(p.x),abs(p.y))-F.land.w);
}
fn beacon(l:vec3f,c:vec3f,r:f32,n:vec3f,soft:f32)->vec3f{
    let d=dot(l,l);let k=sat(1.-d/(r*r));
    return c*k*k*max(dot(n,l)/sqrt(d)*.65+.35,0.)/(1.+d*soft);
}
fn events(p:vec3f,n:vec3f)->vec3f{
    return beacon(F.fire.xyz-p,F.firec.rgb,F.fire.w,n,.045)+beacon(F.spot.xyz-p,F.spotc.rgb,F.spot.w,n,.30);
}
fn ambient(n:vec3f)->vec3f{return mix(F.bnc.rgb,F.amb.rgb,n.z*.5+.5);}
// The disc hangs lower than the light that casts the shadows, so it shows above the hills.
fn disc()->vec3f{return normalize(vec3f(F.sun.xy,F.sun.z*mix(.46,1.,smoothstep(.5,.75,F.sun.z))));}
fn sky(d:vec3f,fine:bool)->vec3f{
    let h=max(d.z,0.);
    var c=mix(F.hor.rgb,F.zen.rgb,1.-exp(-h*4.2));
    let s=max(dot(d,disc()),0.);
    // The low sun tints a wide band of the horizon.
    let low=1.-smoothstep(.15,.6,F.sun.z);
    c+=F.sunc.rgb*(.035*pow(s,6.)+.16*pow(s,60.)+low*.11*pow(s*.5+.5,12.)*exp(-h*7.));
    let uv=d.xy/(h+.14);
    let t=F.eye.w*.0016;
    let a=noise(uv*.052+vec2f(t,t*.4),1.).r;let b=noise(uv*.17-vec2f(t*1.6,0.),1.).g;
    let cloud=smoothstep(.50,.78,a*.72+b*.34)*smoothstep(.02,.16,h);
    let shine=F.hor.rgb*.75+F.sunc.rgb*(.10+.30*pow(s,3.))+F.amb.rgb*.5;
    c=mix(c,shine,cloud*.62);
    if fine{
        let face=smoothstep(.99962,.99974,s);
        c+=F.sunc.rgb*(face*mix(6.,14.,smoothstep(.15,.5,F.sun.z))+pow(s,900.)*.9)*(1.-cloud*.7);
        if F.up.w>.02{
            let g=d.xy/(1.+h)*210.;let id=floor(g);let r=cell3(id,7u);
            let q=length(fract(g)-.5-(r.xy-.5)*.6);
            c+=vec3f(.75,.85,1.)*smoothstep(.16,.0,q)*step(.93,r.z)*F.up.w*(1.-cloud)*(.6+.4*sin(F.eye.w*2.+r.x*40.))*smoothstep(.02,.2,h);
        }
        // Two hill lines close the horizon.
        let az=atan2(d.y,d.x);
        for(var k=0;k<2;k++){
            let f=f32(k);let m=noise(vec2f(az*(.32+f*.22)+f*.37,.21+f*.4),1.).r*.15+noise(vec2f(az*1.9+f,.7),1.).g*.028-.052-f*.012;
            let far=mix(F.hor.rgb,F.zen.rgb+F.amb.rgb*.12,.46+f*.26);
            c=mix(c,far,smoothstep(-.0022,.0022,m-d.z));
            // Villages along the opposite shore.
            let g=vec2f(az*430.+f*.5,d.z*560.);let w=cell3(floor(g),31u+u32(k));
            let lamp=smoothstep(.10+.16*w.z,.02,length((fract(g)-.5-(w.yz-.5)*.66)*vec2f(1.,.85)));let town=smoothstep(.46,.66,noise(vec2f(az*.9+f*.5,.33),1.).r);
            c+=mix(vec3f(1.,.55,.20),vec3f(1.,.85,.60),w.y)*lamp*step(1.-(.010+.30*town)*exp(-d.z*95.),w.x)*F.back.w*(.35+1.6*w.z*w.z)*smoothstep(.0,.004,m-d.z);
        }
    }
    return c;
}
fn haze(c:vec3f,p:vec3f,v:vec3f,dist:f32)->vec3f{
    let d=max(0.,dist-F.right.w*.95);
    let k=(1.-exp(-d*F.hor.w*.0056))*mix(1.,.62,sat(p.z/18.));
    let s=max(dot(v,disc()),0.);let low=1.-smoothstep(.15,.6,F.sun.z);
    return mix(c,F.hor.rgb*.92+F.sunc.rgb*(.05*pow(s,7.)+low*.09*pow(s*.5+.5,12.)),k);
}
// Filmic curve fitted by Stephen Hill.
fn filmic(c:vec3f)->vec3f{
    let v=mat3x3f(.59719,.07600,.02840,.35458,.90834,.13383,.04823,.01566,.83777)*c;
    let a=v*(v+.0245786)-.000090537;let b=v*(.983729*v+.4329510)+.238081;
    return clamp(mat3x3f(1.60475,-.10208,-.00327,-.53108,1.10813,-.07276,-.07367,-.00605,1.07602)*(a/b),vec3f(0.),vec3f(1.));
}
fn encode(c:vec3f)->vec3f{return select(1.055*pow(max(c,vec3f(0.)),vec3f(1./2.4))-.055,c*12.92,c<=vec3f(.0031308));}
// WGSL pow is undefined for negative bases, even with an exponent of 2.
fn squared(x:f32)->f32{return x*x;}
