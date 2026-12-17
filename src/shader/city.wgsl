// Buildings, vegetation, vehicles and fragments. One surface function covers every material.
@group(1) @binding(0) var sunTex:texture_depth_2d;
@group(1) @binding(1) var sunCmp:sampler_comparison;
@group(1) @binding(2) var aoTex:texture_2d<f32>;
@group(1) @binding(3) var mirrorTex:texture_2d<f32>;
@group(1) @binding(6) var streakTex:texture_2d<f32>;
const SHADOW=3072.;
const MATTE=0u;const GLASS=1u;const HOME=2u;const BRICK=3u;const DATA=4u;const OLD=5u;const DECOR=6u;
const ROOF=7u;const CROWN=8u;const METAL=9u;const PLAZA=10u;const GRASS=11u;const LEAF=12u;const STACK=13u;
const SOLAR=14u;const POOL=15u;const NEON=16u;const GLOW=17u;const CAR=18u;
struct Mesh{@location(0) pos:vec3f,@location(1) uv:vec2f,@location(2) normal:vec3f,@location(3) face:f32}
struct Box{@location(4) base:vec4f,@location(5) dim:vec4f,@location(6) color:vec4f,@location(7) rot:vec4f,@location(8) rest:vec4f}
struct V{
    @builtin(position) pos:vec4f,
    @location(0) p:vec3f,
    @location(1) q:vec4f,                              // facade coordinates in units, local uv
    @location(2) n:vec3f,
    @location(3) @interpolate(flat) size:vec4f,        // face size, heat, amount
    @location(4) @interpolate(flat) color:vec3f,
    @location(5) @interpolate(flat) info:vec4u         // surface, style, face, seed
}
fn spin(p:vec3f,r:vec2f)->vec3f{
    let c=cos(r);let s=sin(r);
    let q=vec3f(p.x*c.x+p.z*s.x,p.y,p.z*c.x-p.x*s.x);
    return vec3f(q.x*c.y-q.y*s.y,q.x*s.y+q.y*c.y,q.z);
}
fn place(m:Mesh,b:Box)->V{
    var o:V;let sz=b.dim.xyz;let up=m.pos.z+.5;let kind=u32(b.base.w+.5);
    let l=vec3f(m.pos.xy*(1.-b.rot.z*up),m.pos.z)*sz;
    var n=m.normal;
    if m.face>6.5{n=normalize(n/sz);}
    else if abs(n.z)<.5{n=normalize(vec3f(n.xy,b.rot.z*.5*max(sz.x*abs(n.x),sz.y*abs(n.y))/sz.z));}
    var w=b.base.xyz+vec3f(0.,0.,sz.z*.5)+spin(l,b.rot.xy);
    if kind==LEAF{
        // A breeze that grows with height above the plot.
        let t=F.eye.w;let k=.016*max(w.z-.3,0.);
        w.x+=k*sin(t*1.7+b.base.x*.9+b.base.y*.6);w.y+=k*cos(t*1.3+b.base.y*.8);
    }
    let face=u32(m.face+.5);
    var q=vec2f(b.rest.x+m.pos.x*sz.x,b.rest.z+up*sz.z);var size=vec2f(sz.x,sz.z);
    if face<2u{q.x=b.rest.y+m.pos.y*sz.y;size.x=sz.y;}
    else if face==4u||face==5u{q=vec2f(b.rest.x+m.pos.x*sz.x,b.rest.y+m.pos.y*sz.y);size=sz.xy;}
    else if face==6u{size.x=3.14159*sz.x;q.x=m.uv.x*size.x;}
    o.p=w;o.n=spin(n,b.rot.xy);o.q=vec4f(q,m.uv);o.color=b.color.rgb;
    o.size=vec4f(size,b.rest.w,b.color.a);
    let code=u32(b.rot.w+.5);let mask=code>>3u;
    // Faces that were inside the building before it broke use their own material.
    o.info=vec4u(kind+select(64u,0u,face>5u||((mask>>face)&1u)==1u),code&7u,face,u32(b.dim.w+.5));
    return o;
}
@vertex fn vs_main(m:Mesh,b:Box)->V{var o=place(m,b);o.pos=F.vp*vec4f(o.p,1.);return o;}
@vertex fn vs_mirror(m:Mesh,b:Box)->V{var o=place(m,b);o.pos=F.vp*vec4f(o.p.xy,-o.p.z,1.);return o;}
@vertex fn vs_shadow(m:Mesh,b:Box)->@builtin(position) vec4f{return F.sunvp*vec4f(place(m,b).p,1.);}
struct P{@builtin(position) pos:vec4f,@location(0) n:vec3f}
@vertex fn vs_pre(m:Mesh,b:Box)->P{let v=place(m,b);return P(F.vp*vec4f(v.p,1.),v.n);}
@fragment fn fs_pre(i:P)->@location(0) vec4f{return vec4f(normalize(i.n)*.5+.5,1.);}

fn tap(uv:vec2f,z:f32)->f32{return textureSampleCompareLevel(sunTex,sunCmp,uv,z);}
fn shadow(p:vec3f,n:vec3f,fine:bool)->f32{
    if SOFTWARE{return 1.;}
    let c=F.sunvp*vec4f(p+n*F.sun.w*1.8+F.sun.xyz*.02,1.);
    let uv=c.xy*vec2f(.5,-.5)+.5;let z=c.z-.0004;
    if any(uv<vec2f(.003))||any(uv>vec2f(.997)){return 1.;}
    if !fine{return tap(uv,z);}
    // Nine bilinear comparisons that equal a 5 x 5 tent filter.
    let t=uv*SHADOW;let b=floor(t+.5);let s=t+.5-b;let o=(b-.5)/SHADOW;
    let w0=4.-3.*s;let w2=1.+3.*s;
    let u0=((3.-2.*s)/w0-2.)/SHADOW;let u1=((3.+s)/7.)/SHADOW;let u2=(s/w2+2.)/SHADOW;
    var r=w0.x*w0.y*tap(o+u0,z)+7.*w0.y*tap(o+vec2f(u1.x,u0.y),z)+w2.x*w0.y*tap(o+vec2f(u2.x,u0.y),z);
    r+=w0.x*7.*tap(o+vec2f(u0.x,u1.y),z)+49.*tap(o+u1,z)+w2.x*7.*tap(o+vec2f(u2.x,u1.y),z);
    r+=w0.x*w2.y*tap(o+vec2f(u0.x,u2.y),z)+7.*w2.y*tap(o+vec2f(u1.x,u2.y),z)+w2.x*w2.y*tap(o+u2,z);
    return r/144.;
}
struct Mat{a:vec3f,e:vec3f,g:f32}
// Antialiased interval inside a repeating cell; `w` is the pixel size in cells.
fn span(x:f32,a:f32,b:f32,w:f32)->f32{let k=max(w*.6,.004);return smoothstep(a-k,a+k,x)*(1.-smoothstep(b-k,b+k,x));}
fn stripe(x:f32,w:f32,fw:f32)->f32{let d=abs(fract(x+.5)-.5);let k=max(fw,.0005);return (1.-smoothstep(w-k*.5,w+k,d))*sat(w*2./k);}
fn warm(t:f32)->vec3f{
    if t<.62{return vec3f(1.,.43,.115);}
    if t<.91{return vec3f(1.,.62,.27);}
    return vec3f(.50,.74,1.);
}
// Box shaped room behind a lit window, so the view shifts when the camera turns.
fn room(f:vec2f,size:vec2f,ray:vec3f,r:vec3f)->f32{
    let deep=.5+.5*r.y;let o=f*size;
    let wall=select(vec2f(0.),size,ray.xy>vec2f(0.));
    let t=(wall-o)/select(min(ray.xy,vec2f(-.001)),max(ray.xy,vec2f(.001)),ray.xy>vec2f(0.));
    let z=deep/max(ray.z,.03);let k=min(min(t.x,t.y),z);let h=vec3f(o,0.)+ray*k;
    var c=.78;
    if k==z{c=1.;if r.z>.35&&abs(h.x/size.x-.3-.4*r.x)<.2&&h.y<size.y*.44{c=.22;}}
    else if t.y<=t.x{c=select(.55,1.5,ray.y>0.);if r.x>.5&&abs(h.x/size.x-.5)<.26&&abs(h.z/deep-.45)<.2{c*=.4;}}
    let d=distance(h,vec3f(size.x*.5,size.y*.95,deep*.45));
    return c*(.30+1.25/(1.+d*d*8.));
}
fn facade(kind:u32,i:V,fw:vec2f,v:vec3f,n:vec3f)->Mat{
    let style=i.info.y;let seed=i.info.w;let q=i.q.xy;let base=i.color;
    var p=vec2f(.5,FLOOR);var lo=vec2f(.05,.20);var hi=vec2f(.95,.96);var share=1.;var block=vec2f(4.,1.);var dark=.035;
    if kind==GLASS{
        if style==1u{p.x=.42;lo=vec2f(.17,.07);hi=vec2f(.83,.97);}
        if style==2u{p.x=.62;lo=vec2f(.015,.36);hi=vec2f(.985,.94);}
        if style==3u{lo=vec2f(.04,.05);hi=vec2f(.96,.97);share=1.5;}
    }else if kind==HOME{
        p.x=.56;lo=vec2f(.23,.25);hi=vec2f(.77,.83);block=vec2f(1.);
        if style==1u{p.x=.48;lo=vec2f(.16,.22);hi=vec2f(.84,.80);}
        if style==2u{p.x=.66;lo=vec2f(.12,.28);hi=vec2f(.88,.84);}
        if style==3u{p=vec2f(.6,FLOOR*1.5);lo=vec2f(.05,.12);hi=vec2f(.95,.74);share=1.35;}
    }else if kind==BRICK{
        p.x=.6;lo=vec2f(.25,.24);hi=vec2f(.75,.80);share=.62;block=vec2f(1.);
        if style==1u{p.y=.9;lo=vec2f(.10,.16);hi=vec2f(.90,.82);share=1.1;}
    }else if kind==OLD{p.x=.56;lo=vec2f(.24,.22);hi=vec2f(.76,.82);block=vec2f(1.);dark=.012;}
    else{p.x=.52;lo=vec2f(.24,.28);hi=vec2f(.76,.82);block=vec2f(1.);}
    let w=fw/p;let c=q/p;let id=floor(c);let f=c-id;
    // The ground floor of towers is a taller, brighter lobby.
    let lobby=(kind==GLASS||kind==HOME)&&style!=3u&&id.y<.5;
    if lobby{lo=vec2f(.06,.04);hi=vec2f(.94,.80);share=1.25;}
    let r=cell3(id,seed*8u+i.info.z);let g=cell3(vec2f(floor(id.x/block.x),id.y),seed*8u+i.info.z+4u);
    let far=smoothstep(.45,1.2,max(w.x,w.y));
    let cover=(hi.x-lo.x)*(hi.y-lo.y);
    let pane=mix(span(f.x,lo.x,hi.x,w.x)*span(f.y,lo.y,hi.y,w.y),cover,far);
    // Windows re-roll slowly, so the city keeps switching lights on and off.
    let P=F.amb.w*i.size.w*share;
    let roll=fract(r.x+floor(F.eye.w*.009+r.z*9.)*.618);
    var chance=P;if kind==GLASS&&!lobby{chance=select(P*.30,min(P*1.45,.94),g.x<P*1.05);}
    let on=smoothstep(roll-.012,roll+.012,chance);
    var tint=warm(r.y*.94+g.y*.06);var glow=.45+1.15*r.z*r.z;
    if kind==GLASS{tint=warm(mix(r.y,g.y,.75)*.82+.18);}
    if kind==BRICK{tint=select(vec3f(1.,.30,.05),tint,r.y>.72);glow*=1.1+.25*sin(F.eye.w*(2.+r.z*5.)+r.x*40.);}
    if kind==OLD||kind==DECOR{tint=vec3f(1.,.50,.18);glow*=.62;}
    if lobby||style==3u&&kind!=BRICK{tint=mix(vec3f(1.,.52,.19),tint,.4);glow=.55+.6*r.z;}
    let frontal=vec3f(dot(v,normalize(vec3f(-n.y,n.x,0.)+vec3f(1e-5,0.,0.))),v.z,-dot(v,n));
    if w.x<.16&&far<.01{glow*=mix(room(f,p,frontal,r),1.,smoothstep(.07,.16,w.x));}
    // Blinds cover part of some windows.
    let blind=step(.55,fract(r.z*7.))*smoothstep(0.,.02,f.y-mix(hi.y,lo.y,fract(r.y*5.)*.6));glow*=1.-.45*blind;
    let light=mix(tint*glow*on,vec3f(1.,.53,.21)*P*.85,far)*1.75;
    // Unlit glass picks up the sky, a little differently in every pane.
    let up=sat(i.q.y/13.);
    let shine=mix(F.hor.rgb,F.amb.rgb*1.6+F.zen.rgb,.35+.5*r.y)*(.16+.30*up+.22*r.z)*(.55+pow(1.-sat(-dot(v,n)),3.)*2.);
    let depth=1.-.5*(1.-smoothstep(0.,.10,min((hi.y-f.y)*p.y*1.6,(f.x-lo.x)*p.x*2.)))*(1.-far);
    var ivy=0.;var wall=base;let grain=noise(q*.23+f32(seed)*.137,0.).r;
    wall*=.80+.42*grain;
    if kind==GLASS{
        wall*=mix(1.,1.55,span(f.y,.0,.07,w.y)*(1.-far));
        if style==0u{wall*=1.-.35*span(f.y,.07,lo.y,w.y)*(1.-far);}
    }else if kind==BRICK{
        let b=vec2f(q.x/.21+.5*floor(q.y/.075),q.y/.075);let bw=fw/vec2f(.21,.075);let near=1.-smoothstep(.12,.5,max(bw.x,bw.y));
        wall*=mix(1.,(1.-.45*max(stripe(b.x,.04,bw.x),stripe(b.y,.09,bw.y)))*(.78+.44*cell3(floor(b),5u).x),near);
        wall*=1.-.42*stripe(c.x*.25,.018,w.x*.25);
    }else if kind==OLD{
        let streak=noise(vec2f(q.x*.31+f32(seed)*.2,q.y*.035),0.);
        wall*=.55+.75*streak.r;wall=mix(wall,vec3f(.06,.075,.03),smoothstep(.54,.72,streak.g)*.55);
        if r.y>.80{dark=.05;}
        let vine=noise(q*.085+f32(seed)*.31+f32(i.info.z)*.2,0.);let leaf=noise(q*1.15,0.);
        ivy=smoothstep(.50,.57,vine.r*.8+vine.b*.2+.30*exp(-q.y*.55)+(leaf.r-.5)*.30-.02);
    }else{
        // Light window frames and floor slabs on housing.
        let rim=span(f.x,lo.x-.05,hi.x+.05,w.x)*span(f.y,lo.y-.06,hi.y+.04,w.y)-pane;
        wall=mix(wall,wall*1.7+.015,sat(rim)*(1.-far));wall*=mix(1.,1.28,span(f.y,.0,.06,w.y)*(1.-far));
    }
    var m=Mat(mix(wall,vec3f(dark),pane),(light*depth+shine*(1.-on*.7))*pane,pane*.9);
    if ivy>0.{
        let l=noise(q*1.9+.3,0.);
        m.a=mix(m.a,mix(vec3f(.020,.052,.014),vec3f(.10,.17,.035),l.g)*(.45+l.r),ivy);m.e*=1.-ivy*.92;m.g*=1.-ivy;
    }
    if lobby&&kind!=OLD{
        // Shop signs above the ground floor.
        let k=cell3(vec2f(floor(id.x/3.),3.),seed+17u);
        if k.x>.42{
            let hue=select(select(vec3f(1.,.82,.55),vec3f(1.,.60,.12),k.y>.4),vec3f(1.,.10,.07),k.y>.75);
            m.e+=hue*1.3*F.lamp.w*span(f.y,.85,.96,w.y)*span(fract(c.x/3.),.08,.92,w.x/3.);
        }
    }
    return m;
}
fn vault(i:V,fw:vec2f)->Mat{
    let q=i.q.xy;let row=floor(q.y/FLOOR);let w=fw.y/FLOOR;let f=fract(q.y/FLOOR);
    let r=cell3(vec2f(row,3.),i.info.w);let side=f32(i.info.z)*1.7;
    let flow=fract((q.x+side)*.16-F.eye.w*(.05+.16*r.x)*select(1.,-1.,r.y>.5)+r.z);
    let strip=mix(span(f,.45,.54,w),.09,smoothstep(.5,1.2,w));
    let accent=select(vec3f(.03,.95,.78),vec3f(.12,.45,1.),i.info.y==1u);
    var a=i.color*(.85+.3*noise(q*.3,0.).r);
    a*=1.-.45*stripe(q.x/.65,.018,fw.x/.65);a*=1.-.4*stripe(q.y/FLOOR,.03,w);
    var e=accent*strip*(.28+2.6*smoothstep(.62,.98,flow))*(.25+F.lamp.w);
    // Status lights between the strips.
    let c=q/vec2f(.13,.145);let d=cell3(floor(c),i.info.w+9u);let o=length(fract(c)-.5);let dw=fw.y/.145;
    if d.x>.86&&dw<.9{e+=select(accent,vec3f(1.,.45,.1),d.y>.88)*(1.-smoothstep(.16,.16+dw,o))*step(.35,fract(d.z*5.+F.eye.w*(.2+d.y)))*1.4*(1.-dw)*F.lamp.w;}
    return Mat(a,e,.35);
}
fn ember(h:f32)->vec3f{return vec3f(1.,.17+.27*h*h,.012+.085*h*h*h)*h*h*4.2;}
// Distance to the nearest border of an irregular cell pattern.
fn fracture(x:vec2f)->f32{
    let n=floor(x);let f=x-n;var near=vec2f(0.);var md=9.;
    for(var j=-1;j<=1;j++){for(var k=-1;k<=1;k++){
        let g=vec2f(f32(k),f32(j));let r=g+cell3(n+g,91u).xy-f;let d=dot(r,r);if d<md{md=d;near=r;}
    }}
    md=9.;
    for(var j=-1;j<=1;j++){for(var k=-1;k<=1;k++){
        let g=vec2f(f32(k),f32(j));let r=g+cell3(n+g,91u).xy-f;let d=r-near;
        if dot(d,d)>.0001{md=min(md,dot(.5*(near+r),normalize(d)));}
    }}
    return md;
}
fn surface(i:V,full:bool)->vec3f{
    let raw=i.info.x;let kind=raw&63u;let style=i.info.y;let seed=i.info.w;
    let q=i.q.xy;let uv=clamp(i.q.zw,vec2f(0.),vec2f(1.));let size=i.size.xy;let amount=i.size.w;let heat=i.size.z;
    let fw=max(fwidth(q),vec2f(.0002));let px=max(fw.x,fw.y);
    let t=F.eye.w;
    var eye=F.eye.xyz;if !full{eye.z=-eye.z;}
    let ray=i.p-eye;let dist=length(ray);let v=ray/dist;
    let n=normalize(i.n);
    if kind==GLOW||kind==NEON{
        var k=1.;
        if kind==NEON{
            k=F.lamp.w;
            if style==1u{k=.12+pow(.5+.5*sin(t*2.6+f32(seed)+i.p.x),8.);}
            if style==2u{k=F.back.w;}
        }
        // Thin bright lines fade instead of flickering when they get smaller than a pixel.
        let c=i.color*amount*k*(1.+heat);
        return haze(c+i.color*F.amb.rgb*.5,i.p,v,dist);
    }
    var m=Mat(i.color,vec3f(0.),0.);var wrapped=0.;
    let top=i.info.z==4u;
    let rim=min(min(uv.x,1.-uv.x)*size.x,min(uv.y,1.-uv.y)*size.y);
    if raw>=64u{
        let s=noise(q*.37,0.);m.a=vec3f(.10,.085,.075)*(.6+.8*s.r);
        m.a*=1.-.5*stripe(q.y/.29,.06,fw.y/.29);
    }else if kind==GLASS||kind==HOME||kind==BRICK||kind==OLD||kind==DECOR{
        if top{m.a*=.5;}else{m=facade(kind,i,fw,v,n);}
    }else if kind==DATA{
        if top{m.a*=.7;}else{m=vault(i,fw);}
    }else if kind==ROOF{
        let s=noise(i.p.xy*.11,0.);let s2=noise(i.p.xy*.6,0.);
        m.a*=.62+.5*s.r+.30*s2.g;
        if top{
            m.a*=1.-.22*max(stripe(i.p.x/1.25,.012,fw.x/1.25),stripe(i.p.y/1.25,.012,fw.y/1.25));
            m.a*=mix(1.7,mix(.50,1.,smoothstep(.10,.55,rim)),smoothstep(.085-px*.5,.085+px*.5,rim));
            m.g=F.sunc.w*smoothstep(.46,.62,s.g)*.55*smoothstep(.1,.3,rim);
            if style==1u{
                let c=(uv-.5)*2.;let d=length(c);let k=px/size.x*2.;
                let ring=span(d,.72,.82,k);let h=max(span(abs(c.x),.18,.30,k)*step(abs(c.y),.42),span(abs(c.y),-.1,.07,k)*step(abs(c.x),.28));
                m.a=mix(m.a,vec3f(.85,.82,.70),max(ring,h)*.9);m.e=vec3f(1.,.8,.4)*max(ring*.25,h*.35)*F.back.w;
            }
        }
    }else if kind==CROWN{
        let f=stripe(q.y/.105,.22,fw.y/.105);
        m.a*=select(.62+.75*f,.8+.35*noise(i.p.xy*.5,0.).r,top);m.g=.12;
        if !top{m.e=F.lamp.rgb*.018*(1.-sat(q.y*1.4));}
    }else if kind==METAL{
        m.g=.45;m.a*=.85+.3*noise(q*.4+f32(seed)*.1,0.).r;
        if style==1u&&!top{m.a*=.72+.5*stripe(q.x/.085,.25,fw.x/.085);}
    }else if kind==PLAZA{
        let s=noise(i.p.xy*.13,0.);let s2=noise(i.p.xy*.9,0.);
        m.a*=.58+.5*s.r+.35*s2.r;
        let l=max(stripe(i.p.x/.62,.022,fw.x/.62),stripe(i.p.y/.62,.022,fw.y/.62));
        // Puddles collect around buildings. The amount is 0 on bare land.
        m.a*=1.-.38*l;m.g=F.sunc.w*smoothstep(.42,.66,s.g)*.6*amount;
    }else if kind==GRASS{
        let s=noise(i.p.xy*.16,0.);let s2=noise(i.p.xy*1.3,0.);
        m.a*=.50+.65*s.r+.55*s2.g;wrapped=.25;
        if style==1u{
            m.a*=.84+.3*step(.5,fract(uv.x*5.));
            let c=abs(uv-.5)*size;let k=px;
            var l=span(c.x,size.x*.46-.05,size.x*.46,k)*step(c.y,size.y*.43)+span(c.y,size.y*.43-.05,size.y*.43,k)*step(c.x,size.x*.46);
            l+=span(c.x,-.1,.025,k)*step(c.y,size.y*.43)+span(length(c),.70,.75,k);
            l+=span(c.x,size.x*.33-.05,size.x*.33,k)*step(c.y,size.y*.24)+span(c.y,size.y*.24-.05,size.y*.24,k)*step(size.x*.33,c.x)*step(c.x,size.x*.46);
            m.a=mix(m.a,vec3f(.8),sat(l)*.85);
        }else{
            let d=cell3(floor(i.p.xy*5.),3u);
            if d.x>.965&&px<.12{m.a=mix(m.a,select(vec3f(.9,.75,.2),vec3f(.85,.4,.6),d.y>.5),1.-smoothstep(.2,.4,length(fract(i.p.xy*5.)-.5)));}
        }
        if heat>0.{
            // Scorched soil turns into lawn behind an expanding ring of light.
            let g=heat-1.;let r=length((uv-.5)*size)+s.g*1.6-.8;let front=g*13.;
            let soil=vec3f(.030,.020,.014)*(.5+s2.r);
            m.a=mix(m.a,soil,smoothstep(front-.25,front+.25,r));
            m.e+=vec3f(.08,1.4,.62)*exp(-squared((r-front)*2.2))*smoothstep(.0,.08,g)*(1.-smoothstep(.6,1.,g))*2.2;
            m.e+=ember(.75)*smoothstep(.60,.80,s2.b)*(1.-smoothstep(0.,.35,g))*smoothstep(front-.2,front+.4,r)*.4;
        }
    }else if kind==LEAF{
        let s=noise(i.p.xy*.55+i.p.z*.37,0.);let s2=noise(i.p.yx*1.9+i.p.zz*1.3,0.);
        m.a*=(.40+.85*s2.r+.35*s.g)*(.62+.55*sat(n.z*.5+.5));wrapped=.45;
        m.e=ember(sat(heat))*smoothstep(.45,.7,s2.b)*step(.01,heat);
    }else if kind==STACK{
        m.a=select(vec3f(.62,.045,.028),vec3f(.74,.70,.64),fract(q.y/2.1)>.5)*(.75+.4*noise(q*.3,0.).r);
        m.a*=1.-.35*stripe(q.y/.35,.03,fw.y/.35);
    }else if kind==SOLAR{
        let l=max(stripe(uv.x*4.,.05,fw.x*4./size.x),stripe(uv.y*6.,.05,fw.y*6./size.y));
        m.a=mix(vec3f(.008,.022,.085),vec3f(.20,.25,.32),l);m.g=.95;
    }else if kind==POOL{
        let a=noise(i.p.xy*.21+t*.021,0.).rg;let b=noise(i.p.xy*.33-t*.017,0.).gr;
        let c=pow(sat(1.-abs(a.x+b.x-1.)),9.);
        if style==0u{m.a=vec3f(.02,.22,.26);m.e=vec3f(.02,.55,.62)*(.35+c*1.5)*(.22+.8*F.back.w);m.g=.7;}
        else{m.a=vec3f(.006,.034,.046);m.e=(F.hor.rgb*.10+F.amb.rgb*vec3f(.16,.42,.50))*(.75+.5*a.x)+F.lamp.rgb*.10*pow(sat(a.y*1.2+b.y*.5-.42),5.);m.g=1.;}
    }else if kind==CAR{
        m.g=.6;
        if style==1u{m.a=vec3f(.012,.016,.024);m.g=1.;}
        if style==2u&&!top{
            let w=span(q.y,.15,.27,fw.y)*span(fract(q.x/.21),.08,.92,fw.x/.21);
            m.a=mix(m.a,vec3f(.02),w);m.e=vec3f(1.,.78,.5)*1.3*w*F.back.w;
        }
    }else{m.a*=.85+.3*noise(i.p.xy*.4+i.p.z*.2,0.).r;}
    // Light.
    let walls=abs(n.z)<.5;
    var ao=1.;
    if full{ao=textureSampleLevel(aoTex,edge,i.pos.xy*F.res.zw,0.).r;}
    let nl=(dot(n,F.sun.xyz)+wrapped)/(1.+wrapped);
    var sun=0.;if nl>0.&&F.sunc.r+F.sunc.b>.002{sun=nl*shadow(i.p,n,full);}
    let low=select(1.,.62+.38*smoothstep(.1,1.6,i.p.z),walls);
    var c=m.a*(F.sunc.rgb*sun+ambient(n)*ao*low+lamps(i.p,n)*(.35+.65*ao)+events(i.p,n));
    // Sky and sun on smooth surfaces.
    if m.g>.01{
        let r=reflect(v,n);let k=.05+.55*pow(1.-sat(-dot(v,n)),4.);
        let env=mix(F.hor.rgb,F.zen.rgb+F.amb.rgb*.8,sat(abs(r.z)*1.5));
        c+=env*k*m.g*ao*select(.45,1.,n.z>.5);
        let h=normalize(F.sun.xyz-v);
        c+=F.sunc.rgb*sun*m.g*pow(sat(dot(n,h)),70.)*2.2;
    }
    // A narrow bevel separates neighbouring faces without drawing outlines.
    if raw<64u&&i.info.z<6u&&size.x>.5&&size.y>.35&&kind!=PLAZA&&kind!=GRASS&&kind!=POOL&&kind!=LEAF{
        let b=(1.-smoothstep(.015,.015+max(.035,px),rim))*sat(.05/px);
        c+=(F.amb.rgb*.34+F.sunc.rgb*sun*.12)*b;
    }
    c+=m.e;
    if heat>0.&&kind!=GRASS&&kind!=LEAF{
        if heat<1.{
            // Bent cell borders with changing width look like torn masonry.
            let bend=noise(q*.13+f32(i.info.z)*.4,0.);let fine=noise(q*.47+f32(i.info.z)*.7,0.);
            let d=fracture(q*vec2f(.62,.50)+(bend.rg-.5)*2.6+(fine.rg-.5)*.75+f32(i.info.z)*3.7);let s=noise(q*.045+f32(i.info.z)*.31,0.).r;
            let open=smoothstep(-.02,.22,heat*1.25-s*.95)*smoothstep(.28,.50,fine.b+heat*.35);
            let w=(.006+.046*heat*heat)*(.35+1.5*bend.g);
            let l=(1.-smoothstep(w*.35,w+px*.8,d))*open;
            let pulse=.78+.22*sin(t*13.+q.y*2.3+s*9.);
            c=mix(c,c*.4,open*heat*.6);
            c+=(vec3f(1.,.36,.055)*l*l*8.+vec3f(1.,.15,.012)*exp(-d*11.)*open*heat*1.25)*pulse;
            c+=vec3f(1.,.17,.015)*smoothstep(.62,.95,heat)*(.4+s)*.55;
        }else{
            let h=heat-1.;let b=1.-smoothstep(0.,.10,rim);
            c=c*.8+ember(min(h,1.))*(.13+1.05*b+.40*noise(q*.5,0.).b);
        }
    }
    return haze(c,i.p,v,dist);
}
@fragment fn fs_main(i:V)->@location(0) vec4f{return vec4f(min(surface(i,true)+(dither(i.pos.xy)-.5)*.0012,vec3f(60.)),1.);}
@fragment fn fs_mirror(i:V)->@location(0) vec4f{if i.p.z<-.06{discard;}return vec4f(min(surface(i,false),vec3f(24.)),1.);}
