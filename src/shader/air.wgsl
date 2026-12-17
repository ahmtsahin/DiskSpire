// Sprites: light halos, dust and smoke, rings, light curtains and neon lettering.
// Output is premultiplied, so glowing and covering sprites share one pipeline.
@group(1) @binding(5) var signTex:texture_2d<f32>;
const SOFT=0u;const PUFF=1u;const RING=2u;const BEAM=3u;const CURTAIN=4u;const SIGN=5u;const SHAFT=6u;
struct Box{@location(4) base:vec4f,@location(5) dim:vec4f,@location(6) color:vec4f,@location(7) rot:vec4f,@location(8) rest:vec4f}
struct A{
    @builtin(position) pos:vec4f,@location(0) uv:vec2f,@location(1) p:vec3f,
    @location(2) @interpolate(flat) color:vec4f,@location(3) @interpolate(flat) info:vec4f,@location(4) @interpolate(flat) rest:vec4f
}
fn sprite(i:u32,b:Box)->A{
    var corners=array<vec2f,6>(vec2f(0.,0.),vec2f(1.,0.),vec2f(1.,1.),vec2f(0.,0.),vec2f(1.,1.),vec2f(0.,1.));let k=corners[i];
    let kind=u32(b.base.w+.5);let l=(k-.5)*b.dim.xy;var p=b.base.xyz;
    let run=vec3f(cos(b.rot.y),sin(b.rot.y),0.);
    switch kind{
        case 2u,3u:{p+=run*l.x+vec3f(-run.y,run.x,0.)*l.y;}
        case 4u,5u:{p+=run*l.x+vec3f(0.,0.,k.y*b.dim.y);}
        case 6u:{p+=F.right.xyz*l.x+vec3f(0.,0.,k.y*b.dim.y);}
        default:{p+=F.right.xyz*l.x+F.up.xyz*l.y;}
    }
    var o:A;o.p=p;o.uv=k;o.color=b.color;o.info=vec4f(b.base.w,f32(u32(b.rot.w+.5)&7u),b.dim.w,b.dim.x);o.rest=b.rest;
    return o;
}
@vertex fn vs_air(@builtin(vertex_index) i:u32,b:Box)->A{var o=sprite(i,b);o.pos=F.vp*vec4f(o.p,1.);return o;}
@vertex fn vs_air_mirror(@builtin(vertex_index) i:u32,b:Box)->A{var o=sprite(i,b);o.pos=F.vp*vec4f(o.p.xy,-o.p.z,1.);return o;}
fn paint(i:A,room:f32)->vec4f{
    let kind=u32(i.info.x+.5);let style=u32(i.info.y+.5);let t=F.eye.w;
    let d=i.uv*2.-1.;let r=dot(d,d);
    var k=F.lamp.w;
    if style==1u{k=.1+pow(.5+.5*sin(t*2.6+i.p.x),8.);}
    if style==2u{k=F.back.w;}
    if style==3u{k=1.;}
    let c=i.color.rgb*i.color.a*k;
    let dist=distance(i.p,F.eye.xyz);let clear=exp(-max(0.,dist-F.right.w)*F.hor.w*.006);
    switch kind{
        case 0u:{
            let f=sat(1.-r);let g=f*f*(.25+.75*f*f);
            return vec4f(c*g*room*clear,0.);
        }
        case 1u:{
            if r>=1.{return vec4f(0.);}
            // Eroded, lit puffs read as volume instead of flat discs.
            let s=i.info.z*.0137;let a=i.rest.w;
            let n1=noise(i.uv*.23+vec2f(s,s*1.7)+vec2f(a*.012,-a*.022),0.);let n2=noise(i.uv*.61+vec2f(s*2.3,-s)-vec2f(0.,a*.03),0.);
            let body=sat((1.-r)*1.5+(n1.r-.5)*1.5+(n2.b-.5)*.9-.22);
            let z=sqrt(1.-r);let n=normalize(F.right.xyz*(d.x+(n1.r-.5)*1.3)+F.up.xyz*(d.y+(n1.g-.5)*1.3)+F.back.xyz*z);
            let sun=sat(dot(n,F.sun.xyz)*.6+.4);
            let light=F.sunc.rgb*sun*.75+ambient(n)*1.3+lamps(i.p,n)*.35+events(i.p,n)*.75;
            let o=sat(body*i.color.a*1.25)*room*clear;
            return vec4f(i.color.rgb*light*(.75+.5*n2.r)*o,o);
        }
        case 2u:{
            let q=sqrt(r);let f=exp(-squared((q-.86)*11.))+.30*smoothstep(.2,.86,q)*step(q,.86);
            return vec4f(c*f*smoothstep(1.,.93,q)*(.7+.6*noise(i.p.xy*.11,0.).r),0.);
        }
        case 3u:{
            let x=sat(i.uv.x);let y=abs(d.y);let wide=mix(.28,1.,x);
            return vec4f(c*smoothstep(0.,.12,x)*pow(1.-x,1.4)*smoothstep(wide,wide*.25,y)*clear,0.);
        }
        case 4u:{
            let h=sat(1.-i.uv.y);let w=.72+.28*sin(i.uv.x*46.+i.info.z*2.+t*1.3)*sin(i.uv.x*19.-t*.9);
            return vec4f(c*(pow(h,2.6)*w+pow(h,22.)*1.4),0.);
        }
        case 5u:{
            let uv=i.rest.xy+vec2f(i.uv.x,1.-i.uv.y)*i.rest.zw;let s=textureSampleLevel(signTex,edge,uv,0.).r;
            let w=max(fwidth(s)*.7,.01);let body=smoothstep(.5-w,.5+w,s);let halo=smoothstep(.06,.5,s);
            // Neon tubes after dark, white enamel letters with a dark edge by day.
            let on=smoothstep(.3,.9,F.lamp.w);
            let tube=mix(i.color.rgb,vec3f(1.),.30*body)*1.9;let enamel=(F.amb.rgb+F.sunc.rgb*.22)*mix(vec3f(.92),i.color.rgb,.12);
            let rim=smoothstep(.16,.46,s)*(1.-on)*.82;
            return vec4f((mix(enamel,tube,on)*body+i.color.rgb*halo*halo*.34*on)*i.color.a*clear,max(body*.96,rim)*i.color.a);
        }
        default:{
            let x=1.-abs(d.x);let h=sat(1.-i.uv.y);
            return vec4f(c*x*x*pow(h,1.5)*(.82+.18*noise(vec2f(i.uv.x*.3,i.uv.y*.5-t*.12),0.).r*2.),0.);
        }
    }
}
@fragment fn fs_air(i:A)->@location(0) vec4f{
    // Fade where a sprite touches geometry, and hide what is behind it.
    let z=lineardepth(read_depth(vec2i(i.pos.xy)));let own=dot(F.eye.xyz-i.p,F.back.xyz);
    let kind=i.info.x;let soft=select(select(.12,.75,kind>.5&&kind<1.5),.05,kind>1.5);
    let room=smoothstep(-.02,soft,z-own+select(.0,.10,kind>1.5));
    if room<=0.{discard;}
    return paint(i,room);
}
@fragment fn fs_air_mirror(i:A)->@location(0) vec4f{let k=u32(i.info.x+.5);if k==RING||k==BEAM{discard;}return paint(i,1.);}
