//! Demolition preview. Everything is a closed-form function of the elapsed time, so the
//! effect can be looped, scrubbed and exported without keeping simulation state.
use crate::{city::{rnd,smooth},parts::*};
use std::f32::consts::TAU;
/// Cracks spread before the first piece lets go.
pub const CHARGE:f32=0.95;
/// Time the break front needs to cross the building.
pub const FALL:f32=2.5;
/// The park starts growing under the dust.
pub const BIRTH:f32=3.35;
/// The park is complete. Fireflies keep moving afterwards.
pub const LENGTH:f32=6.3;
/// Fragments drift right, away from the viewer and up.
const WIND:[f32;3]=[0.66,-0.56,0.60];
pub struct Burst{pub x:f32,pub y:f32,pub h:f32,pub t:f32,pub seed:u32,
    /// Fragment size. Larger when many buildings fall at once.
    pub grain:f32,pub crowd:bool}
#[derive(Clone,Copy)]
pub struct Fire{pub at:[f32;3],pub radius:f32,pub power:f32}
impl Burst{
    /// Height of the break front while it moves down the building.
    pub fn front(&self)->f32{self.h*(1.-smooth((self.t-CHARGE)/FALL))}
    fn release(&self,c:[f32;3],n:u32)->f32{
        let top=1.-(c[2]/self.h.max(0.5)).clamp(0.,1.);
        let lee=0.5-((c[0]-self.x)*WIND[0]+(c[1]-self.y)*WIND[1])/8.5;
        CHARGE+FALL*(top*0.74+lee.clamp(0.,1.)*0.17+rnd(n)*0.13)
    }
    fn lean(&self)->f32{0.24*smooth((self.t-CHARGE*0.7)/2.6)}
    /// Moves one piece from its rest position. Returns false when it has burnt out.
    fn fly(&self,b:&mut Block,n:u32)->bool{
        let mut c=[b.base[0],b.base[1],b.base[2]+b.dim[2]*0.5];
        let gone=self.t-self.release(c,n);let r=|i:u32|rnd(n.wrapping_mul(5)+i);
        let hinge=self.h*0.42;
        if c[2]>hinge{
            let a=self.lean();let(s,q)=a.sin_cos();let(u,v)=(c[0]-self.x,c[2]-hinge);
            c[0]=self.x+u*q+v*s;c[2]=hinge-u*s+v*q;b.rot[0]+=a;
        }
        let mut size=1.;
        if gone<0.{
            // Glow and tremble shortly before letting go.
            let near=smooth(1.+gone/0.75);b.rest[3]=(0.35+0.6*near).min(0.95);
            let k=near*0.035;c[0]+=k*(self.t*61.+r(1)*9.).sin();c[1]+=k*(self.t*53.+r(2)*9.).cos();
        }else{
            let a=gone;let out=[c[0]-self.x+(r(3)-0.5)*2.,c[1]-self.y+(r(4)-0.5)*2.];
            let k=1.-(-2.2*a).exp();let light=r(5)<0.64;
            let life=if light{1.2+1.5*r(6)}else{1.7+0.9*r(6)};
            if a>life{return false}
            if light{
                let v=0.75+1.5*r(7);let d=(a*0.7+a*a*0.95)*v;
                let swirl=0.42*a;let p=r(8)*TAU;
                c[0]+=WIND[0]*d*2.1+out[0]*k*0.42+swirl*(p+a*3.1+c[2]*0.7).sin();
                c[1]+=WIND[1]*d*2.1+out[1]*k*0.42+swirl*(p*1.7+a*2.7+c[2]*0.5).cos();
                c[2]+=WIND[2]*d*2.+swirl*(p*2.3+a*2.3).sin();
                size=(1.-smooth((a-0.2)/(life-0.2))).powf(0.8);
            }else{
                let v=1.2+2.6*r(7);
                c[0]+=(out[0]*0.5+WIND[0]*1.1)*k*v*0.62;c[1]+=(out[1]*0.5+WIND[1]*0.7)*k*v*0.62;
                let floor=DECK+b.dim[2]*0.5;let(z0,up,g)=(c[2],0.6+2.4*r(8),11.5);
                let hit=(up+(up*up+2.*g*(z0-floor).max(0.)).sqrt())/g;
                c[2]=if a<hit{z0+up*a-g*0.5*a*a}else{
                    let(q,b)=(a-hit,(g*hit-up)*0.26);floor+(b*q-g*0.5*q*q).max(0.)
                };
                size=1.-smooth((a-life+0.75)/0.75);
            }
            b.rot[0]+=a*(r(9)-0.5)*9.;b.rot[1]+=a*(r(10)-0.5)*8.;
            b.rest[3]=1.+(1.15*(-1.35*a).exp())*(0.55+0.45*r(11));
        }
        if size<0.02{return false}
        for v in &mut b.dim[..3]{*v*=size}
        b.base[0]=c[0];b.base[1]=c[1];b.base[2]=c[2]-b.dim[2]*0.5;true
    }
    /// Splits the intact building into facade-aligned pieces and moves each of them.
    pub fn shatter(&self,src:&Parts,out:&mut Parts){
        let fade=1.-smooth(self.t/0.7);
        for a in &src.air{let mut a=*a;a.color[3]*=fade;if a.color[3]>0.01{out.air.push(a)}}
        if self.t<CHARGE{
            let heat=0.02+0.5*smooth(self.t/CHARGE);
            for (from,to) in [(&src.cube,&mut out.cube),(&src.tube,&mut out.tube)]{
                for b in from{let mut b=*b;b.rest[3]=heat;to.push(b)}
            }
        }else if self.t<CHARGE+FALL+2.8{
            let mut n=self.seed.wrapping_mul(977);
            for b in &src.cube{self.split(b,false,&mut n,out)}
            for b in &src.tube{self.split(b,true,&mut n,out)}
        }
        let leaf=1.-smooth((self.t-0.3)/1.1);
        if leaf>0.02{for b in &src.leaf{let mut b=*b;for v in &mut b.dim[..3]{*v*=leaf}b.rest[3]=0.4*(1.-leaf);out.leaf.push(b)}}
    }
    fn split(&self,b:&Block,round:bool,n:&mut u32,out:&mut Parts){
        let[w,d,h,_]=b.dim;let g=self.grain;
        let cells=|v:f32|(v/g).round().clamp(1.,40.)as u32;
        // Slim round parts stay round and only break along their length.
        let slim=round&&w<1.6;
        let(nx,ny,nz)=if slim{(1,1,cells(h*0.6))}else{(cells(w),cells(d),cells(h))};
        let(cw,cd,ch)=(w/nx as f32,d/ny as f32,h/nz as f32);
        let(s,c)=b.rot[1].sin_cos();let(st,ct)=b.rot[0].sin_cos();let flat=b.rot[0]!=0.;
        let outside=|i:i32,j:i32|{
            let(u,v)=((i as f32+0.5)/nx as f32*2.-1.,(j as f32+0.5)/ny as f32*2.-1.);u*u+v*v>1.06
        };
        for k in 0..nz{for j in 0..ny{for i in 0..nx{
            *n=n.wrapping_add(1);
            if round&&!slim&&outside(i as i32,j as i32){continue}
            let mut p=*b;
            let z=k as f32*ch;let squeeze=1.-b.rot[2]*(z+ch*0.5)/h;
            let(u,v)=((i as f32+0.5)*cw-w*0.5,(j as f32+0.5)*cd-d*0.5);
            let(us,vs)=(u*squeeze,v*squeeze);
            p.dim[0]=cw*squeeze;p.dim[1]=cd*squeeze;p.dim[2]=ch;p.rot[2]=0.;
            if flat{
                // Pipes and panels are tilted around their own centre.
                let(lx,lz)=(us*ct+(z+ch*0.5-h*0.5)*st,(z+ch*0.5-h*0.5)*ct-us*st);
                p.base[0]=b.base[0]+lx*c-vs*s;p.base[1]=b.base[1]+lx*s+vs*c;p.base[2]=b.base[2]+h*0.5+lz-ch*0.5;
            }else{
                p.base[0]=b.base[0]+us*c-vs*s;p.base[1]=b.base[1]+us*s+vs*c;p.base[2]=b.base[2]+z;
            }
            p.rest[0]=b.rest[0]+u;p.rest[1]=b.rest[1]+v;p.rest[2]=b.rest[2]+z;
            if !slim{
                let edge=|di:i32,dj:i32|if round{outside(i as i32+di,j as i32+dj)}else{
                    let(a,b)=(i as i32+di,j as i32+dj);a<0||b<0||a>=nx as i32||b>=ny as i32
                };
                let faces=[edge(1,0),edge(-1,0),edge(0,1),edge(0,-1),k+1==nz,k==0];
                let mask=faces.iter().enumerate().map(|(i,&f)|(f as u32)<<i).sum::<u32>();
                p.rot[3]=b.rot[3]%8.+(mask*8)as f32;
            }
            if self.fly(&mut p,*n){if slim{out.tube.push(p)}else{out.cube.push(p)}}
        }}}
    }
    /// Dust, sparks, shock wave and, later, the light over the new park.
    pub fn sprites(&self,out:&mut Parts){
        let(x,y,t)=(self.x,self.y,self.t);let r=|i:u32|rnd(self.seed.wrapping_mul(3)+i*7);
        let fixed=|b:&mut Block|{b.style(3);};
        let many=|a:u32,b:u32|if self.crowd{b}else{a};
        for j in 0..many(58,9){
            let a=t-(CHARGE+0.05+2.5*r(j));if !(0.0..3.2).contains(&a){continue}
            let q=TAU*r(j+200);let d=1.7+4.4*(1.-(-0.9*a).exp())*(0.6+0.6*r(j+300));let size=2.1+2.*a;
            let alpha=0.78*smooth(a*3.4)*(1.-a/3.2).powf(1.4);
            let b=out.sprite(air::PUFF,x+d*q.cos(),y+d*q.sin(),0.5+a*0.75*r(j+400),size,size*0.86,[0xb39a82,0x9c8d80,0xc4a88a][j as usize%3],alpha);
            b.seed(j*37+self.seed);b.rest[3]=a;fixed(b);
        }
        // Smoke pulled off the break front by the wind.
        for j in 0..many(40,6){
            let born=CHARGE+FALL*r(j+500)*0.95;let a=t-born;if !(0.0..2.6).contains(&a){continue}
            let z=self.h*(1.-smooth((born-CHARGE)/FALL));let size=1.6+2.2*a;
            let d=a*2.4+a*a*0.5;
            let b=out.sprite(air::PUFF,x+(r(j+510)-0.5)*3.+WIND[0]*d*1.5,y+(r(j+520)-0.5)*3.+WIND[1]*d*1.5,z+d*0.85,size,size,0x5b4a44,0.40*smooth(a*4.)*(1.-a/2.6));
            b.seed(j*53+9);b.rest[3]=a;fixed(b);
        }
        for j in 0..many(300,26){
            let born=CHARGE-0.15+(FALL+0.3)*r(j+600);let a=t-born;let life=0.7+1.6*r(j+610);if !(0.0..life).contains(&a){continue}
            let z=self.h*(1.-smooth((born-CHARGE)/FALL));let v=1.4+3.2*r(j+620);let p=TAU*r(j+630);
            let d=a*v+a*a*0.8;let sway=0.5*a;
            let(px,py,pz)=(x+(r(j+640)-0.5)*4.6+WIND[0]*d+sway*(p+a*5.).sin(),y+(r(j+650)-0.5)*4.6+WIND[1]*d+sway*(p*2.+a*4.).cos(),z+d*(0.35+0.6*r(j+660))+sway*(p*3.+a*6.).sin());
            let size=0.14+0.2*r(j+670);
            let b=out.sprite(air::SOFT,px,py,pz,size,size,[0xff7a1f,0xffa53a,0xff5312][j as usize%3],22.*(1.-a/life)*(0.6+0.4*(a*31.+p).sin()));fixed(b);
        }
        let blast=t-CHARGE;
        if (0.0..1.3).contains(&blast){
            let q=3.+26.*(1.-(-1.9*blast).exp());
            let b=out.sprite(air::RING,x,y,0.16,q,q,0xffa24a,1.7*(1.-blast/1.3).powi(2));fixed(b);
        }
        let power=self.fire().power;
        if power>0.01{
            let z=self.front();let k=if self.crowd{0.5}else{1.};
            let b=out.sprite(air::SOFT,x+1.2,y-0.6,z+0.8,12.,11.,0xff6a14,0.26*power*k);fixed(b);
            let b=out.sprite(air::SOFT,x+0.6,y-0.2,z+0.3,4.8,4.4,0xff9a3a,0.55*power*k);fixed(b);
        }
        let g=t-BIRTH;
        if g>0.{
            if g<1.5{let q=1.5+13.*smooth(g/1.5);let b=out.sprite(air::RING,x,y,0.2,q,q,0x46ffb4,1.9*(1.-g/1.5));fixed(b);}
            let beam=smooth(g*2.2)*(1.-smooth((g-0.8)/1.9));
            if beam>0.01{
                let b=out.sprite(air::SHAFT,x,y,0.1,7.6,15.,0x2fffa8,0.34*beam);fixed(b);
                let b=out.sprite(air::SHAFT,x,y,0.1,3.2,19.,0x8dffd0,0.36*beam);fixed(b);
            }
            for j in 0..many(64,10){
                let life=3.2+2.4*r(j+700);let f=((g+r(j+710)*life)/life).fract();let p=TAU*r(j+720);
                let d=1.+3.6*r(j+730);let z=0.3+f*(3.2+2.6*r(j+740));
                let blink=(0.55+0.45*(t*(3.+2.*r(j+750))+p).sin())*smooth(f*6.)*(1.-f)*smooth(g*1.5);
                let b=out.sprite(air::SOFT,x+d*(p+f*1.6).cos(),y+d*(p+f*1.6).sin(),z,0.26,0.26,if j%4==0{0xffd66b}else{0x63ffc0},9.*blink);fixed(b);
            }
        }
    }
    pub fn fire(&self)->Fire{
        let t=self.t;
        let power=if t<CHARGE{0.16*smooth(t/CHARGE)}else{
            let a=t-CHARGE;(0.35+0.65*smooth(a*5.))*(1.-smooth((a-FALL*0.72)/(FALL*0.55)))
        };
        let flicker=0.88+0.12*(t*23.).sin()*(t*37.+1.).sin();
        Fire{at:[self.x+1.6,self.y+1.4,(self.front()*0.8+1.2).max(1.4)],radius:24.,power:power*flicker}
    }
    pub fn growth(&self)->f32{((self.t-BIRTH)/(LENGTH-BIRTH-0.3)).clamp(0.,1.)}
}
/// Small camera tremor while the building breaks, in virtual pixels.
pub fn tremor(t:f32)->(f32,f32){
    let a=t-CHARGE+0.1;if !(0.0..FALL).contains(&a){return(0.,0.)}
    let k=5.5*(-1.5*a).exp()+1.1*(1.-a/FALL);(k*(a*43.).sin(),k*(a*51.+1.).cos())
}
#[cfg(test)]
mod tests{
    use super::*;
    use crate::parts::kind::*;
    fn building()->Parts{
        let mut p=Parts::default();
        p.cube(0.,0.,DECK,4.8,4.8,14.,0x884422,BRICK);p.tube(3.,0.,DECK,0.8,9.,0xffffff,STACK);p.tube(-4.,0.,DECK,3.,4.,0x445566,GLASS);p
    }
    fn burst(t:f32)->Burst{Burst{x:0.,y:0.,h:14.,t,seed:5,grain:0.6,crowd:false}}
    #[test]fn pieces_cover_the_building_then_vanish(){
        let src=building();let mut out=Parts::default();
        burst(CHARGE+0.001).shatter(&src,&mut out);
        let volume:f32=out.cube.iter().map(|b|b.dim[0]*b.dim[1]*b.dim[2]).sum();
        assert!((volume/(4.8*4.8*14.)-1.).abs()<0.12,"{volume}");
        assert!(out.cube.len()+out.tube.len()<4000);
        out.clear();burst(CHARGE+FALL+2.79).shatter(&src,&mut out);assert!(out.len()<60,"{}",out.len());
        out.clear();burst(LENGTH+2.).shatter(&src,&mut out);assert_eq!(out.len(),0);
    }
    #[test]fn effect_is_finite_and_bounded(){
        let src=building();
        for i in 0..90{
            let b=burst(i as f32*0.1);let mut out=Parts::default();b.shatter(&src,&mut out);b.sprites(&mut out);
            for q in out.cube.iter().chain(&out.tube).chain(&out.air){
                assert!(q.base.iter().chain(&q.dim).chain(&q.rest).all(|v|v.is_finite()&&v.abs()<70000.));
                assert!(q.base[2]>-0.5,"below ground at {}",b.t);
            }
            assert!(b.fire().power<=1.01);
        }
        assert_eq!(burst(LENGTH).growth(),1.);assert_eq!(tremor(0.),(0.,0.));
    }
}
