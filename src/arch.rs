//! Architecture. Each category has its own silhouette so the map can be read without
//! colour alone. The roof of the main volume is always at the height given by the data.
use crate::{city::rnd,parts::{kind::*,*}};
/// Axis aligned volume used for picking: centre, size, bottom and top.
pub type Hit=(f32,f32,f32,f32,f32,f32);
pub struct Site{pub x:f32,pub y:f32,pub h:f32,pub seed:u32,pub accent:u32}
/// Chimney mouths that keep smoking: x, y, z, width.
pub type Vent=[f32;4];
#[derive(Clone,Copy)]
struct Skin{c:u32,kind:f32,style:u32,seed:u32,lit:f32}
/// Window spacing per surface and style. city.wgsl uses the same table.
fn pitch(kind:f32,style:u32)->f32{
    if kind==GLASS{[0.5,0.42,0.62,0.5][style as usize&3]}
    else if kind==HOME{[0.56,0.48,0.66,0.6][style as usize&3]}
    else if kind==BRICK{0.6}else if kind==OLD{0.56}else{0.52}
}
/// Walls only contain whole windows.
fn snap(w:f32,k:Skin)->f32{let p=pitch(k.kind,k.style);(w/p).round().max(2.)*p}
impl Parts{
    /// Storeys of windows with a blind service band that absorbs the remaining height.
    fn wall(&mut self,x:f32,y:f32,z:f32,w:f32,d:f32,h:f32,k:Skin){
        let floors=((h-0.2)/FLOOR).floor().max(1.);let glass=(floors*FLOOR).min(h);
        self.cube(x,y,z,w,d,glass,k.c,k.kind).style(k.style).seed(k.seed).amount(k.lit);
        if h-glass>0.04{self.cube(x,y,z+glass,w-0.05,d-0.05,h-glass,0x33425a,CROWN).seed(k.seed);}
    }
    fn drum(&mut self,x:f32,y:f32,z:f32,w:f32,h:f32,k:Skin){
        let floors=((h-0.2)/FLOOR).floor().max(1.);let glass=(floors*FLOOR).min(h);
        self.tube(x,y,z,w,glass,k.c,k.kind).style(k.style).seed(k.seed).amount(k.lit);
        if h-glass>0.04{self.tube(x,y,z+glass,w-0.05,h-glass,0x33425a,CROWN).seed(k.seed);}
    }
    /// Roof slab with the category light running around its edge.
    fn slab(&mut self,x:f32,y:f32,z:f32,w:f32,d:f32,accent:u32,seed:u32){
        self.cube(x,y,z-0.075,w+0.11,d+0.11,0.05,accent,NEON).amount(3.4);
        self.cube(x,y,z-0.025,w+0.09,d+0.09,0.1,[0x5d6b7c,0x4c5a6c,0x68727f,0x556272][seed as usize&3],ROOF).seed(seed);
    }
    fn beacon(&mut self,x:f32,y:f32,z:f32,h:f32){
        self.tube(x,y,z,0.085,h,0x9aa4b0,METAL).taper(0.7);
        self.cube(x,y,z+h,0.1,0.1,0.1,0xff3b2a,NEON).amount(9.).style(1);
        self.sprite(air::SOFT,x,y,z+h+0.05,1.2,1.2,0xff3322,0.8).style(1);
    }
    fn rooftop(&mut self,x:f32,y:f32,z:f32,w:f32,d:f32,seed:u32,tall:bool){
        let z=z+0.075;let m=w.min(d);
        if m<1.1{if tall{self.beacon(x,y,z,0.9)}return}
        let r=|i:u32|rnd(seed.wrapping_mul(7)+i);
        match seed%7{
            0=>{
                self.cube(x-w*0.17,y-d*0.18,z,w*0.4,d*0.32,0.34,0x45566b,CROWN).seed(seed);
                for j in 0..3{
                    let(px,py)=(x+w*0.24,y-d*0.27+d*j as f32*0.25);
                    self.cube(px,py,z,0.46,0.46,0.22,0x8794a3,METAL);self.tube(px,py,z+0.22,0.32,0.04,0x1d2734,METAL);
                }
                if tall{self.beacon(x-w*0.25,y-d*0.2,z+0.34,1.0)}
            }
            1=>{
                let n=(w/0.62).floor()as u32;
                for i in 0..n{for j in 0..2{
                    self.cube(x-w*0.5+(i as f32+0.5)*w/n as f32,y-d*0.22+d*0.44*j as f32,z+0.1,w/n as f32*0.8,d*0.36,0.035,0x16305a,SOLAR).tilt(0.2);
                }}
            }
            2=>{
                self.cube(x-w*0.08,y-d*0.1,z,w*0.5,d*0.46,0.5,0x7f93ab,GLASS).style(3).seed(seed+5).amount(1.5);
                self.cube(x-w*0.08,y-d*0.1,z+0.5,w*0.5+0.1,d*0.46+0.1,0.06,0x4e5c6e,ROOF);
                self.cube(x+w*0.3,y+d*0.26,z,0.5,0.4,0.2,0x8794a3,METAL);
            }
            3 if m>2.2=>{
                self.tube(x,y,z,m*0.78,0.07,0x39465a,ROOF).style(2).seed(seed);
                self.tube(x,y,z+0.05,m*0.74,0.035,0xffd27a,NEON).amount(1.6);
                self.tube(x,y,z+0.06,m*0.68,0.035,0x2c394c,ROOF).style(1).seed(seed);
                for(i,j)in[(-1.,-1.),(1.,1.)]{self.cube(x+i*w*0.42,y+j*d*0.42,z,0.07,0.07,0.1,0x62ff9e,NEON).amount(5.);}
            }
            4 if m>1.9=>{
                self.cube(x,y,z,w*0.9,d*0.9,0.04,0x4f8a44,GRASS).seed(seed);
                self.cube(x+w*0.14,y+d*0.12,z+0.02,w*0.42,d*0.36,0.05,0x35d6e6,POOL).seed(seed);
                for j in 0..5{
                    let(px,py)=(x+(r(j)-0.5)*w*0.74,y-d*0.3+(r(j+9)-0.5)*d*0.2);
                    self.leaf(px,py,z,0.34+r(j+4)*0.2,0.36+r(j+3)*0.2,0x4c9a4a,seed+j);
                }
            }
            5=>{
                for(i,j)in[(-0.2,-0.18),(0.2,0.06)]{
                    self.tube(x+w*i,y+d*j,z,0.12*m,0.16,0x2b3644,METAL);
                    self.tube(x+w*i,y+d*j,z+0.16,0.26*m,0.5,0x9c6b4a,METAL).seed(seed);
                    self.tube(x+w*i,y+d*j,z+0.66,0.28*m,0.2,0x3c4a5a,METAL).taper(0.95);
                }
                self.cube(x+w*0.22,y-d*0.3,z,0.5,0.34,0.24,0x8794a3,METAL);
            }
            _=>{
                self.cube(x,y,z,w*0.56,d*0.5,0.28,0x3d4c60,CROWN).seed(seed);
                self.cube(x,y,z+0.28,w*0.36,d*0.3,0.22,0x55657a,CROWN).seed(seed+1);
                if tall{self.beacon(x,y,z+0.5,1.3)}
                else{self.tube(x+w*0.3,y-d*0.3,z,0.3,0.1,0xa8b4c2,METAL).taper(-0.5);}
            }
        }
    }
    /// Ground floor wider than the tower above it, with shop windows.
    fn podium(&mut self,x:f32,y:f32,w:f32,d:f32,h:f32,seed:u32){
        let k=Skin{c:0x6c7a8d,kind:HOME,style:3,seed:seed+90,lit:1.5};let(w,d)=(snap(w,k),snap(d,k));
        self.cube(x,y,DECK,w,d,h,k.c,k.kind).style(k.style).seed(k.seed).amount(k.lit);
        self.cube(x,y,DECK+h,w+0.12,d+0.12,0.08,0x5a6879,ROOF).seed(seed);
    }
}
fn glass(seed:u32)->Skin{
    Skin{c:[0x4a6b96,0x3f5f88,0x5d7fa8,0x35557e,0x6e8bae,0x46658c][seed as usize%6],kind:if seed%4==3{HOME}else{GLASS},style:(seed/3)%3,seed,lit:1.}
}
/// Folders: eight office tower types. Returns where a sign fits if that is not the top.
pub fn tower(p:&mut Parts,hits:&mut Vec<Hit>,s:&Site)->Option<Hit>{
    let k=glass(s.seed);let r=|i:u32|rnd(s.seed.wrapping_mul(31)+i);
    let(x,y,h,a)=(s.x,s.y,s.h,s.accent);let(w0,d0)=(3.7+r(1)*1.3,3.7+r(2)*1.2);
    let(w,d)=(snap(w0,k),snap(d0,k));let tall=h>6.5;
    let form=if h<3.1{8}else{(s.seed/5)%8};let mut sign=None;
    let mut solid=|w:f32,d:f32,h:f32|hits.push((x,y,w,d,0.,DECK+h));
    match form{
        0=>{
            let mut z=0.;
            for(i,(to,q))in[(0.54,1.),(0.81,0.76),(1.,0.52)].into_iter().enumerate(){
                let(a0,b0)=(snap(w*q,k),snap(d*q,k));let top=h*to;
                p.wall(x,y,DECK+z,a0,b0,top-z,Skin{seed:k.seed+i as u32,..k});
                p.slab(x,y,DECK+top,a0,b0,a,s.seed);
                if i==2{p.rooftop(x,y,DECK+h,a0,b0,s.seed+6-s.seed%7,tall)}
                solid(a0,b0,top);z=top;
            }
        }
        1=>{
            let(a0,b0)=(snap(w,k),snap(d*0.56,k));let core=snap(w*0.46,k);
            p.podium(x,y+d*0.1,w+0.9,d+0.5,FLOOR*1.5,s.seed);
            p.wall(x,y+b0*0.35,DECK,a0,b0,h*0.88,k);p.slab(x,y+b0*0.35,DECK+h*0.88,a0,b0,a,s.seed);
            p.rooftop(x,y+b0*0.35,DECK+h*0.88,a0,b0,s.seed,false);
            p.wall(x-w*0.1,y-b0*0.42,DECK,core,b0*0.9,h,Skin{c:0x6d7c90,kind:DATA,style:1,seed:k.seed+3,lit:0.6});
            p.slab(x-w*0.1,y-b0*0.42,DECK+h,core,b0*0.9,a,s.seed+1);p.rooftop(x-w*0.1,y-b0*0.42,DECK+h,core,b0*0.9,6,tall);
            solid(a0,d,h*0.88);solid(core,d,h);sign=Some((x,y+b0*0.35,a0,b0,0.,DECK+h*0.88));
        }
        2=>{
            // Twisted tower: every pair of storeys turns a little further.
            let q=snap(w.min(d)*0.9,k);let n=((h-0.22)/(FLOOR*2.)).floor().max(1.);let turn=(0.6+r(3)*0.5)*if r(4)<0.5{1.}else{-1.};
            for i in 0..n as u32{
                let z=i as f32*FLOOR*2.;let yaw=turn*i as f32/n;
                p.cube(x,y,DECK+z,q,q,FLOOR*2.,k.c,GLASS).style(k.style).seed(k.seed).yaw(yaw).floor(z);
                if i>0&&i%2==0{p.cube(x,y,DECK+z-0.03,q+0.07,q+0.07,0.05,0x8fa4bd,METAL).yaw(yaw);}
            }
            let z=n*FLOOR*2.;
            p.cube(x,y,DECK+z,q-0.1,q-0.1,h-z,0x33425a,CROWN).yaw(turn);
            p.cube(x,y,DECK+h-0.075,q+0.1,q+0.1,0.05,a,NEON).amount(3.4).yaw(turn);
            p.cube(x,y,DECK+h-0.025,q+0.08,q+0.08,0.1,0x55647a,ROOF).yaw(turn).seed(s.seed);
            p.cube(x,y,DECK+h+0.07,q*0.5,q*0.5,0.3,0x3d4c60,CROWN).yaw(turn);
            if tall{p.beacon(x,y,DECK+h+0.37,1.2)}
            solid(q,q,h);
        }
        3=>{
            let q=w.min(d)*1.02;let k=Skin{kind:GLASS,..k};
            p.drum(x,y,DECK,q,h,k);
            let mut z=FLOOR*4.;while z<h-1.{p.tube(x,y,DECK+z-0.03,q+0.13,0.06,0x8fa4bd,METAL);z+=FLOOR*4.;}
            p.tube(x,y,DECK+h-0.075,q+0.11,0.05,a,NEON).amount(3.4);
            p.tube(x,y,DECK+h-0.025,q+0.09,0.1,0x55647a,ROOF).seed(s.seed);
            p.tube(x,y,DECK+h+0.07,q*0.56,0.36,0x3d4c60,CROWN);p.tube(x,y,DECK+h+0.43,q*0.6,0.05,0x5a6b80,ROOF);
            if tall{p.beacon(x,y,DECK+h+0.48,1.5)}
            solid(q*0.9,q*0.9,h);
        }
        4=>{
            // Shaft with a lantern that glows from inside.
            let body=h*0.8;p.podium(x,y,w+1.,d+1.,FLOOR*1.5,s.seed);
            p.wall(x,y,DECK,w,d,body,k);p.slab(x,y,DECK+body,w,d,a,s.seed);
            p.cube(x,y,DECK+body+0.07,w*0.86,d*0.86,h-body-0.07,0x8fb2dc,GLASS).style(3).seed(k.seed+7).amount(1.6).taper(0.52);
            p.cube(x,y,DECK+h-0.07,w*0.44,d*0.44,0.05,a,NEON).amount(3.);p.cube(x,y,DECK+h-0.02,w*0.43,d*0.43,0.08,0x4c5a6c,ROOF);
            if tall{p.beacon(x,y,DECK+h+0.06,1.1)}
            solid(w,d,body);solid(w*0.62,d*0.62,h);sign=Some((x,y,w,d,0.,DECK+body));
        }
        5=>{
            let(a0,b0)=(snap(w*0.56,k),snap(d*0.56,k));
            p.wall(x,y,DECK,w,b0,h*0.91,k);p.wall(x,y,DECK,a0,d,h*0.84,Skin{seed:k.seed+2,..k});
            p.slab(x,y,DECK+h*0.91,w,b0,a,s.seed);p.slab(x,y,DECK+h*0.84,a0,d,a,s.seed+1);
            let c=snap(a0*0.8,k);p.wall(x,y,DECK+h*0.9,c,c,h*0.1,Skin{seed:k.seed+4,lit:1.4,..k});
            p.slab(x,y,DECK+h,c,c,a,s.seed+2);p.rooftop(x,y,DECK+h,c,c,6,tall);
            solid(w,b0,h*0.91);solid(a0,d,h*0.84);solid(c,c,h);sign=Some((x,y,w,b0,0.,DECK+h*0.91));
        }
        6=>{
            // Corner light columns and an open sky lobby.
            let lobby=((h*0.58)/FLOOR).round()*FLOOR;
            p.wall(x,y,DECK,w,d,lobby,k);
            p.cube(x,y,DECK+lobby,w*0.9,d*0.9,FLOOR*0.8,0xffc98a,GLOW).amount(0.55);
            for(i,j)in[(-1.,-1.),(1.,-1.),(-1.,1.),(1.,1.)]{
                p.cube(x+i*w*0.46,y+j*d*0.46,DECK+lobby,0.16,0.16,FLOOR*0.8,0x8fa4bd,METAL);
                p.cube(x+i*(w*0.5+0.02),y+j*(d*0.5+0.02),DECK+0.4,0.06,0.06,h-0.45,a,NEON).amount(2.2);
            }
            p.wall(x,y,DECK+lobby+FLOOR*0.8,w,d,(h-lobby-FLOOR*0.8).max(0.3),Skin{seed:k.seed+1,..k});
            p.slab(x,y,DECK+h,w,d,a,s.seed);p.rooftop(x,y,DECK+h,w,d,s.seed,tall);
            solid(w,d,h);
        }
        7=>{
            let(a0,b0)=(snap(w*0.42,k),snap(d*0.86,k));let gap=w*0.34;
            p.podium(x,y,w+1.1,d+0.7,FLOOR*1.5,s.seed);
            for(i,(sx,top))in[(-1.,h),(1.,h*0.83)].into_iter().enumerate(){
                p.wall(x+sx*gap,y,DECK,a0,b0,top,Skin{seed:k.seed+i as u32,..k});
                p.slab(x+sx*gap,y,DECK+top,a0,b0,a,s.seed+i as u32);p.rooftop(x+sx*gap,y,DECK+top,a0,b0,s.seed+i as u32*3,tall&&i==0);
            }
            let z=((h*0.56)/FLOOR).round()*FLOOR;
            p.cube(x,y,DECK+z,gap*2.-a0+0.1,b0*0.4,FLOOR,0x9fb6d2,GLASS).style(3).seed(k.seed).amount(1.8);
            p.cube(x,y,DECK+z-0.05,gap*2.-a0+0.1,b0*0.44,0.05,a,NEON).amount(2.4);
            hits.push((x-gap,y,a0,b0,0.,DECK+h));hits.push((x+gap,y,a0,b0,0.,DECK+h*0.83));
        }
        _=>{
            // Small items: a low office with a courtyard wing.
            let k=Skin{kind:HOME,..k};let(a0,b0)=(snap(4.4,k),snap(3.1,k));let wing=snap(1.8,k);
            p.wall(x,y-0.7,DECK,a0,b0,h,k);p.slab(x,y-0.7,DECK+h,a0,b0,a,s.seed);p.rooftop(x,y-0.7,DECK+h,a0,b0,s.seed,false);
            let low=(h*0.62).max(0.6);
            p.wall(x-a0*0.5+wing*0.5,y+b0*0.5+0.1,DECK,wing,snap(2.,k),low,Skin{seed:k.seed+1,..k});
            p.slab(x-a0*0.5+wing*0.5,y+b0*0.5+0.1,DECK+low,wing,snap(2.,k),a,s.seed+1);
            hits.push((x,y-0.7,a0,b0,0.,DECK+h));hits.push((x-a0*0.5+wing*0.5,y+b0*0.5+0.1,wing,2.,0.,DECK+low));
        }
    }
    sign
}
/// Files: windowless data vaults with running lights.
pub fn vault(p:&mut Parts,hits:&mut Vec<Hit>,s:&Site){
    let(x,y,h,a)=(s.x,s.y,s.h,s.accent);let k=s.seed;let r=|i:u32|rnd(k.wrapping_mul(17)+i);
    let c=[0x24343f,0x2b3d46,0x1f2f3b][k as usize%3];
    p.cube(x,y,DECK,5.4,5.4,0.12,0x3a4b55,PLAZA).seed(k);
    p.cube(x,y,DECK+0.10,5.1,5.1,0.05,a,NEON).amount(1.6);p.cube(x,y,DECK+0.12,4.98,4.98,0.045,0x1a2a33,MATTE);
    let z=DECK+0.14;let h=h-0.14;
    if h<2.{
        // A chip with legs: small files stay recognisable from above.
        p.cube(x,y,z,4.2,4.2,h,c,DATA).seed(k);p.slab(x,y,z+h,4.2,4.2,a,k);
        p.cube(x,y,z+h+0.06,1.9,1.9,0.1,0x3d525d,METAL);p.cube(x,y,z+h+0.15,1.3,1.3,0.03,a,NEON).amount(1.5);
        for i in 0..5{let q=-1.6+i as f32*0.8;for side in[-1.,1.]{
            p.cube(x+q,y+side*2.4,z-0.05,0.18,0.6,0.1,0xa7bcc4,METAL);p.cube(x+side*2.4,y+q,z-0.05,0.6,0.18,0.1,0xa7bcc4,METAL);
        }}
        hits.push((x,y,4.8,4.8,0.,z+h));return
    }
    match k%3{
        0=>{
            let(w,d)=(3.5+r(1)*0.6,3.5+r(2)*0.6);
            p.cube(x,y,z,w,d,h,c,DATA).seed(k);p.slab(x,y,z+h,w,d,a,k);
            for(i,j)in[(-1.,-1.),(1.,-1.),(-1.,1.),(1.,1.)]{p.cube(x+i*w*0.5,y+j*d*0.5,z,0.07,0.07,h,a,NEON).amount(1.9);}
            for i in 0..3{p.cube(x-w*0.25+i as f32*w*0.25,y,z+h+0.075,w*0.16,d*0.7,0.26,0x31434f,METAL);}
            hits.push((x,y,w,d,0.,z+h));
        }
        1=>{
            let n=(h/1.6).round().clamp(1.,9.);let each=h/n;let(w,d)=(3.9,3.9);
            for i in 0..n as u32{
                let o=if i%2==0{0.}else{0.22};let q=z+i as f32*each;
                p.cube(x,y,q,w-0.5,d-0.5,each,a,GLOW).amount(0.30);
                p.cube(x+o,y-o,q+0.14,w,d,each-0.14,c,DATA).seed(k+i);
            }
            p.slab(x,y,z+h,w,d,a,k);hits.push((x,y,w,d,0.,z+h));
        }
        _=>{
            p.tube(x,y,z,4.1,h,c,DATA).seed(k);
            let mut q=1.16;while q<h-0.4{p.tube(x,y,z+q,4.18,0.05,a,NEON).amount(1.9);q+=1.74;}
            p.tube(x,y,z+h-0.05,4.2,0.05,a,NEON).amount(3.4);p.tube(x,y,z+h,4.18,0.08,0x4c5d69,ROOF).seed(k);
            p.tube(x,y,z+h+0.08,2.2,0.3,0x31434f,CROWN);p.tube(x,y,z+h+0.36,2.26,0.04,a,NEON).amount(1.8);p.tube(x,y,z+h+0.38,2.2,0.05,0x2a3b46,ROOF);
            hits.push((x,y,3.7,3.7,0.,z+h));
        }
    }
}
/// Items untouched for half a year: dark windows, stained walls and ivy.
pub fn relic(p:&mut Parts,hits:&mut Vec<Hit>,s:&Site){
    let(x,y,h)=(s.x,s.y,s.h);let k=s.seed;let r=|i:u32|rnd(k.wrapping_mul(23)+i);
    let skin=Skin{c:[0x9a8b78,0x8d8274,0xa39480][k as usize%3],kind:OLD,style:0,seed:k,lit:0.16};
    let(w,d)=(snap(4.1+r(1)*0.8,skin),snap(3.9+r(2)*0.8,skin));
    p.cube(x,y,DECK,w,d,h,skin.c,OLD).seed(k).amount(skin.lit);
    p.slab(x,y,DECK+h,w,d,s.accent,k);hits.push((x,y,w,d,0.,DECK+h));
    if h>3.4{
        let q=snap(w*0.5,skin);let low=h*(0.42+r(3)*0.3);
        p.cube(x+w*0.5+0.3,y+d*0.2,DECK,1.12,snap(d*0.5,skin),low,skin.c,OLD).seed(k+1).amount(0.1);
        p.cube(x+w*0.5+0.3,y+d*0.2,DECK+low,1.2,snap(d*0.5,skin)+0.08,0.08,0x6f675c,ROOF).seed(k);
        p.cube(x-w*0.2,y-d*0.2,DECK+h+0.07,q*0.7,q*0.6,0.36,0x7b7064,OLD).amount(0.);
        p.tube(x+w*0.26,y-d*0.22,DECK+h+0.2,0.7,0.62,0x8a5236,METAL).seed(k);
        p.tube(x+w*0.26,y-d*0.22,DECK+h+0.82,0.76,0.24,0x6a3f2b,METAL).taper(0.95);
    }
    // Bushes spill over the roof edge. The ivy below them is part of the wall surface.
    for j in 0..20u32{
        let u=r(j*5+10)-0.5;let low=j%4==0;let q=0.46+r(j+90)*0.42;
        let z=if low{DECK-0.1}else{DECK+h-0.34+r(j+60)*0.2};let tall=if low{0.7}else{0.5};
        let green=[0x4a7236,0x3c6534,0x5f7a38][j as usize%3];
        let(dx,dy)=match j%4{0|1=>(u*w,d*0.5),2=>(w*0.5,u*d),_=>(u*w,-d*0.5)};
        p.leaf(x+dx,y+dy,z,q,q*tall,green,k+j);
    }
    for j in 0..6u32{let(u,v)=(r(j+120)-0.5,r(j+130)-0.5);p.leaf(x+u*w*0.8,y+v*d*0.8,DECK+h+0.05,0.4+r(j)*0.4,0.4+r(j+1)*0.4,0x55803c,k+j);}
}
/// Caches and tool data: a furnace tower with a hall, chimneys, pipes and containers.
pub fn factory(p:&mut Parts,hits:&mut Vec<Hit>,vents:&mut Vec<Vent>,s:&Site){
    let(x,y,h,a)=(s.x,s.y,s.h,s.accent);let k=s.seed;
    let(px,py)=(x+1.24,y+0.05);let(w,d)=(4.8,4.8);
    let brick=Skin{c:[0xa4512c,0xb05a30,0x964a2b][k as usize%3],kind:BRICK,style:0,seed:k,lit:1.};
    p.wall(px,py,DECK,w,d,h,brick);p.slab(px,py,DECK+h,w,d,a,k);hits.push((px,py,w,d,0.,DECK+h));
    let mut z=FLOOR*5.;while z<h-1.2{p.cube(px,py,DECK+z-0.06,w+0.12,d+0.12,0.12,0x6d3a26,MATTE);z+=FLOOR*5.;}
    for(i,j)in[(-1.,-1.),(1.,-1.),(-1.,1.),(1.,1.)]{p.cube(px+i*w*0.5,py+j*d*0.5,DECK,0.2,0.2,h-0.08,0x7b4029,MATTE);}
    for i in 0..3u32{
        let vx=px-1.5+i as f32*1.5;
        p.cube(vx,py-1.2,DECK+h+0.07,0.9,1.2,0.4,0x5a6472,METAL);p.cube(vx,py-1.2,DECK+h+0.46,0.66,0.94,0.04,0xff8a2c,GLOW).amount(2.2);
    }
    p.tube(px+1.2,py+1.2,DECK+h+0.07,1.3,0.9,0x7c8794,METAL).seed(k);p.tube(px+1.2,py+1.2,DECK+h+0.97,1.36,0.3,0x5d6875,METAL).taper(0.9);
    p.cube(px-1.1,py+1.3,DECK+h+0.07,1.7,1.1,0.5,0x6a7480,CROWN).seed(k);
    // Hall with a saw-tooth roof.
    let hall=(h*0.4).clamp(0.45,2.32);let teeth=(h*0.3).min(0.48);let(hx,hy)=(x-2.95,y+1.25);
    p.cube(hx,hy,DECK,2.4,4.8,hall,0x9b5336,BRICK).style(1).seed(k+3).amount(1.7);
    for j in 0..4{
        let ty=hy-1.8+j as f32*1.2;
        p.cube(hx,ty+0.3,DECK+hall,2.4,0.07,teeth,0xffb45e,GLOW).amount(0.9);
        p.cube(hx,ty-0.06,DECK+hall+teeth*0.42,0.82,2.44,0.06,0x55616f,ROOF).tilt(-0.56*teeth/0.48).yaw(std::f32::consts::FRAC_PI_2);
    }
    hits.push((hx,hy,2.4,4.8,0.,DECK+hall+teeth));
    for(i,(cx,cy,f,q))in[(x-3.75,y-2.55,0.74,0.86),(x-2.35,y-2.95,0.92,0.8)].into_iter().enumerate(){
        let top=h*f;
        p.tube(cx,cy,DECK,q*1.35,0.4,0x5f5a58,MATTE);
        p.tube(cx,cy,DECK+0.1,q,top,0xd9d2c8,STACK).taper(0.26).seed(k+i as u32);
        p.tube(cx,cy,DECK+top+0.06,q*0.84,0.12,0x3a3430,METAL);
        p.tube(cx,cy,DECK+top+0.12,q*0.6,0.07,0xff7a22,GLOW).amount(1.8);
        for t in[0.,2.09,4.19f32]{p.cube(cx+q*0.42*t.cos(),cy+q*0.42*t.sin(),DECK+top-0.1,0.07,0.07,0.07,0xff3b2a,NEON).amount(7.).style(1);}
        vents.push([cx,cy,DECK+top+0.2,q]);hits.push((cx,cy,q,q,0.,DECK+top));
    }
    // Pipes, tanks and a yard of containers.
    let bridge=(hall+0.25).min(h*0.8);
    for j in 0..2{p.tube(x-1.4,y+0.2+j as f32*0.5,DECK+bridge-0.55,0.17,1.3,0xa9b2bd,METAL).tilt(std::f32::consts::FRAC_PI_2);}
    for(i,q)in[0.95,0.8,0.95].into_iter().enumerate(){
        let tx=x-3.9+i as f32*1.1;let tall=(0.9+0.2*(i%2)as f32).min(h*0.6);
        p.tube(tx,y+4.22,DECK,q,tall,0xb9c2cc,METAL).seed(k+i as u32);
        p.tube(tx,y+4.22,DECK+tall,q,0.18,0x8d98a5,METAL).taper(0.7);
    }
    for j in 0..10u32{
        let c=[0xd2622a,0x3a7fa8,0xc9a23a,0x8f3b2c,0x4f8a5a,0xb8bec6][(k+j*7)as usize%6];
        let(row,col)=(j%5,j/5);if j>=5&&rnd(k+j)<0.4{continue}
        p.cube(x-0.35+row as f32*1.08,y+3.55+(j%2)as f32*0.06,DECK+col as f32*0.4,0.96,0.42,0.4,c,METAL).style(1).seed(k+j);
        if rnd(k+j+40)<0.6{p.cube(x-0.3+row as f32*1.08,y+4.28,DECK,0.96,0.42,0.4,[0x8f3b2c,0x3a7fa8,0xd2622a][j as usize%3],METAL).style(1).seed(k+j);}
    }
    p.cube(x+1.2,y-3.55,DECK,5.2,1.5,(h*0.3).clamp(0.6,1.4),0x8a5a46,BRICK).style(1).seed(k+8).amount(1.4);
    p.cube(x+1.2,y-3.55,DECK+(h*0.3).clamp(0.6,1.4),5.3,1.6,0.08,0x5a6370,ROOF).seed(k);
}
/// Low companions around a tower. They belong to the same item.
pub fn annexes(p:&mut Parts,hits:&mut Vec<Hit>,s:&Site,open:bool){
    for j in 0..3u32{
        if j==2&&open{continue}
        let(dx,dy,w,d)=match j{0=>(3.55,-2.6,1.9,3.1),1=>(3.55,1.2,1.9,2.9),_=>(-1.9,3.65,5.0,1.7)};
        let k=Skin{c:[0x8e8072,0x6b8494,0x93a3a8,0x7f8794][(s.seed+j)as usize&3],kind:HOME,style:(s.seed+j)%3,seed:s.seed+j*9+1,lit:1.1};
        let(w,d)=(snap(w,k),snap(d,k));
        let t=(s.h*(0.07+0.42*rnd(s.seed+j+41))).clamp(0.0,6.4);let floors=(t/FLOOR).floor().max(1.);let h=floors*FLOOR+0.1;
        let(x,y)=(s.x+dx,s.y+dy);
        p.cube(x,y,DECK,w,d,h,k.c,HOME).style(k.style).seed(k.seed).amount(k.lit);
        p.cube(x,y,DECK+h,w+0.08,d+0.08,0.09,0x5a6879,ROOF).seed(s.seed+j);
        if floors>3.{p.rooftop(x,y,DECK+h,w,d,s.seed+j*3,false)}
        else{p.cube(x+0.2,y-0.3,DECK+h+0.08,0.5,0.4,0.2,0x8794a3,METAL);}
        hits.push((x,y,w,d,0.,DECK+h));
    }
}
/// Scenery without data: apartments, parks and squares, always lower and dimmer.
pub fn quarter(p:&mut Parts,x:f32,y:f32,seed:u32,rise:f32){
    match seed%9{
        0|4=>{park(p,x,y,seed,1.);return}
        7=>{
            // Football pitch.
            p.cube(x,y,DECK-0.02,9.3,9.3,0.04,0x46555f,PLAZA).seed(seed);
            p.cube(x,y,DECK+0.01,8.2,5.4,0.03,0x4f9a45,GRASS).style(1).seed(seed);
            for(i,j)in[(-1.,-1.),(1.,-1.),(-1.,1.),(1.,1.)]{
                p.tube(x+i*4.3,y+j*3.,DECK,0.09,2.1,0x9aa4b0,METAL);
                p.cube(x+i*4.3,y+j*2.95,DECK+2.05,0.5,0.1,0.26,0xeaf4ff,NEON).amount(5.).style(2);
                p.sprite(air::SOFT,x+i*4.3,y+j*2.9,DECK+2.2,2.2,2.2,0xd8ecff,0.5).style(2);
            }
            for j in 0..10{p.tree(x-4.3+j as f32*0.95,y+if j%2==0{4.}else{-4.},0.7+rnd(seed+j)*0.4,seed+j);}
            return
        }
        _=>()
    }
    let r=|i:u32|rnd(seed.wrapping_mul(11)+i);
    for j in 0..4u32{
        let(dx,dy)=(if j<2{-2.35}else{2.35},if j%2==0{-2.35}else{2.35});
        let k=Skin{c:[0x7d7369,0x6e6a6c,0x83776a,0x5f656f,0x786a62][(seed+j*3)as usize%5],kind:DECOR,style:(seed+j)%3,seed:seed+j*5,lit:0.62};
        let(w,d)=(snap(2.6+r(j)*1.2,k),snap(2.2+r(j+4)*1.5,k));
        let h=((1.+(r(j+8)*4.2).floor())*FLOOR*rise).max(0.02);
        p.cube(x+dx,y+dy,DECK,w,d,h,k.c,DECOR).style(k.style).seed(k.seed).amount(k.lit);
        p.cube(x+dx,y+dy,DECK+h,w+0.08,d+0.08,0.08,[0x47505e,0x554d4a,0x3f4a58][(seed+j)as usize%3],ROOF).seed(seed+j);
        if r(j+12)<0.6{p.cube(x+dx-0.4,y+dy+0.2,DECK+h+0.07,0.5,0.5,0.22,0x5d6875,METAL);}
        if r(j+16)<0.3{p.tube(x+dx+0.5,y+dy-0.3,DECK+h+0.07,0.4,0.42,0x7c6a5a,METAL);}
    }
    for j in 0..9u32{
        let t=r(j+30);let(dx,dy)=match j%4{0=>(-4.5,(t-0.5)*9.),1=>((t-0.5)*9.,-4.5),2=>((t-0.5)*8.,0.),_=>(4.5,(t-0.5)*9.)};
        p.tree(x+dx,y+dy,0.6+0.5*r(j+44),seed+j*3);
    }
}
/// Park with a pond. `grow` plays its construction after a demolition.
pub fn park(p:&mut Parts,x:f32,y:f32,seed:u32,grow:f32){
    let ease=|t:f32|{let t=t.clamp(0.,1.);1.+2.2*(t-1.).powi(3)+1.2*(t-1.).powi(2)};
    let r=|i:u32|rnd(seed.wrapping_mul(19)+i);
    p.cube(x,y,DECK-0.01,9.5,9.5,0.045,0x5c9a44,GRASS).seed(seed).rest[3]=if grow<1.{1.+grow}else{0.};
    let path=ease((grow-0.12)*2.4);
    if path>0.05{
        let(cx,cy)=(x+0.3,y-0.2);
        for(i,j)in[(1.,0.),(0.,1.)]{p.cube(x,y,DECK+0.025,0.55+i*8.9*path,0.55+j*8.9*path,0.022,0xb9a582,PLAZA).seed(seed);}
        p.tube(cx,cy,DECK+0.03,6.1*path,0.026,0xb9a582,PLAZA);
        p.tube(cx,cy,DECK+0.04,5.1*path,0.03,0x68a84c,GRASS).seed(seed+1);
        p.tube(cx,cy,DECK+0.05,3.7*path,0.04,0xa8a090,PLAZA);
        p.tube(cx,cy,DECK+0.06,3.4*path,0.045,0x2f8fb0,POOL).style(1).seed(seed);
        if path>0.9{
            p.tube(cx,cy,DECK+0.08,0.5,0.16,0xb8b0a0,MATTE);
            for j in 0..4{let t=j as f32*1.571+0.6;let(u,v)=(2.75*t.cos(),2.75*t.sin());
                p.tube(cx+u,cy+v,DECK,0.05,0.52,0x2a3442,METAL);p.cube(cx+u,cy+v,DECK+0.52,0.12,0.12,0.12,0xffd08a,NEON).amount(6.).style(2);
                p.sprite(air::SOFT,cx+u,cy+v,DECK+0.58,1.5,1.5,0xffb65c,0.42).style(2);
            }
        }
    }
    for j in 0..34u32{
        let t=r(j)*std::f32::consts::TAU;let far=3.15+r(j+50)*1.9;
        let(u,v)=((far*t.cos()*1.25).clamp(-4.4,4.4),(far*t.sin()*1.25).clamp(-4.4,4.4));
        if u.abs()<0.5||v.abs()<0.5{continue}
        let k=ease((grow*1.9-0.35-far*0.12-r(j+90)*0.25)*2.6);
        if j%6==5{p.leaf(x+u,y+v,DECK,0.42*k.max(0.),0.3*k.max(0.),[0xd97fa6,0xe0b04a,0xb57fd0][j as usize%3],seed+j);}
        else{p.tree(x+u,y+v,(0.66+0.52*r(j+70))*k,seed+j*7);}
    }
}
