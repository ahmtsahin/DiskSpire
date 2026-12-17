//! Perspective camera that orbits a point on the street plane.
//!
//! The displayed frame is x = right, y = towards the viewer, z = up. `zoom` is the
//! number of virtual pixels per unit at the focus point and `pitch` is the sine of
//! the camera elevation, so the rest of the app can keep thinking in map terms.
use crate::draw::Pt;
pub type V3=[f32;3];
/// Focal length in virtual pixels. A long lens keeps tower heights comparable.
pub const LENS:f32=1720.;
pub const HOME_ZOOM:f32=21.5;
pub const HOME_PITCH:f32=0.56;
pub const HOME_ANGLE:f32=0.44;
const NEAR:f32=1.5;
const FAR:f32=2400.;
pub fn dot(a:V3,b:V3)->f32{a[0]*b[0]+a[1]*b[1]+a[2]*b[2]}
pub fn cross(a:V3,b:V3)->V3{[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]}
pub fn unit(a:V3)->V3{let k=dot(a,a).sqrt().max(1e-6);[a[0]/k,a[1]/k,a[2]/k]}
#[derive(Clone,Copy)]
pub struct Camera{
    pub x:f32,pub y:f32,pub zoom:f32,pub angle:f32,pub pitch:f32,pub cx:f32,pub cy:f32
}
impl Default for Camera{
    fn default()->Self{Self{x:0.,y:0.,zoom:HOME_ZOOM,angle:HOME_ANGLE,pitch:HOME_PITCH,cx:880.,cy:590.}}
}
/// Everything the per-frame culling needs, computed once.
pub struct Lens{right:V3,up:V3,back:V3,origin:V3,dist:f32,planes:[(f32,f32);4]}
impl Camera{
    /// Screen right, screen up and the direction from the focus to the viewer.
    pub fn axes(self)->[V3;3]{
        let(s,c)=self.angle.sin_cos();let p=self.pitch;let q=(1.-p*p).max(0.).sqrt();
        [[c,-s,0.],[-s*p,-c*p,q],[s*q,c*q,p]]
    }
    pub fn distance(self)->f32{LENS/self.zoom}
    pub fn eye(self)->V3{
        let b=self.axes()[2];let d=self.distance();[self.x+b[0]*d,self.y+b[1]*d,b[2]*d]
    }
    pub fn project(self,x:f32,y:f32,z:f32)->Pt{
        let[r,u,b]=self.axes();let d=[x-self.x,y-self.y,z];
        let w=(self.distance()-dot(d,b)).max(0.5);
        (self.cx+LENS*dot(d,r)/w,self.cy-LENS*dot(d,u)/w)
    }
    /// View ray through a screen point, scaled to advance one unit along the view axis.
    pub fn ray(self,p:Pt)->V3{
        let[r,u,b]=self.axes();let(i,j)=((p.0-self.cx)/LENS,(p.1-self.cy)/LENS);
        std::array::from_fn(|k|r[k]*i-u[k]*j-b[k])
    }
    pub fn ground(self,p:Pt)->Pt{
        let e=self.eye();let d=self.ray(p);
        let t=if d[2]< -0.03{-e[2]/d[2]}else{e[2]/0.03};
        (e[0]+d[0]*t,e[1]+d[1]*t)
    }
    pub fn lens(self,w:f32,h:f32)->Lens{
        let[right,up,back]=self.axes();
        let plane=|near:f32|{let k=(LENS*LENS+near*near).sqrt();(LENS/k,near/k)};
        Lens{right,up,back,origin:[self.x,self.y,0.],dist:self.distance(),
            planes:[plane(self.cx),plane(w-self.cx),plane(self.cy),plane(h-self.cy)]}
    }
    /// World to clip space, column major, with the focus point at (cx, cy).
    pub fn matrix(self,w:f32,h:f32)->[[f32;4];4]{
        let[r,u,b]=self.axes();let d=self.distance();
        let l=self.clip_lens(w,h);let k=FAR/(FAR-NEAR);
        // Each row is a linear function of (x, y, z, 1).
        let at=[self.x,self.y,0.];
        let lin=|a:V3|[a[0],a[1],a[2],-dot(a,at)];
        let(rx,ry,rb)=(lin(r),lin(u),lin(b));
        let depth:[f32;4]=std::array::from_fn(|i|if i==3{d-rb[3]}else{-rb[i]});
        let x:[f32;4]=std::array::from_fn(|i|rx[i]*l[0]+depth[i]*l[2]);
        let y:[f32;4]=std::array::from_fn(|i|ry[i]*l[1]+depth[i]*l[3]);
        let z:[f32;4]=std::array::from_fn(|i|depth[i]*k-if i==3{k*NEAR}else{0.});
        std::array::from_fn(|c|[x[c],y[c],z[c],depth[c]])
    }
    pub fn clip_lens(self,w:f32,h:f32)->[f32;4]{[2.*LENS/w,2.*LENS/h,2.*self.cx/w-1.,1.-2.*self.cy/h]}
    pub fn clip_depth()->[f32;2]{[FAR/(FAR-NEAR),NEAR]}
}
impl Lens{
    /// Distance along the view axis.
    pub fn depth(&self,p:V3)->f32{
        self.dist-dot([p[0]-self.origin[0],p[1]-self.origin[1],p[2]-self.origin[2]],self.back)
    }
    pub fn sees(&self,p:V3,r:f32)->bool{
        let d=[p[0]-self.origin[0],p[1]-self.origin[1],p[2]-self.origin[2]];
        let(x,y,w)=(dot(d,self.right),dot(d,self.up),self.dist-dot(d,self.back));
        let[a,b,c,e]=self.planes;
        w> -r&&x*a.0+w*a.1> -r&&w*b.1-x*b.0> -r&&w*c.1-y*c.0> -r&&w*e.1+y*e.0> -r
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    use crate::{city::{grid,LIMIT},draw::{H,W}};
    #[test]fn ground_inverts_projection(){
        let mut checked=0;
        for angle in [0.44,1.9,-2.4]{for pitch in [0.34,0.56,0.94]{
            let c=Camera{angle,pitch,x:7.,y:-4.,..Default::default()};let lens=c.lens(W,H);
            for n in 0..LIMIT{
                let(x,y)=grid(n);
                if !lens.sees([x,y,0.],0.){continue}
                let(a,b)=c.ground(c.project(x,y,0.));checked+=1;
                assert!((a-x).abs()+(b-y).abs()<0.02,"{x} {y} -> {a} {b}");
            }
        }}
        assert!(checked>200);
    }
    #[test]fn matrix_matches_projection(){
        let c=Camera{angle:1.1,x:5.,y:9.,..Default::default()};let m=c.matrix(W,H);
        for p in [[0.,0.,0.],[12.,-8.,14.],[-20.,3.,2.]]{
            let clip:[f32;4]=std::array::from_fn(|r|m[0][r]*p[0]+m[1][r]*p[1]+m[2][r]*p[2]+m[3][r]);
            let(x,y)=c.project(p[0],p[1],p[2]);
            assert!(((clip[0]/clip[3]*0.5+0.5)*W-x).abs()<0.05);
            assert!(((0.5-clip[1]/clip[3]*0.5)*H-y).abs()<0.05);
            assert!((0.0..1.0).contains(&(clip[2]/clip[3])));
        }
    }
}
