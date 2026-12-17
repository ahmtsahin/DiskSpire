// Streets, sea and sky. Appended to city.wgsl because it needs the same shadow lookup.
struct G{@builtin(position) pos:vec4f,@location(0) n:vec3f}
@vertex fn vs_ground(@builtin(vertex_index) i:u32)->G{
    var c=array<vec2f,6>(vec2f(-1.,-1.),vec2f(1.,-1.),vec2f(1.,1.),vec2f(-1.,-1.),vec2f(1.,1.),vec2f(-1.,1.));
    return G(F.vp*vec4f(F.look.xy+c[i]*2200.,0.,1.),vec3f(0.,0.,1.));
}
@fragment fn fs_ground_pre(i:G)->@location(0) vec4f{return vec4f(.5,.5,1.,1.);}
@vertex fn vs_sky(@builtin(vertex_index) i:u32)->@builtin(position) vec4f{
    return vec4f(f32((i<<1u)&2u)*2.-1.,f32(i&2u)*2.-1.,1.,1.);
}
@fragment fn fs_sky(@builtin(position) pos:vec4f)->@location(0) vec4f{
    return vec4f(sky(normalize(viewray(pos.xy)),true)+(dither(pos.xy)-.5)*.0016,1.);
}
// The mirror target has half the resolution and looks up through the water.
@fragment fn fs_sky_mirror(@builtin(position) pos:vec4f)->@location(0) vec4f{
    let d=normalize(viewray(pos.xy*2.));return vec4f(sky(vec3f(d.xy,abs(d.z)),false),1.);
}
fn mirror(uv:vec2f,sharp:f32)->vec3f{
    if SOFTWARE{return mix(F.zen.rgb,F.hor.rgb,sat(uv.y));}
    return mix(textureSampleLevel(streakTex,edge,uv,0.).rgb,min(textureSampleLevel(mirrorTex,edge,uv,0.).rgb,vec3f(7.)),sharp);
}
fn line(d:f32,w:f32,fw:f32)->f32{let k=max(fw,.001);return (1.-smoothstep(w-k*.4,w+k*.8,abs(d)))*sat(w*2.2/k);}
@fragment fn fs_ground(i:G)->@location(0) vec4f{
    let ray=viewray(i.pos.xy);let reach=F.eye.z/max(-ray.z,.0005);
    let p=F.eye.xy+ray.xy*reach;let dist=reach*length(ray);let v=normalize(ray);
    let fw=max(max(fwidth(p.x),fwidth(p.y)),.0004);let uv=i.pos.xy*F.res.zw;let t=F.eye.w;
    let j=dither(i.pos.xy)-.5;let up=vec3f(0.,0.,1.);let at=vec3f(p,0.);
    let sd=coast(p);var c=vec3f(0.);
    let sun=shadow(at,up,true)*max(F.sun.z,0.);
    let ao=textureSampleLevel(aoTex,edge,uv,0.).r;
    if sd<0.{
        // Cell space: 0 at a parcel centre, 6 on the road centre line.
        let cell=(fract(p/12.+.5)-.5)*12.;let e=6.-abs(cell);
        let horizontal=e.y<e.x;let off=min(e.x,e.y);let along=select(p.y,p.x,horizontal);let next=max(e.x,e.y);
        let s=noise(p*.09,max(log2(fw*23.),0.));let s2=noise(p*.71,max(log2(fw*180.),0.));
        let outer=max(abs(p.x),abs(p.y))-F.land.w;
        var a=vec3f(.030,.033,.041)*(.62+.55*s.r+.45*s2.r);
        var mark=0.;
        if outer<1.02{
            let open=smoothstep(1.7,1.8,next);
            mark=line(off,.026,fw)*smoothstep(.47,.5,abs(fract(along*.62)-.5)*2.)*open;
            mark+=line(off-.90,.016,fw)*smoothstep(1.02,1.08,next)*.7;
            mark+=span(next,1.10,1.52,fw)*step(off,.86)*stripe(off*3.1+.5,.26,fw*3.1);
            mark+=span(next,1.62,1.69,fw)*step(off,.86)*.8;
        }else{
            let l=max(stripe(p.x/.8,.02,fw/.8),stripe(p.y/.8,.02,fw/.8));
            a=vec3f(.17,.165,.155)*(.55+.5*s.r+.3*s2.g)*(1.-.35*l);
        }
        a=mix(a,vec3f(.62,.60,.55)*(.65+.5*s2.r),sat(mark)*.82);
        c=a*(F.sunc.rgb*sun+F.amb.rgb*ao+lamps(at,up)*(.3+.7*ao)+events(at,up));
        // Light trails of distant traffic.
        if outer<1.02&&F.back.w>.01{
            let o=select(cell.x-6.*sign(cell.x),cell.y-6.*sign(cell.y),horizontal);
            let dir=select(-sign(o),sign(o),horizontal);let lane=round(select(p.x,p.y,horizontal)/12.-.5)*.37+select(0.,.5,horizontal);
            let f=noise(vec2f((along*dir-t*3.2)*.011,lane+dir*.21),0.).r;let f2=noise(vec2f((along*dir-t*4.4)*.031,lane+.4+dir*.1),0.).g;
            let streak=squared(smoothstep(.42,.86,f*.55+f2*.6))*exp(-squared((abs(o)-.42)/.10))*smoothstep(1.2,1.9,next);
            let heading=select(F.back.y,F.back.x,horizontal)*dir;
            // Close up the real cars take over.
            let away=mix(.22,1.,smoothstep(F.right.w*.9,F.right.w*2.1,dist));
            c+=mix(vec3f(1.,.08,.03),vec3f(1.,.74,.42),smoothstep(-.25,.25,heading))*streak*F.back.w*1.5*away;
        }
        // Rain water: a thin film everywhere, mirrors where it collects.
        let wet=F.sunc.w;
        if wet>.02{
            let pud=smoothstep(.47,.60,noise(p*.021,0.).r*.62+noise(p*.083,0.).g*.40)*smoothstep(1.15,.55,off*select(1.,0.,outer>1.));
            let bump=(s2.rg-.5)*mix(.020,.0035,pud);
            let film=wet*mix(.085,.46,pud*wet);
            let grazing=1.+2.2*pow(1.-sat(-v.z),4.);
            c=c*(1.-film*.5)+mirror(uv+bump,pud*.85)*film*grazing;
        }
        // Dark seam where the land meets the quay wall.
        c*=.55+.45*smoothstep(0.,-.5,sd);
    }else{
        let calm=1./(1.+dist*.006);
        let l1=max(log2(fw*9.),0.);let l2=max(log2(fw*30.),0.);
        let a=noise(p*.034+vec2f(t*.010,t*.006),l1).rg-.5;let b=noise(p*.118+vec2f(-t*.021,t*.014),l2).gr-.5;
        let w=(a*1.15+b*.75)*calm;let n=normalize(vec3f(w*.62,1.));
        let f=.045+.80*pow(1.-sat(-dot(v,n)),4.2);
        let ref1=mirror(uv+w*vec2f(.040,.075),.30);
        var deep=vec3f(.0015,.0075,.0125)+F.amb.rgb*vec3f(.035,.12,.17)+F.sunc.rgb*vec3f(.004,.013,.016)*max(F.sun.z,0.);
        deep+=(F.amb.rgb*vec3f(.03,.20,.20)+F.lamp.rgb*.006)*exp(-sd*.32);
        c=mix(deep*(.85+.6*a.x),ref1,sat(f*1.75));
        let r=reflect(v,normalize(vec3f(w*1.5,1.)));
        let g=max(dot(r,disc()),0.);
        c+=F.sunc.rgb*(pow(g,220.)*4.+pow(g,24.)*.05)*.6;
        // Waves break along the quay.
        let foam=noise(p*.16+t*.012,0.);let reachf=.55+.45*sin(t*.7+foam.g*11.);
        let band=smoothstep(reachf+.5,reachf-.1,sd)*smoothstep(.42,.60,foam.r+.10*foam.b);
        c=mix(c,(F.amb.rgb*1.3+F.sunc.rgb*sun*.5+lamps(vec3f(p,0.),up)*.5+F.lamp.rgb*.03),band*.55);
        c+=F.lamp.rgb*.10*exp(-sd*.9)*exp(-pow(abs(fract(select(p.y,p.x,abs(p.y)>abs(p.x))/6.)-.5)*5.,2.))*(.6+w.x*4.);
        c+=events(at,up)*.03;
    }
    return vec4f(min(haze(c,at,v,dist)+j*.0012,vec3f(60.)),1.);
}
