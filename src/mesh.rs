//! The three shared meshes and the tileable noise texture, all generated at start-up.
use bytemuck::{Pod,Zeroable};
use std::f32::consts::TAU;
#[repr(C)]#[derive(Clone,Copy,Pod,Zeroable)]
pub struct Vtx{pub pos:[f32;3],pub uv:[f32;2],pub normal:[f32;3],pub face:f32}
#[derive(Clone,Copy)]
pub struct Range{pub first:u32,pub count:u32,pub base:i32}
pub const NOISE:u32=256;
struct Builder{v:Vec<Vtx>,i:Vec<u16>,out:Vec<Range>,mark:(usize,usize)}
impl Builder{
    fn point(&mut self,pos:[f32;3],uv:[f32;2],normal:[f32;3],face:f32)->u16{
        self.v.push(Vtx{pos,uv,normal,face});(self.v.len()-1-self.mark.0)as u16
    }
    fn close(&mut self){
        self.out.push(Range{first:self.mark.1 as u32,count:(self.i.len()-self.mark.1)as u32,base:self.mark.0 as i32});
        self.mark=(self.v.len(),self.i.len());
    }
}
/// Cube, cylinder and foliage, in that order.
pub fn build(software:bool)->(Vec<Vtx>,Vec<u16>,[Range;3]){
    let mut b=Builder{v:vec![],i:vec![],out:vec![],mark:(0,0)};
    // Cube faces: +x, -x, +y, -y, top, bottom. Walls run left to right, then upwards.
    for face in 0..6{
        let axis=face/2;let side=if face%2==0{0.5}else{-0.5};
        let mut n=[0.;3];n[axis]=side*2.;
        let(u,w)=match axis{0=>(1,2),1=>(0,2),_=>(0,1)};
        let k:Vec<u16>=[(0.,0.),(1.,0.),(1.,1.),(0.,1.)].iter().map(|&(s,t)|{
            let mut p=[0.;3];p[axis]=side;p[u]=s-0.5;p[w]=t-0.5;
            b.point(p,[s,t],n,face as f32)
        }).collect();
        // Keep every face wound counter-clockwise when seen from outside.
        let flip=matches!(face,0|3|4);
        for t in if flip{[0,1,2,0,2,3]}else{[0,2,1,0,3,2]}{b.i.push(k[t])}
    }
    b.close();
    let sides:usize=if software{10}else{18};
    for s in 0..=sides{
        let(y,x)=(TAU*s as f32/sides as f32).sin_cos();
        for t in [0.,1.]{b.point([x*0.5,y*0.5,t-0.5],[s as f32/sides as f32,t],[x,y,0.],6.);}
    }
    for s in 0..sides as u16{let k=s*2;b.i.extend([k,k+2,k+3,k,k+3,k+1]);}
    let hub=b.point([0.,0.,0.5],[0.5,0.5],[0.,0.,1.],4.);
    for s in 0..=sides{
        let(y,x)=(TAU*s as f32/sides as f32).sin_cos();
        b.point([x*0.5,y*0.5,0.5],[x*0.5+0.5,y*0.5+0.5],[0.,0.,1.],4.);
    }
    for s in 0..sides as u16{b.i.extend([hub,hub+1+s,hub+2+s]);}
    b.close();
    sphere(&mut b,software);b.close();
    (b.v,b.i,[b.out[0],b.out[1],b.out[2]])
}
/// Once-subdivided icosahedron with a slightly uneven radius, used for foliage.
fn sphere(b:&mut Builder,software:bool){
    let g=(1.+5f32.sqrt())*0.5;
    let mut p:Vec<[f32;3]>=vec![];
    for (i,j) in [(1.,g),(-1.,g),(1.,-g),(-1.,-g)]{p.extend([[i,j,0.],[0.,i,j],[j,0.,i]]);}
    let near=|a:[f32;3],c:[f32;3]|(0..3).map(|k|(a[k]-c[k]).powi(2)).sum::<f32>()<4.01;
    let mut faces=vec![];
    for i in 0..12{for j in i+1..12{for k in j+1..12{
        if near(p[i],p[j])&&near(p[j],p[k])&&near(p[i],p[k]){
            let(a,c,d)=(p[i],p[j],p[k]);
            let n=crate::camera::cross([c[0]-a[0],c[1]-a[1],c[2]-a[2]],[d[0]-a[0],d[1]-a[1],d[2]-a[2]]);
            faces.push(if crate::camera::dot(n,a)>0.{[i,j,k]}else{[i,k,j]});
        }
    }}}
    let mut mids=std::collections::HashMap::new();
    let mut split=vec![];
    for f in faces{
        if software {split.push(f);continue}
        let m:[usize;3]=std::array::from_fn(|e|{
            let(a,c)=(f[e],f[(e+1)%3]);
            *mids.entry((a.min(c),a.max(c))).or_insert_with(||{
                p.push([(p[a][0]+p[c][0])*0.5,(p[a][1]+p[c][1])*0.5,(p[a][2]+p[c][2])*0.5]);p.len()-1
            })
        });
        split.extend([[f[0],m[0],m[2]],[m[0],f[1],m[1]],[m[2],m[1],f[2]],m]);
    }
    for (i,v) in p.iter().enumerate(){
        let n=crate::camera::unit(*v);
        let r=0.5*(0.90+0.16*((i as f32*12.9898).sin()*43758.547).fract().abs());
        b.point([n[0]*r,n[1]*r,n[2]*r],[n[0]*0.5+0.5,n[2]*0.5+0.5],n,7.);
    }
    for f in split{b.i.extend(f.map(|k|k as u16));}
}
fn hash(x:u32,y:u32,s:u32)->f32{
    let mut h=x.wrapping_mul(374761393)^y.wrapping_mul(668265263)^s.wrapping_mul(2246822519);
    h=(h^(h>>13)).wrapping_mul(1274126177);(h^(h>>16))as f32/u32::MAX as f32
}
/// Periodic gradient noise in roughly -1..1.
fn perlin(x:f32,y:f32,period:u32,seed:u32)->f32{
    let(i,j)=(x.floor(),y.floor());let(f,g)=(x-i,y-j);
    let ease=|t:f32|t*t*t*(t*(t*6.-15.)+10.);
    let corner=|di:u32,dj:u32|{
        let a=TAU*hash((i as u32+di)%period,(j as u32+dj)%period,seed);
        a.cos()*(f-di as f32)+a.sin()*(g-dj as f32)
    };
    let(u,v)=(ease(f),ease(g));
    let top=corner(0,0)+(corner(1,0)-corner(0,0))*u;let low=corner(0,1)+(corner(1,1)-corner(0,1))*u;
    (top+(low-top)*v)*1.5
}
/// Two independent fractal noises, a ridged noise for smoke and white noise, with mips.
pub fn noise()->Vec<(u32,Vec<u8>)>{
    let n=NOISE;let mut base=vec![0u8;(n*n*4)as usize];
    for y in 0..n{for x in 0..n{
        let at=((y*n+x)*4)as usize;
        let fractal=|seed:u32,first:u32,octaves:u32,ridge:bool|{
            let(mut sum,mut gain,mut period,mut total)=(0.,1.,first,0.);
            for o in 0..octaves{
                let k=period as f32/n as f32;
                let v=perlin(x as f32*k,y as f32*k,period,seed+o*17);
                sum+=gain*if ridge{1.-2.*v.abs()}else{v};total+=gain;gain*=0.5;period*=2;
            }
            ((sum/total*if ridge{0.5}else{0.9}+0.5).clamp(0.,1.)*255.)as u8
        };
        base[at]=fractal(1,4,5,false);base[at+1]=fractal(71,4,5,false);
        base[at+2]=fractal(151,3,5,true);base[at+3]=(hash(x,y,991)*255.)as u8;
    }}
    let mut out=vec![(n,base)];
    while out.last().unwrap().0>1{
        let(m,src)=out.last().unwrap();let(m,half)=(*m as usize,*m as usize/2);
        let mut dst=vec![0u8;half*half*4];
        for y in 0..half{for x in 0..half{for c in 0..4{
            let at=|i:usize,j:usize|src[((y*2+j)*m+x*2+i)*4+c]as u32;
            dst[(y*half+x)*4+c]=((at(0,0)+at(1,0)+at(0,1)+at(1,1)+2)/4)as u8;
        }}}
        out.push((half as u32,dst));
    }
    out
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn meshes_face_outwards(){
        for software in [false,true] {check_faces(software)}
    }
    fn check_faces(software:bool) {
        let(v,idx,ranges)=build(software);
        assert_eq!(ranges[2].count,if software{60}else{240});assert_eq!(ranges[0].count,36);
        for r in ranges{for t in idx[r.first as usize..(r.first+r.count)as usize].chunks(3){
            let p:Vec<_>=t.iter().map(|&i|v[(r.base+i as i32)as usize]).collect();
            let e=|k:usize|[p[k].pos[0]-p[0].pos[0],p[k].pos[1]-p[0].pos[1],p[k].pos[2]-p[0].pos[2]];
            let n=crate::camera::cross(e(1),e(2));
            assert!(crate::camera::dot(n,p[0].normal)>0.);
        }}
    }
    #[test]fn noise_tiles(){
        let mips=noise();assert_eq!(mips.len(),9);
        let(n,d)=&mips[0];let n=*n as usize;
        for c in 0..3{
            // Neighbours across the seam differ no more than neighbours inside the tile.
            let jump=|x0:usize,x1:usize|(0..n).map(|y|(d[(y*n+x0)*4+c]as i32-d[(y*n+x1)*4+c]as i32).abs()).sum::<i32>()as f32/n as f32;
            assert!(jump(n-1,0)<jump(99,100)*2.5+4.,"channel {c}");
        }
    }
}
