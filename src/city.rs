//! Turns one directory level into an island city and gathers everything that has to be
//! drawn for a frame. Building geometry is cached per parcel and only rebuilt on change.
use bytemuck::{Pod,Zeroable};
use crate::{arch::{self,Hit,Site,Vent},camera::{cross,dot,unit,Camera,Lens},draw::Pt,fx::{self,Burst},mood::Mood,parts::{kind::*,*},scan::*,sign::Signs};
pub const LIMIT:usize=169;
pub const SHADOW:u32=3072;
pub fn grid(i:usize)->Pt{
    if i==0{return (0.,0.)}
    let r=(((i as f32).sqrt()+1.)*0.5).floor()as i32;
    let s=r*2;let d=i as i32-(s-1)*(s-1);
    let(x,y)=match d/s{0=>(r-d,-r),1=>(-r,-r+d%s),2=>(-r+d%s,r),_=>(r,r-d%s)};
    (12.*x as f32,12.*y as f32)
}
pub fn rnd(n:u32)->f32{
    let mut a=n.wrapping_mul(2654435761);a=(a^(a>>16)).wrapping_mul(2246822519);
    (a^(a>>13))as f32/u32::MAX as f32
}
pub fn smooth(x:f32)->f32{let z=x.clamp(0.,1.);z*z*(3.-2.*z)}
pub fn height(size:u64,top:u64)->f32{
    let f=(size as f64/top.max(1)as f64).clamp(0.,1.)as f32;
    1.15+f.powf(0.43)*14.4
}
/// What a parcel stands for. Colour, silhouette and legend all follow this.
#[derive(Clone,Copy,PartialEq,Eq,Debug)]
pub enum Class{Folder,File,Cache,Old}
impl Class{
    pub const ALL:[Class;4]=[Class::Folder,Class::File,Class::Cache,Class::Old];
    pub fn of(n:&Node,as_of:u64)->Self{
        let days=if as_of==0{age(n.modified)}else if n.modified==0{0}else{as_of.saturating_sub(n.modified)/DAY};
        if n.cache!=0{Self::Cache}else if days>=180{Self::Old}else if n.dir(){Self::Folder}else{Self::File}
    }
    /// Checked for colour-blind separation and contrast against the dark HUD.
    pub fn color(self)->u32{match self{Self::Folder=>0x3f8cf0,Self::File=>0x12a88f,Self::Cache=>0xe0641c,Self::Old=>0xc45fc8}}
    /// The same hue as a light source.
    pub fn neon(self)->u32{match self{Self::Folder=>0x2f86ff,Self::File=>0x10e0bd,Self::Cache=>0xff6a1a,Self::Old=>0xd95fe0}}
    pub fn name(self)->&'static str{match self{Self::Folder=>tr!(Folder),Self::File=>tr!(File),Self::Cache=>tr!(Candidate),Self::Old=>tr!(Old)}}
}
/// Uniform block shared by every shader. Mirrors `Frame` in common.wgsl.
#[repr(C)]#[derive(Clone,Copy,Pod,Zeroable,Default)]
pub struct Frame{
    pub vp:[[f32;4];4],pub sunvp:[[f32;4];4],
    pub eye:[f32;4],pub right:[f32;4],pub up:[f32;4],pub back:[f32;4],pub lens:[f32;4],pub res:[f32;4],
    pub sun:[f32;4],pub sunc:[f32;4],pub zen:[f32;4],pub hor:[f32;4],pub amb:[f32;4],pub bnc:[f32;4],pub lamp:[f32;4],
    pub land:[f32;4],pub fire:[f32;4],pub firec:[f32;4],pub spot:[f32;4],pub spotc:[f32;4],pub look:[f32;4],pub post:[f32;4]
}
#[derive(Default)]
struct Cell{key:[u32;3],ground:Parts,body:Parts,hits:Vec<Hit>,vents:Vec<Vent>,sign:Option<Hit>,ready:bool}
impl Cell{
    fn reset(&mut self,key:[u32;3]){
        self.key=key;self.ready=true;self.sign=None;
        self.ground.clear();self.body.clear();self.hits.clear();self.vents.clear();
    }
    /// Shows a building that has only started to rise. Nothing smokes or can be picked above it,
    /// and the bare land around it stays dry.
    fn emerge(&mut self,k:f32){
        self.body.emerge(k);self.vents.clear();
        for v in &mut self.hits{v.5=DECK+(v.5-DECK)*k;}
        for b in self.ground.cube.iter_mut().filter(|b|b.base[3]==PLAZA){b.color[3]=k;}
    }
    fn dim(&mut self) {
        for parts in [&mut self.body, &mut self.ground] {
            for block in parts.cube.iter_mut().chain(&mut parts.tube).chain(&mut parts.leaf) {
                for c in &mut block.color[..3] { *c *= 0.28; }
                block.color[3] *= 0.2;
            }
            parts.air.clear();
        }
        self.vents.clear();
    }
}
type ParcelKey=(usize,bool,[u32;3]);
static REVISION:std::sync::atomic::AtomicU64=std::sync::atomic::AtomicU64::new(1);

pub struct Map<'a>{
    pub tree:&'a Tree,pub baseline:u64,pub items:&'a[Id],pub selection:Id,pub hover:Option<Id>,pub removed:&'a [Id],
    /// Parcels growing back after a preview, and the seconds since it was reset.
    pub revived:&'a [Id],pub since:f32,
    pub preview:Option<f32>,pub time:f32,pub cam:Camera,
    /// Virtual size of the view.
    pub view:(f32,f32),
    /// Seconds since this level was opened. Parcels rise in a wave from the centre.
    pub rise:f32,pub mood:Mood,
    /// 0 for the normal view, 1 for the flattened map seen from above.
    pub low:f32,
    /// Strength of the tilt-shift blur.
    pub shift:f32
}
/// What a live view or a replay adds to a map. Plots keep their positions and
/// animate in world units. A slot with id zero is vacant, distinct from a real
/// file of length zero.
#[derive(Default)]
pub struct Growth<'a>{
    pub heights:&'a [f32],
    /// Buildings of the next sample that already rise on a vacant lot.
    pub entering:&'a [Option<Class>],
    /// Share of the land without data that a replay has not built up yet.
    pub vacant:f32,
    /// Lots that may carry a rooftop sign. A sorted level names its first eight.
    pub signs:Option<&'a [usize]>,
    /// Analysis marks gains, losses and unchanged lots as +1, -1, 0.
    /// Duplicate City uses +2 for a group of matching copies.
    pub emphasis:Option<&'a [i8]>,
}
#[derive(Default)]
pub struct World{
    /// Parts in view, then parts that can only cast shadows into the view.
    pub near:Parts,pub far:Parts,
    pub frame:Frame,pub signs:Signs,
    pub hit:Vec<(Hit,Id)>,pub labels:Vec<(Id,Pt)>,
    cells:Vec<Cell>,
    // A stable camera can keep all opaque parcels and their shadow casters resident.
    pub fixed:Parts,pub casters:Parts,pub revision:u64,
    visible:Vec<ParcelKey>,previous:Vec<ParcelKey>,pub pixel_scale:f32,
}
fn pack(a:[f32;3],w:f32)->[f32;4]{[a[0],a[1],a[2],w]}
fn scale(a:[f32;3],k:f32)->[f32;3]{a.map(|v|v*k)}
/// Parcels from the centre to the shore. Small folders get a small island.
pub fn rings(items:usize)->i32{
    let data=(((items.max(1)as f32).sqrt()-1.)*0.5).ceil()as i32;(data+2).clamp(4,7)
}
/// How far a neighbourhood without data is built, 0 to 1. `far` is its distance from
/// the centre in island radii. Construction moves outwards as `vacant` falls from 1 to 0.
fn settled(vacant:f32,far:f32,seed:u32)->f32{
    const FRONT:f32=0.35;
    let start=far/std::f32::consts::SQRT_2*0.85+rnd(seed+1)*0.15;
    smooth(((1.-vacant)*(1.+FRONT)-start)/FRONT)
}
impl World{
    pub fn count(&self)->usize{self.near.len()+self.far.len()+self.fixed.len()+self.casters.len()}
    pub fn pick(&self,cam:Camera,p:Pt)->Option<Id>{
        let(o,d)=(cam.eye(),cam.ray(p));let mut best=(f32::MAX,None);
        for &((cx,cy,w,l,lo,hi),id)in &self.hit{
            let(mut near,mut far)=(0f32,f32::MAX);
            for(a,b,k)in[(cx-w*0.5,cx+w*0.5,0),(cy-l*0.5,cy+l*0.5,1),(lo,hi,2)]{
                if d[k].abs()<1e-5{if o[k]<a||o[k]>b{far=-1.}continue}
                let(u,v)=((a-o[k])/d[k],(b-o[k])/d[k]);near=near.max(u.min(v));far=far.min(u.max(v));
            }
            if far>=near&&near<best.0{best=(near,Some(id))}
        }
        best.1
    }
    pub fn draw(&mut self,m:Map<'_>){
        self.draw_growth(m, Growth::default());
    }
    pub fn draw_growth(&mut self,m:Map<'_>,growth:Growth<'_>){
        let ring=rings(m.items.len().max(growth.entering.len()));
        self.draw_island(m,growth,ring);
    }
    /// Capacity is represented by exactly 7 × 7 plots. No decorative
    /// neighbourhoods that would resemble extra free space.
    pub fn draw_capacity(&mut self,m:Map<'_>,growth:Growth<'_>){
        debug_assert_eq!(m.items.len(),49);
        self.draw_island(m,growth,3);
    }
    fn draw_island(&mut self,m:Map<'_>,Growth{heights,entering,vacant,signs:named,emphasis}:Growth<'_>,ring:i32){
        self.near.clear();self.far.clear();self.visible.clear();self.hit.clear();self.labels.clear();
        let cam=m.cam;let lens=cam.lens(m.view.0,m.view.1);
        let side=(2*ring+1)as usize;let total=side*side;
        if self.cells.len()!=total{self.cells.clear();self.cells.resize_with(total,Cell::default);}
        let top=m.items.first().map(|&id|m.tree.at(id).bytes).unwrap_or(1).max(m.baseline);
        let mut order:Vec<(bool,f32,usize)>=(0..total).filter_map(|i|{
            let(x,y)=grid(i);let seen=lens.sees([x,y,6.],11.);
            let close=(x-cam.x).powi(2)+(y-cam.y).powi(2)<105f32.powi(2);
            (seen||close).then_some((!seen,lens.depth([x,y,0.]),i))
        }).collect();
        // Front to back, so hidden facades are rejected before they are shaded.
        order.sort_by(|a,b|a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        let mut fire:Option<fx::Fire>=None;let mut spot=([0.,0.,-50.],0x000000,0.);
        let mut signs=vec![];
        let anchor=m.items.iter().position(|&i|i==m.selection).map(grid).unwrap_or((0.,0.));
        for(hidden,depth,i)in order{
            let(x,y)=grid(i);let seed=127*i as u32+168;
            let id=m.items.get(i).copied().or_else(|| (i<entering.len()).then_some(0));
            let wave=(x*x+y*y).sqrt()/12.;let back=id.is_some_and(|id|m.revived.contains(&id));
            let grow=(m.rise-wave*0.085-rnd(seed)*0.22).min(if back{m.since}else{f32::MAX})/0.95;
            let t=grow.clamp(0.,1.)-1.;let grow=(1.+2.1*t*t*t+1.1*t*t).max(0.);
            // Towers between a low camera and the focus sink out of the way.
            let cut=smooth((depth/cam.distance()-0.20)/0.16);
            let Some(id)=id else{
                let built=settled(vacant,wave/ring as f32,seed);
                let key=[u32::MAX,(grow*cut*200.)as u32|((built*200.)as u32)<<16,i as u32 | ((emphasis.is_some() as u32)<<16)];
                let cell=&mut self.cells[i];
                if !cell.ready||cell.key!=key{
                    cell.reset(key);
                    pavement(&mut cell.ground,x,y,0x3b4757,seed);
                    if built>0.{arch::quarter(&mut cell.body,x,y,seed,(grow*cut).clamp(0.02,1.1));}
                    if built<1.{cell.emerge(built);}
                    if emphasis.is_some(){cell.dim();}
                }
                self.visible.push((i,hidden,key));
                continue
            };
            if id == 0 {
                let incoming = entering.get(i).copied().flatten();
                let full=heights.get(i).copied().unwrap_or(0.);
                let h=full.max(0.05)*(1.-0.74*m.low);
                let key = [0, h.to_bits(), (i as u32)<<8 | incoming.map_or(0,|c|c as u32+1)];
                let cell = &mut self.cells[i];
                if !cell.ready || cell.key != key {
                    cell.reset(key);
                    if let Some(class)=incoming {
                        parcel(cell,x,y,seed,h,class,false);
                        // Trees and side wings have a minimum size. They rise with the first storeys.
                        if full<1. {cell.emerge(smooth(full));}
                    } else {pavement(&mut cell.ground,x,y,0x354352,seed);cell.emerge(0.);}
                }
                self.visible.push((i,hidden,key));
                continue;
            }
            let n=m.tree.at(id);let class=Class::of(n,m.tree.as_of);
            let active=id==m.selection;let over=m.hover==Some(id);let marked=m.removed.contains(&id);
            let full=heights.get(i).copied();
            let mut h=full.unwrap_or_else(||height(n.bytes,top))*(1.-0.74*m.low);
            let delay=(((x-anchor.0).powi(2)+(y-anchor.1).powi(2)).sqrt()*0.018).min(0.9);
            let t=if marked{m.preview.map(|t|t-delay)}else{None};
            if t.is_none(){h*=grow*cut;}
            if !marked{if let Some(t)=m.preview{
                // Neighbours in front of the demolition duck so it stays visible.
                let(u,v)=cam.project(x,y,0.);let(ax,ay)=cam.project(anchor.0,anchor.1,0.);
                let off=((u-ax).abs()/330.).min(1.);let low=if v>ay+10.{0.16+0.84*off*off}else{0.80+0.20*off};
                h*=1.-(1.-low)*smooth(t*1.6);
            }}
            let h=h.max(0.05);
            let change=emphasis.and_then(|m|m.get(i)).copied();
            let dim=change==Some(0);
            let key=[id,h.to_bits(),class as u32|(active as u32)<<3|(dim as u32)<<4|(i as u32)<<8];
            let cell=&mut self.cells[i];
            if !cell.ready||cell.key!=key{
                cell.reset(key);
                parcel(cell,x,y,seed,h,class,active);
                if let Some(full)=full.filter(|&v|v<1.){cell.emerge(smooth(full));}
                if dim {cell.dim();}
            }
            let cell=&self.cells[i];
            self.hit.push(((x,y,10.,10.,0.,0.24),id));
            let label=|z:f32|cam.project(if class==Class::Cache{x+1.24}else{x-0.4},if class==Class::Cache{y}else{y-0.4},z);
            let target=if hidden{&mut self.far}else{&mut self.near};
            if let Some(t)=t.filter(|&t|t>0.){
                let cx=if class==Class::Cache{x+0.9}else{x};
                let b=Burst{x:cx,y,h,t,seed,grain:match m.removed.len(){0|1=>0.6,2..=5=>0.95,_=>1.5},crowd:m.removed.len()>5};
                target.extend(&cell.ground);b.shatter(&cell.body,target);b.sprites(target);
                let g=b.growth();if t>fx::BIRTH{arch::park(target,x,y,seed,g)}
                let f=b.fire();if f.power>fire.map_or(0.,|o|o.power){fire=Some(f)}
                if active||fire.is_none(){if t>fx::BIRTH{spot=([x,y,2.6],0x46ffb4,1.5*smooth(t-fx::BIRTH)*(1.-smooth((t-fx::LENGTH)/2.)*0.6));}}
                self.labels.push((id,label((b.front()).max(1.6)+1.)));
                if active&&!hidden{border(&mut self.near,x,y,if t>fx::BIRTH{0x46ffb4}else{0xff9a3a},m.time,1.)}
                continue
            }
            self.visible.push((i,hidden,key));
            for v in &cell.vents{smoke(target,*v,m.time,seed)}
            self.hit.extend(cell.hits.iter().map(|&h|(h,id)));
            self.labels.push((id,label(h+1.1)));
            if active||over||marked||(!hidden&&change.is_some_and(|s|s!=0)){
                let c=match change {
                    Some(1)=>0x62ffd9, Some(-1)=>0xff9065, Some(2)=>0xcd88ff,
                    _=>if active{0xffb43a}else if marked{0xff7a3c}else{0x62ffd9},
                };
                border(&mut self.near,x,y,c,m.time,if active{1.}else{0.55});
                if active{spot=([x+3.2,y+3.6,2.4],c,1.15)}else if over&&spot.2<1.{spot=([x+3.2,y+3.6,2.2],c,0.7)}
            }
            if !hidden&&!active&&!over&&named.map_or(i<8,|v|v.contains(&i))&&h>2.4&&grow>0.9&&m.low<0.5&&m.preview.is_none(){
                if let Some(v)=cell.sign.or_else(||cell.hits.iter().copied().max_by(|a,b|a.5.total_cmp(&b.5))){signs.push((n.title(),v,class.neon()))}
            }
        }
        if self.visible!=self.previous||self.revision==0{
            self.fixed.clear();self.casters.clear();
            for &(i,hidden,_) in &self.visible{
                gather(if hidden{&mut self.casters}else{&mut self.fixed},&self.cells[i],hidden);
            }
            self.revision=REVISION.fetch_add(1,std::sync::atomic::Ordering::Relaxed);
            std::mem::swap(&mut self.visible,&mut self.previous);
        }
        let mut occupied=vec![];
        for(name,volume,c)in signs{self.sign(&name,volume,c,cam,&mut occupied)}
        let edge=ring as f32*12.+6.;
        self.shore(&lens,edge);self.traffic(&lens,m.time,ring);self.boats(&lens,m.time,edge);
        self.uniforms(&m,edge,fire,spot);
    }
    /// Rooftop lettering on the two facades that face the viewer.
    fn sign(&mut self,name:&str,(cx,cy,w,d,_,top):Hit,c:u32,cam:Camera,occupied:&mut Vec<[f32;4]>){
        let short:String=if name.chars().count()>18{name.chars().take(17).chain(['…']).collect()}else{name.into()};
        let em=self.signs.width(&short);if em<=0.{return}
        let(s,q)=cam.angle.sin_cos();
        for(nx,ny,run)in[(0.,1.,w),(1.,0.,d),(0.,-1.,w),(-1.,0.,d)]{
            let facing=smooth((nx*s+ny*q-0.685)/0.044);if facing<0.02{continue}
            let size=((run-0.12)/em).min(1.15);if size<0.28{continue}
            let(rx,ry)=(ny,-nx);let depth=if nx!=0.{w}else{d};
            let(ox,oy)=(cx+nx*(depth*0.5-0.12),cy+ny*(depth*0.5-0.12));let z=top+0.22;
            let yaw=ry.atan2(rx);let len=em*size;
            // Keep letters readable, including at the far end of a tilted city.
            let (left,ay)=cam.project(ox-rx*len*0.5,oy-ry*len*0.5,z);
            let (right,by)=cam.project(ox+rx*len*0.5,oy+ry*len*0.5,z);
            let em_height=(cam.project(ox,oy,z+size).1-cam.project(ox,oy,z).1).abs();
            let scale=if self.pixel_scale>0.{self.pixel_scale}else{1.};
            let facing=facing*smooth((em_height*scale-8.)/4.);
            if facing<0.08{continue}
            let bounds=[left.min(right)-4.,ay.min(by)-em_height-3.,left.max(right)+4.,ay.max(by)+4.];
            if occupied.iter().any(|b|bounds[0]<b[2]&&b[0]<bounds[2]&&bounds[1]<b[3]&&b[1]<bounds[3]){continue}
            occupied.push(bounds);
            for k in[-0.38,0.38f32]{self.near.tube(ox+rx*len*k,oy+ry*len*k,top+0.04,0.045,0.3+size*0.5,0x3b4656,METAL);}
            self.near.cube(ox,oy,z-0.02,if rx!=0.{len}else{0.05},if rx!=0.{0.05}else{len},0.04,0x3b4656,METAL);
            let mut at=-len*0.5;
            for ch in short.chars(){
                let l=self.signs.letter(ch);
                if l.w>0.{
                    let mid=at+(l.left+l.w*0.5)*size;
                    let mut b=Block::new(ox+rx*mid+nx*0.03,oy+ry*mid+ny*0.03,z+0.06+(l.bottom+0.2)*size,l.w*size,l.h*size,0.,c,air::SIGN);
                    b.rot[1]=yaw;b.color[3]=facing;b.rest=l.uv;self.near.air.push(b);
                }
                at+=l.advance*size;
            }
        }
    }
    fn traffic(&mut self,lens:&Lens,time:f32,ring:i32){
        let edge=ring as f32*12.+6.;let length=edge*2.;
        for axis in 0..2u32{for k in -(ring+1)..=ring{for way in 0..2u32{
            let line=k as f32*12.+6.;let dir=if way==0{1.}else{-1.};
            let lane=((k+40)as u32*64+axis*2+way)*131;
            let speed=1.9+2.3*rnd(lane);let count=(length/(6.2+5.*rnd(lane+1)))as u32;let gap=length/count as f32;
            for c in 0..count{
                let s=((c as f32+rnd(lane+c*3+5)*0.5)*gap+time*speed).rem_euclid(length)-edge;
                let(x,y)=if axis==0{(s*dir,line+dir*0.42)}else{(line-dir*0.42,s*dir)};
                if !lens.sees([x,y,0.2],1.5){continue}
                let k=smooth((edge-s.abs())/1.6);if k<0.05{continue}
                let yaw=if axis==0{if way==0{0.}else{std::f32::consts::PI}}else{dir*std::f32::consts::FRAC_PI_2};
                self.car(x,y,yaw,k,lane+c*17);
            }
        }}}
    }
    fn car(&mut self,x:f32,y:f32,yaw:f32,k:f32,seed:u32){
        let(s,c)=yaw.sin_cos();let bus=seed%17==0;let p=&mut self.near;
        let paint=if bus{[0xc8392f,0x2f8a5a,0x2f6fb0][seed as usize%3]}else{[0xe9edf2,0x1d242e,0xb32d2a,0xf2b01e,0x3a5f94,0x8b96a3,0xf2b01e,0xdfe4ea][(seed/3)as usize%8]};
        let(l,w,h)=if bus{(1.35*k,0.34*k,0.34*k)}else{(0.64*k,0.28*k,0.11*k)};
        p.cube(x,y,0.05,l,w,h,paint,CAR).yaw(yaw).style(if bus{2}else{0}).seed(seed);
        if !bus{p.cube(x-0.03*c,y-0.03*s,0.05+h,0.36*k,0.24*k,0.10*k,0x10161f,CAR).yaw(yaw).style(1).taper(0.28);}
        let a=l*0.5;
        p.cube(x+a*c,y+a*s,0.09,0.03,w*0.82,0.045,0xfff0d0,NEON).yaw(yaw).amount(9.).style(2);
        p.cube(x-a*c,y-a*s,0.09,0.03,w*0.82,0.045,0xff2a1c,NEON).yaw(yaw).amount(6.).style(2);
        p.sprite(air::SOFT,x+(a+0.06)*c,y+(a+0.06)*s,0.13,0.62*k,0.62*k,0xffe6bd,0.75).style(2);
        p.sprite(air::SOFT,x-(a+0.05)*c,y-(a+0.05)*s,0.13,0.5*k,0.5*k,0xff3524,0.62).style(2);
        let b=p.sprite(air::BEAM,x+(a+1.1)*c,y+(a+1.1)*s,0.03,2.2*k,1.05*k,0xffdca6,0.34);b.style(2);b.rot[1]=yaw;
    }
    /// Quay wall, promenade trees and the lamps outside the outermost streets.
    fn shore(&mut self,lens:&Lens,edge:f32){
        let half=edge+3.4;let p=&mut self.near;
        for side in[-1.,1.]{
            p.cube(side*half,0.,-0.02,0.34,half*2.-6.,0.2,0x8d939c,MATTE);p.cube(0.,side*half,-0.02,half*2.-6.,0.34,0.2,0x8d939c,MATTE);
        }
        let n=(edge/2.6)as i32;
        for i in -n..=n{for side in 0..4u32{
            let s=i as f32*2.6;let o=edge+2.35;let seed=(i+200)as u32*7+side;
            let(x,y)=match side{0=>(s,o),1=>(s,-o),2=>(o,s),_=>(-o,s)};
            if !lens.sees([x,y,0.6],2.){continue}
            if i%2==0{p.tree(x,y,0.72+0.35*rnd(seed),seed)}else if rnd(seed)<0.5{p.cube(x,y,DECK,if side<2{0.6}else{0.2},if side<2{0.2}else{0.6},0.12,0x7a5a3c,MATTE);}
        }}
        // The shader repeats lamps on a lattice; the far shores need their own posts.
        let cells=(edge/12.)as i32;
        for i in -cells..=cells{for d in[-3.,3.]{
            let s=i as f32*12.+d;
            if lens.sees([s,-edge,0.6],2.){p.lamp(s,-edge-0.9,0.,1.)}
            if lens.sees([-edge,s,0.6],2.){p.lamp(-edge-0.9,s,1.,0.)}
        }}
    }
    fn boats(&mut self,lens:&Lens,time:f32,edge:f32){
        for j in 0..9u32{
            let lane=edge+13.+rnd(j*7+1)*40.;let dir=if j%2==0{1.}else{-1.};let span=lane*2.+60.;
            let s=(rnd(j*7+2)*span+time*(0.5+0.8*rnd(j*7+3))).rem_euclid(span)-span*0.5;
            let(x,y,yaw)=match j%4{0=>(s*dir,-lane,0.),1=>(-lane,s*dir,1.571),2=>(s*dir,lane,0.),_=>(lane,s*dir,1.571)};
            if !lens.sees([x,y,1.],5.){continue}
            let p=&mut self.near;let k=1.+rnd(j*7+4)*0.9;let yaw:f32=yaw+if dir<0.{std::f32::consts::PI}else{0.};let(sn,c)=yaw.sin_cos();
            let bob=0.03*(time*1.3+j as f32).sin();
            p.cube(x,y,-0.05+bob,2.6*k,0.85*k,0.42*k,[0xe8ecf0,0x2b3c55,0x9a2f2a][j as usize%3],CAR).yaw(yaw).taper(-0.12);
            p.cube(x-0.35*k*c,y-0.35*k*sn,0.37*k+bob,1.1*k,0.56*k,0.36*k,0xf2f4f6,HOME).yaw(yaw).style(1).seed(j+40).amount(2.2);
            p.tube(x-0.35*k*c,y-0.35*k*sn,0.73*k+bob,0.05*k,0.7*k,0xc0c8d0,METAL);
            p.cube(x-0.35*k*c,y-0.35*k*sn,1.43*k+bob,0.1,0.1,0.1,0xfff2cf,NEON).amount(8.).style(2);
            p.sprite(air::SOFT,x-0.35*k*c,y-0.35*k*sn,1.45*k+bob,1.8,1.8,0xffdf9e,0.7).style(2);
        }
    }
    fn uniforms(&mut self,m:&Map<'_>,edge:f32,fire:Option<fx::Fire>,spot:([f32;3],u32,f32)){
        let cam=m.cam;let(w,h)=m.view;let mood=&m.mood;let[r,u,b]=cam.axes();let light=mood.light();
        // Fit one shadow map around the visible ground.
        let pts=[(0.,60.),(w,60.),(0.,h),(w,h)].map(|p|{
            let g=cam.ground(p);let d=(g.0-cam.x,g.1-cam.y);let l=(d.0*d.0+d.1*d.1).sqrt().max(0.01);let k=(112./l).min(1.);
            (cam.x+d.0*k,cam.y+d.1*k)
        });
        let mid=(pts.iter().map(|p|p.0).sum::<f32>()*0.25,pts.iter().map(|p|p.1).sum::<f32>()*0.25);
        let reach=pts.iter().map(|p|((p.0-mid.0).powi(2)+(p.1-mid.1).powi(2)).sqrt()).fold(0.,f32::max)+7.;
        let reach=1.12f32.powf((reach.ln()/1.12f32.ln()).ceil()).clamp(18.,130.);
        let lx=unit(cross([0.,0.,1.],light));let ly=cross(light,lx);let texel=reach*2./SHADOW as f32;
        // Whole texel steps keep shadow edges still while the camera moves.
        let snap=|a:[f32;3]|{let v=dot([mid.0,mid.1,0.],a);(v/texel).round()*texel};
        let(sx,sy,sz)=(snap(lx),snap(ly),dot([mid.0,mid.1,0.],light));let deep=reach+34.;
        let rows=[[lx[0]/reach,lx[1]/reach,lx[2]/reach,-sx/reach],[ly[0]/reach,ly[1]/reach,ly[2]/reach,-sy/reach],
            [-light[0]/(2.*deep),-light[1]/(2.*deep),-light[2]/(2.*deep),0.5+sz/(2.*deep)],[0.,0.,0.,1.]];
        let fire=fire.unwrap_or(fx::Fire{at:[0.,0.,-90.],radius:1.,power:0.});
        self.frame=Frame{
            vp:cam.matrix(w,h),sunvp:std::array::from_fn(|c|std::array::from_fn(|r|rows[r][c])),
            eye:pack(cam.eye(),m.time),right:pack(r,cam.distance()),up:pack(u,mood.stars),back:pack(b,mood.lamp),
            lens:cam.clip_lens(w,h),res:[0.;4],
            sun:pack(light,texel),sunc:pack(mood.sun,mood.wet),zen:pack(mood.zenith,0.),hor:pack(mood.horizon,mood.fog),
            amb:pack(mood.sky,mood.lit),bnc:pack(mood.bounce,mood.expo),lamp:pack(scale(linear(0xffa14a),3.1*mood.lamp),mood.neon),
            land:[edge+3.5,edge+3.5,5.,edge],fire:pack(fire.at,fire.radius),firec:pack(scale(linear(0xff7a26),30.*fire.power),fire.power),
            spot:pack(spot.0,11.),spotc:pack(scale(linear(spot.1),4.6*spot.2),0.),
            look:[cam.x,cam.y,m.shift,cam.cy/h],post:[Camera::clip_depth()[0],Camera::clip_depth()[1],0.,0.]
        };
    }
}
fn gather(to:&mut Parts,cell:&Cell,hidden:bool){
    if hidden{
        // Only tall parts matter when all that can be seen is their shadow.
        to.cube.extend(cell.body.cube.iter().filter(|b|b.dim[2]>0.5));to.tube.extend(cell.body.tube.iter().filter(|b|b.dim[2]>1.));
    }else{to.extend(&cell.ground);to.extend(&cell.body)}
}
fn pavement(p:&mut Parts,x:f32,y:f32,c:u32,seed:u32){
    p.cube(x,y,0.,10.,10.,0.095,0x77808c,MATTE);
    p.cube(x,y,0.05,9.72,9.72,DECK-0.05,c,PLAZA).seed(seed);
    for d in[-3.,3.]{p.lamp(x+d,y+5.12,0.,1.);p.lamp(x+5.12,y+d,1.,0.);}
}
fn parcel(cell:&mut Cell,x:f32,y:f32,seed:u32,h:f32,class:Class,active:bool){
    let p=&mut cell.ground;let a=class.neon();let r=|i:u32|rnd(seed.wrapping_mul(7)+i);
    pavement(p,x,y,if active{0x6b5540}else{match class{Class::Cache=>0x4b4440,Class::File=>0x33454e,_=>0x46525f}},seed);
    // A thin line of category light marks every parcel that stands for real data.
    for s in[-1.,1.]{
        p.cube(x+s*4.86,y,DECK-0.02,0.05,9.7,0.035,a,NEON).amount(0.9);p.cube(x,y+s*4.86,DECK-0.02,9.7,0.05,0.035,a,NEON).amount(0.9);
    }
    let i=(seed-168)/127;let site=Site{x:x-0.55,y:y-0.55,h,seed,accent:a};let b=&mut cell.body;
    let green=class==Class::Old||(class==Class::Folder&&i%4==1);
    if green{
        b.cube(x,y,DECK-0.01,9.4,9.4,0.035,if class==Class::Old{0x6b7d42}else{0x55903f},GRASS).seed(seed);
        for k in 0..13{b.tree(x-4.2+r(k)*8.1,y+3.9+r(k+20)*0.6,0.7+r(k+40)*0.7,seed+k)}
    }
    match class{
        Class::Cache=>arch::factory(b,&mut cell.hits,&mut cell.vents,&Site{x,y,h,seed,accent:a}),
        Class::File=>{
            arch::vault(b,&mut cell.hits,&Site{x:x-0.3,y:y-0.3,..site});
            for j in 0..4u32{
                // Cooling units, like a small data centre.
                let cy=y-3.2+j as f32*1.9;b.cube(x+3.75,cy,DECK,1.1,1.3,0.55,0x5a6b76,CROWN).seed(seed+j);
                b.tube(x+3.75,cy,DECK+0.55,0.8,0.07,0x1b262e,METAL);b.cube(x+3.19,cy,DECK+0.36,0.03,1.0,0.04,a,NEON).amount(2.2);
            }
        }
        Class::Old=>{arch::relic(b,&mut cell.hits,&site);arch::annexes(b,&mut cell.hits,&Site{h:h*0.6,..site},true)}
        Class::Folder=>{cell.sign=arch::tower(b,&mut cell.hits,&site);arch::annexes(b,&mut cell.hits,&site,green)}
    }
    if class!=Class::Cache{
        for j in 0..9u32{
            let(dx,dy)=if j<4{(-3.5+j as f32*1.75,-4.3)}else{(-4.4,3.0-(j-4)as f32*1.35)};
            b.tree(x+dx,y+dy,0.62+r(j+60)*0.45,seed+j);
        }
    }
}
/// Glowing outline and light curtain around a parcel.
fn border(p:&mut Parts,x:f32,y:f32,c:u32,time:f32,k:f32){
    let pulse=0.86+0.14*(time*2.4).sin();
    for(i,s)in[-1.,1.].into_iter().enumerate(){
        p.cube(x+s*4.95,y,DECK-0.02,0.15,10.05,0.055,c,GLOW).amount(2.3*k*pulse);p.cube(x,y+s*4.95,DECK-0.02,10.05,0.15,0.055,c,GLOW).amount(2.3*k*pulse);
        p.sprite(air::CURTAIN,x,y+s*4.95,DECK,10.,2.5,c,0.42*k*pulse).style(3).seed(i as u32);
        let b=p.sprite(air::CURTAIN,x+s*4.95,y,DECK,10.,2.5,c,0.42*k*pulse);b.style(3).seed(i as u32+2);b.rot[1]=std::f32::consts::FRAC_PI_2;
    }
}
fn smoke(p:&mut Parts,[x,y,z,w]:Vent,time:f32,seed:u32){
    for j in 0..8u32{
        let f=(time*0.13+j as f32/8.+rnd(seed.wrapping_add((x*10.)as i32 as u32))).fract();let q=w*(0.9+f*3.4);
        let wave=0.35*f*(time*0.7+j as f32*2.1).sin();
        let b=p.sprite(air::PUFF,x+f*f*3.4+wave,y-f*f*2.1-f*0.3,z+f*3.9,q,q,0x98a0ad,0.44*smooth(f*7.)*(1.-f).powf(1.3));
        b.seed(seed+j*31).style(3);b.rest[3]=f*2.;
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn every_parcel_has_its_own_place(){
        let mut v=(0..LIMIT).map(|i|{let p=grid(i);(p.0 as i32,p.1 as i32)}).collect::<Vec<_>>();
        v.sort();v.dedup();assert_eq!(v.len(),LIMIT);
        for n in [0,1,2,9,10,50,LIMIT]{
            let edge=rings(n)as f32*12.+0.5;
            for i in 0..n{let(x,y)=grid(i);assert!(x.abs()<edge&&y.abs()<edge,"{n} items");}
        }
    }
    #[test]fn roofs_follow_the_data(){
        // Whatever the silhouette, the pickable top equals the height given by the size.
        for seed in 0..80u32{for h in [1.2,2.8,5.,9.,15.4]{for class in Class::ALL{
            let mut c=Cell::default();parcel(&mut c,0.,0.,seed*127+168,h,class,false);
            let top=c.hits.iter().map(|v|v.5).fold(0.,f32::max);
            assert!((top-h-DECK).abs()<0.2,"{class:?} seed {seed}: {top} for {h}");
            assert!(c.body.cube.iter().chain(&c.body.tube).all(|b|b.dim[..3].iter().all(|&v|v>0.&&v<20.)),"{class:?} {seed} {h}");
        }}}
    }
    #[test]fn land_without_data_is_built_from_the_centre(){
        for seed in 0..400{
            for far in [0.,0.5,1.,std::f32::consts::SQRT_2]{
                assert_eq!(settled(1.,far,seed),0.);assert_eq!(settled(0.,far,seed),1.);
                let steps:Vec<f32>=(0..=50).map(|i|settled(1.-i as f32/50.,far,seed)).collect();
                assert!(steps.windows(2).all(|p|p[0]<=p[1]),"{far} {steps:?}");
            }
            assert!(settled(0.5,0.3,seed)>settled(0.5,1.3,seed));
        }
    }
    #[test]fn rising_parts_keep_their_place_and_stay_finite(){
        for class in Class::ALL{
            let mut c=Cell::default();parcel(&mut c,24.,-12.,295,9.,class,false);let full=c.body.clone();
            let all=|p:&Parts|p.cube.iter().chain(&p.tube).chain(&p.leaf).chain(&p.air).copied().collect::<Vec<_>>();
            let mut same=full.clone();same.emerge(1.);
            for(a,b)in all(&full).iter().zip(all(&same)){
                assert!(a.base.iter().chain(&a.dim).chain(&a.color).zip(b.base.iter().chain(&b.dim).chain(&b.color)).all(|(u,v)|(u-v).abs()<1e-4));
            }
            for k in [0.,0.1,0.6]{
                let mut part=full.clone();part.emerge(k);assert_eq!(part.len(),full.len());
                for(a,b)in all(&full).iter().zip(all(&part)){
                    assert_eq!(a.base[..2],b.base[..2]);assert_eq!(a.dim[..2],b.dim[..2]);
                    assert!((b.base[2]-DECK).abs()<=(a.base[2]-DECK).abs()+1e-5);
                    assert!(a.dim[2]==0.||b.dim[2]>0.&&b.dim[2]<a.dim[2],"{class:?} {k}");
                }
            }
        }
    }
    #[test]fn bigger_is_taller(){assert!(height(900,1000)>height(500,1000)&&height(500,1000)>height(10,1000));}
}
