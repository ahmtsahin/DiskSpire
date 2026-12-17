//! Instances shared by every city object, plus the small builders used to place them.
use bytemuck::{Pod,Zeroable};
/// Surface ids. Keep in step with the constants in city.wgsl.
pub mod kind{
    pub const MATTE:f32=0.;
    pub const GLASS:f32=1.;
    pub const HOME:f32=2.;
    pub const BRICK:f32=3.;
    pub const DATA:f32=4.;
    pub const OLD:f32=5.;
    pub const DECOR:f32=6.;
    pub const ROOF:f32=7.;
    pub const CROWN:f32=8.;
    pub const METAL:f32=9.;
    pub const PLAZA:f32=10.;
    pub const GRASS:f32=11.;
    pub const LEAF:f32=12.;
    pub const STACK:f32=13.;
    pub const SOLAR:f32=14.;
    pub const POOL:f32=15.;
    pub const NEON:f32=16.;
    pub const GLOW:f32=17.;
    pub const CAR:f32=18.;
}
/// Sprite ids. Keep in step with air.wgsl.
pub mod air{
    pub const SOFT:f32=0.;
    pub const PUFF:f32=1.;
    pub const RING:f32=2.;
    pub const BEAM:f32=3.;
    pub const CURTAIN:f32=4.;
    pub const SIGN:f32=5.;
    pub const SHAFT:f32=6.;
}
/// One storey, and the height of a paved plot above the street.
pub const FLOOR:f32=0.58;
pub const DECK:f32=0.13;
/// All six faces of a block belong to the outside of its building.
pub const SHELL:u32=63;
#[repr(C)]#[derive(Debug,Clone,Copy,Pod,Zeroable)]
pub struct Block{
    /// Centre of the bottom face and the surface id.
    pub base:[f32;4],
    /// Size and random seed.
    pub dim:[f32;4],
    /// Linear colour and an amount: lit windows, glow strength or opacity.
    pub color:[f32;4],
    /// Tilt, yaw, taper and `style + 8 * outside faces`.
    pub rot:[f32;4],
    /// Position inside the undamaged building and heat, used by windows and cracks.
    pub rest:[f32;4]
}
pub fn linear(c:u32)->[f32;3]{
    [16,8,0].map(|s|{let v=((c>>s)&255)as f32/255.;if v<=0.04045{v/12.92}else{((v+0.055)/1.055).powf(2.4)}})
}
impl Block{
    pub fn new(x:f32,y:f32,z:f32,w:f32,d:f32,h:f32,c:u32,kind:f32)->Self{
        let[r,g,b]=linear(c);
        Self{base:[x,y,z,kind],dim:[w,d,h,0.],color:[r,g,b,1.],rot:[0.,0.,0.,(SHELL*8)as f32],rest:[w*0.5,d*0.5,0.,0.]}
    }
    pub fn seed(&mut self,s:u32)->&mut Self{self.dim[3]=(s%65536)as f32;self}
    pub fn amount(&mut self,a:f32)->&mut Self{self.color[3]=a;self}
    pub fn style(&mut self,s:u32)->&mut Self{self.rot[3]=(SHELL*8+s)as f32;self}
    pub fn tilt(&mut self,a:f32)->&mut Self{self.rot[0]=a;self}
    pub fn yaw(&mut self,a:f32)->&mut Self{self.rot[1]=a;self}
    pub fn taper(&mut self,a:f32)->&mut Self{self.rot[2]=a;self}
    pub fn floor(&mut self,z:f32)->&mut Self{self.rest[2]=z;self}
}
#[derive(Default,Clone)]
pub struct Parts{pub cube:Vec<Block>,pub tube:Vec<Block>,pub leaf:Vec<Block>,pub air:Vec<Block>}
impl Parts{
    pub fn clear(&mut self){self.cube.clear();self.tube.clear();self.leaf.clear();self.air.clear();}
    pub fn extend(&mut self,o:&Parts){
        self.cube.extend_from_slice(&o.cube);self.tube.extend_from_slice(&o.tube);
        self.leaf.extend_from_slice(&o.leaf);self.air.extend_from_slice(&o.air);
    }
    pub fn len(&self)->usize{self.cube.len()+self.tube.len()+self.leaf.len()+self.air.len()}
    /// Sinks everything into the bare plot below it: near 0 only paving is left, 1 changes nothing.
    pub fn emerge(&mut self,k:f32){
        // Boxes must keep some height. The shader divides by it.
        let k=k.max(0.002);let bare=linear(0x354352);
        for b in self.cube.iter_mut().chain(&mut self.tube).chain(&mut self.leaf).chain(&mut self.air){
            b.base[2]=DECK+(b.base[2]-DECK)*k;b.dim[2]*=k;
            for(c,from)in b.color.iter_mut().zip(bare){*c=from+(*c-from)*k;}
        }
        // For lights the fourth colour component is their strength.
        for b in self.cube.iter_mut().chain(&mut self.tube).filter(|b|b.base[3]==kind::NEON||b.base[3]==kind::GLOW).chain(&mut self.air){b.color[3]*=k;}
    }
    pub fn cube(&mut self,x:f32,y:f32,z:f32,w:f32,d:f32,h:f32,c:u32,kind:f32)->&mut Block{
        self.cube.push(Block::new(x,y,z,w,d,h,c,kind));self.cube.last_mut().unwrap()
    }
    /// Upright cylinder with diameter `w`.
    pub fn tube(&mut self,x:f32,y:f32,z:f32,w:f32,h:f32,c:u32,kind:f32)->&mut Block{
        self.tube.push(Block::new(x,y,z,w,w,h,c,kind));self.tube.last_mut().unwrap()
    }
    pub fn leaf(&mut self,x:f32,y:f32,z:f32,w:f32,h:f32,c:u32,seed:u32)->&mut Block{
        let mut b=Block::new(x,y,z,w,w,h,c,kind::LEAF);b.seed(seed).yaw(seed as f32*1.7);
        self.leaf.push(b);self.leaf.last_mut().unwrap()
    }
    /// Sprite at a point. Colours may exceed 1 through `a` because the scene is HDR.
    pub fn sprite(&mut self,kind:f32,x:f32,y:f32,z:f32,w:f32,h:f32,c:u32,a:f32)->&mut Block{
        self.air.push(Block::new(x,y,z,w,h,0.,c,kind));self.air.last_mut().unwrap().amount(a)
    }
    pub fn tree(&mut self,x:f32,y:f32,k:f32,n:u32){
        if k<0.05{return}
        let z=DECK+0.02;let r=|i:u32|crate::city::rnd(n.wrapping_mul(13)+i);
        let c=match n%29{
            7=>0xd88fb4,15=>0xd9a441,23=>0xc9687a,
            _=>[0x3f8a4c,0x5c9a3f,0x2f7a4c,0x77a53a,0x35824a,0x4b9153,0x2c6e45][n as usize%7]
        };
        if n%5==0{
            // Conifers: two stacked cones.
            self.tube(x,y,z,0.10*k,0.4*k,0x4a3323,kind::MATTE);
            let g=[0x2d6b4a,0x27604a,0x3a7a4a][n as usize%3];
            self.tube(x,y,z+0.24*k,0.86*k,0.95*k,g,kind::LEAF).taper(0.96).seed(n);
            self.tube(x,y,z+0.74*k,0.62*k,0.95*k,g,kind::LEAF).taper(0.98).seed(n+1);
            return
        }
        self.tube(x,y,z,0.11*k,0.62*k,0x4a3323,kind::MATTE);
        self.leaf(x,y,z+0.36*k,0.88*k,0.80*k,c,n);
        let(a,b)=(r(1)*6.28,0.22*k);
        self.leaf(x+b*a.cos(),y+b*a.sin(),z+0.70*k,0.62*k,0.58*k,c,n+3);
        self.leaf(x-b*a.cos()*1.2,y-b*a.sin()*1.2,z+0.34*k,0.56*k,0.52*k,c,n+5);
    }
    /// Street light. The shader lights its surroundings from the same fixed lattice.
    pub fn lamp(&mut self,x:f32,y:f32,dx:f32,dy:f32){
        self.tube(x,y,0.09,0.055,0.98,0x2a3442,kind::METAL);
        let(w,d)=if dx!=0.{(0.42,0.045)}else{(0.045,0.42)};
        self.cube(x+dx*0.19,y+dy*0.19,1.05,w,d,0.035,0x2a3442,kind::METAL);
        self.cube(x+dx*0.34,y+dy*0.34,1.00,0.13,0.13,0.05,0xffc477,kind::NEON).amount(7.).style(2);
        self.sprite(air::SOFT,x+dx*0.34,y+dy*0.34,1.0,1.5,1.5,0xffab52,0.5).style(2);
    }
}
