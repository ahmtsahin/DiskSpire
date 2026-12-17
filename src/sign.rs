//! Neon lettering for the rooftops. Glyphs are stored as signed distance fields, so one
//! small atlas stays sharp from any distance and can draw tube outlines and halos.
use std::collections::HashMap;
use crate::draw::{resolve,Patch,Shelf};
pub const SIZE:u32=1024;
const EM:f32=52.;
/// Distance in texels that maps to the full value range on each side of the outline.
pub const SPREAD:i32=7;
#[derive(Clone,Copy,Default)]
pub struct Letter{
    /// Atlas rectangle (x, y, w, h) in 0..1.
    pub uv:[f32;4],
    /// Offset of the lower left corner, size and advance, all in em units.
    pub left:f32,pub bottom:f32,pub w:f32,pub h:f32,pub advance:f32
}
pub struct Signs{map:HashMap<char,Letter>,shelf:Shelf,pub fresh:Vec<Patch>}
impl Default for Signs{fn default()->Self{Self{map:HashMap::new(),shelf:Shelf::new(SIZE),fresh:vec![]}}}
impl Signs{
    pub fn letter(&mut self,c:char)->Letter{
        if let Some(l)=self.map.get(&c){return *l}
        let(f,shown)=resolve(c);let(m,src)=f.rasterize(shown,EM);
        let mut out=Letter{advance:m.advance_width/EM,..Default::default()};
        if m.width>0&&m.height>0{
            let pad=SPREAD as usize+1;let(w,h)=(m.width+pad*2,m.height+pad*2);
            if let Some((x,y))=self.shelf.take(w as u32,h as u32){
                self.fresh.push(Patch{x,y,w:w as u32,h:h as u32,data:field(&src,m.width,m.height,pad)});
                let k=SIZE as f32;
                out.uv=[x as f32/k,y as f32/k,w as f32/k,h as f32/k];
                out.left=(m.xmin as f32-pad as f32)/EM;out.bottom=(m.ymin as f32-pad as f32)/EM;
                out.w=w as f32/EM;out.h=h as f32/EM;
            }
        }
        self.map.insert(c,out);out
    }
    pub fn width(&mut self,s:&str)->f32{s.chars().map(|c|self.letter(c).advance).sum()}
}
fn field(src:&[u8],w:usize,h:usize,pad:usize)->Vec<u8>{
    let(tw,th)=(w+pad*2,h+pad*2);
    let at=|x:i32,y:i32|{
        let(x,y)=(x-pad as i32,y-pad as i32);
        if x<0||y<0||x>=w as i32||y>=h as i32{0.}else{src[y as usize*w+x as usize]as f32/255.}
    };
    let mut out=vec![0u8;tw*th];
    for y in 0..th as i32{for x in 0..tw as i32{
        let own=at(x,y);let inside=own>=0.5;
        let mut best=SPREAD as f32+1.;
        for dy in -SPREAD..=SPREAD{for dx in -SPREAD..=SPREAD{
            let c=at(x+dx,y+dy);if(c>=0.5)==inside{continue}
            // Coverage refines the edge to a fraction of a texel.
            let edge=((c-0.5).abs()/((c-own).abs().max(0.001))).min(1.);
            best=best.min(((dx*dx+dy*dy)as f32).sqrt()-edge*0.999);
        }}
        let d=if inside{best}else{-best};
        out[y as usize*tw+x as usize]=((d/SPREAD as f32*0.5+0.5).clamp(0.,1.)*255.)as u8;
    }}
    out
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn letters_have_signed_distance(){
        let mut s=Signs::default();let l=s.letter('I');
        assert!(l.w>0.&&l.advance>0.1);assert_eq!(s.fresh.len(),1);
        let p=&s.fresh[0];
        let mid=p.data[(p.h/2*p.w+p.w/2)as usize];
        assert!(mid>128,"stem centre is inside");assert_eq!(p.data[0],0,"corner is far outside");
        s.letter('I');assert_eq!(s.fresh.len(),1);
        assert!(s.width("node_modules")>4.);assert_eq!(s.letter(' ').w,0.);
    }
}
