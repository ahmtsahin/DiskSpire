//! HUD geometry. Positions are virtual pixels (at least 1672 x 941); glyphs are
//! rasterised at their final size, so text stays sharp at every window size.
use std::{collections::HashMap,sync::OnceLock};
use bytemuck::{Pod,Zeroable};
use fontdue::{Font,FontSettings};
pub const W:f32=1672.;
pub const H:f32=941.;
pub type Pt=(f32,f32);
pub const WHITE:u32=0xffffff;
pub const ATLAS:u32=2048;
#[repr(C)]#[derive(Copy,Clone,Pod,Zeroable)]
pub struct Vert{pos:[f32;2],uv:[f32;2],color:[f32;4],kind:f32,ext:[f32;4]}
/// Pixels that still have to be copied into an atlas texture.
pub struct Patch{pub x:u32,pub y:u32,pub w:u32,pub h:u32,pub data:Vec<u8>}
#[derive(Clone,Copy,Default)]
struct Glyph{x:f32,y:f32,w:f32,h:f32,left:f32,top:f32}
/// Simple shelf packer shared by the HUD and the neon sign atlas.
pub struct Shelf{size:u32,x:u32,y:u32,row:u32}
impl Shelf{
    pub fn new(size:u32)->Self{Self{size,x:1,y:1,row:0}}
    pub fn take(&mut self,w:u32,h:u32)->Option<(u32,u32)>{
        if self.x+w+1>self.size{self.x=1;self.y+=self.row+1;self.row=0;}
        if self.y+h+1>self.size||w+2>self.size{return None}
        let at=(self.x,self.y);self.x+=w+1;self.row=self.row.max(h);Some(at)
    }
}
#[cfg(windows)]
fn load(_script:&str,files:&[&str])->Option<Font>{
    let dir=std::path::PathBuf::from(std::env::var_os("WINDIR").unwrap_or("C:\\Windows".into())).join("Fonts");
    files.iter().find_map(|f|Font::from_bytes(std::fs::read(dir.join(f)).ok()?,FontSettings{scale:64.,..Default::default()}).ok())
}
#[cfg(unix)]
fn load(script:&str,_files:&[&str])->Option<Font>{
    crate::platform::font_paths(script).into_iter().find_map(|(path,collection_index)|{
        let data=std::fs::read(path).ok()?;
        Font::from_bytes(data,FontSettings{collection_index,scale:64.,..Default::default()}).ok()
    })
}
pub fn font()->&'static Font{
    static F:OnceLock<Font>=OnceLock::new();
    F.get_or_init(||load("ui",&["seguisb.ttf","segoeuib.ttf","arialbd.ttf","arial.ttf"]).expect("No supported UI font found. Install a TrueType sans-serif font."))
}
/// Font and character that can actually show `c`.
pub fn resolve(c:char)->(&'static Font,char){
    static SYMBOLS:OnceLock<Option<Font>>=OnceLock::new();
    let f=font();if f.has_glyph(c){return(f,c)}
    if c.is_control(){return(f,'?')}
    // Lazily load the local script font only when an uncovered glyph is needed.
    if c as u32>=0x3000{
        static JA:OnceLock<Option<Font>>=OnceLock::new();
        static ZH:OnceLock<Option<Font>>=OnceLock::new();
        static KO:OnceLock<Option<Font>>=OnceLock::new();
        let japanese=||JA.get_or_init(||load("ja",&["meiryob.ttc","YuGothB.ttc","msgothic.ttc","NotoSansJP-VF.ttf"]));
        let chinese=||ZH.get_or_init(||load("zh",&["msyhbd.ttc","msyh.ttc","simsun.ttc","NotoSansSC-VF.ttf"]));
        let korean=||KO.get_or_init(||load("ko",&["malgunbd.ttf","malgun.ttf","NotoSansKR-VF.ttf"]));
        let current=crate::lang::CODES[crate::lang::current()];
        let primary=if ('가'..='힣').contains(&c)||current=="ko"{korean()}
            else if current=="ja"||('ぁ'..='ヿ').contains(&c){japanese()}else{chinese()};
        if let Some(s)=primary{if s.has_glyph(c){return(s,c)}}
        if let Some(s)=japanese(){if s.has_glyph(c){return(s,c)}}
        if let Some(s)=chinese(){if s.has_glyph(c){return(s,c)}}
    }
    if let Some(s)=SYMBOLS.get_or_init(||load("symbol",&["seguisym.ttf"])){if s.has_glyph(c){return(s,c)}}
    (f,'?')
}
pub struct Art{
    pub v:Vec<Vert>,
    /// Physical pixels per virtual pixel and the virtual size of the window.
    pub scale:f32,pub w:f32,pub h:f32,
    pub fresh:Vec<Patch>,
    /// Opacity of everything that is drawn next.
    pub fade:f32,locale:usize,
    glyphs:HashMap<(char,u16),Glyph>,advance:HashMap<char,f32>,shelf:Shelf,full:bool,
    /// Two lazily allocated, reusable RGB preview slots in the HUD atlas.
    photos:[Option<(u64,u32,u32)>;2],
}
fn rgba(c:u32,a:f32)->[f32;4]{[((c>>16)&255)as f32/255.,((c>>8)&255)as f32/255.,(c&255)as f32/255.,a.clamp(0.,1.)]}
pub fn quad(x:f32,y:f32,w:f32,h:f32)->[Pt;4]{[(x,y),(x+w,y),(x+w,y+h),(x,y+h)]}
impl Default for Art{
    fn default()->Self{Self{v:Vec::with_capacity(24576),scale:1.,w:W,h:H,fresh:vec![],fade:1.,locale:crate::lang::current(),glyphs:HashMap::new(),advance:HashMap::new(),shelf:Shelf::new(ATLAS),full:false,photos:[None;2]}}
}
impl Art{
    /// Virtual size and scale for a window, keeping the design area inside it.
    pub fn fit(w:u32,h:u32)->(f32,f32,f32){
        let k=(w as f32/W).min(h as f32/H).max(0.05);(w as f32/k,h as f32/k,k)
    }
    pub fn begin(&mut self,size:(f32,f32,f32)){
        let language=crate::lang::current();
        if language!=self.locale{self.full=true;self.locale=language;self.advance.clear()}
        if self.full||self.scale!=size.2{self.glyphs.clear();self.fresh.clear();self.shelf=Shelf::new(ATLAS);self.full=false;self.photos=[None;2];}
        (self.w,self.h,self.scale)=size;self.v.clear();self.fade=1.;
    }
    fn push(&mut self,corners:[Pt;4],uv:[Pt;4],colors:[[f32;4];4],kind:f32,ext:[f32;4]){
        // Glass keeps its tint and fades as a whole; everything else fades through its colour.
        let(k,mut ext)=(self.fade,ext);let glass=kind==7.;if glass{ext[3]=k;}
        for id in[0,1,2,2,3,0]{
            let mut color=colors[id];if !glass{color[3]*=k;}
            self.v.push(Vert{pos:corners[id].into(),uv:uv[id].into(),color,kind,ext});
        }
    }
    pub fn shape(&mut self,corners:[Pt;4],uv:[Pt;4],color:u32,a:f32,k:f32){
        if a>0.{self.push(corners,uv,[rgba(color,a);4],k,[0.;4])}
    }
    /// Quad with its own opacity at every corner.
    pub fn fade(&mut self,corners:[Pt;4],c:u32,a:[f32;4]){self.push(corners,[(0.,0.);4],a.map(|a|rgba(c,a)),0.,[0.;4])}
    pub fn rect(&mut self,x:f32,y:f32,w:f32,h:f32,c:u32,a:f32){self.shape(quad(x,y,w,h),[(0.,0.);4],c,a,0.)}
    /// The HUD atlas stores one channel per texel. Pack RGB as three vertical
    /// planes, with sampling bounded to texel centres to avoid color fringes.
    pub fn photo(&mut self,slot:usize,[x,y,w,h]:[f32;4],img:&image::RgbImage){
        let (width,height)=img.dimensions();
        if !(1..=384).contains(&width)||!(1..=240).contains(&height){return}
        let key=crate::scan::digest(&(width,height,img.as_raw()));
        let (u,v)=match self.photos[slot]{
            Some((_,u,v))=>(u,v),
            None=>match self.shelf.take(384,720){
                Some(at)=>at,
                None=>{self.full=true;return}
            }
        };
        if self.photos[slot].is_none_or(|(id,_,_)|id!=key){
            let mut data=Vec::with_capacity(img.as_raw().len());
            for c in 0..3{data.extend(img.pixels().map(|p|p[c]));}
            self.fresh.push(Patch{x:u,y:v,w:width,h:height*3,data});
            self.photos[slot]=Some((key,u,v));
        }
        let scale=(w/width as f32).min(h/height as f32);
        let (sw,sh)=(width as f32*scale,height as f32*scale);
        let dst=quad(x+(w-sw)*0.5,y+(h-sh)*0.5,sw,sh);
        let s=ATLAS as f32;
        let uv=quad((u as f32+0.5)/s,(v as f32+0.5)/s,(width-1)as f32/s,(height-1)as f32/s);
        self.push(dst,uv,[rgba(WHITE,1.);4],9.,[height as f32/s,0.,0.,0.]);
    }
    pub fn glow(&mut self,x:f32,y:f32,r:f32,s:f32,c:u32,a:f32){self.shape(quad(x-r,y-s,r*2.,s*2.),quad(0.,0.,1.,1.),c,a,3.)}
    pub fn disc(&mut self,x:f32,y:f32,r:f32,c:u32,a:f32){self.round(x-r,y-r,r*2.,r*2.,r,c,a)}
    /// Antialiased rounded box. `k` selects the fill: 5 solid, 6 outline, 7 frosted glass.
    fn rounded(&mut self,x:f32,y:f32,w:f32,h:f32,r:f32,t:f32,c:u32,a:f32,k:f32){
        if a<=0.||w<=0.||h<=0.{return}
        let m=1.5/self.scale;let(p,q)=(w*0.5+m,h*0.5+m);
        self.push(quad(x-m,y-m,w+2.*m,h+2.*m),[(-p,-q),(p,-q),(p,q),(-p,q)],[rgba(c,a);4],k,[w*0.5,h*0.5,r.min(w*0.5).min(h*0.5),t]);
    }
    pub fn round(&mut self,x:f32,y:f32,w:f32,h:f32,r:f32,c:u32,a:f32){self.rounded(x,y,w,h,r,0.,c,a,5.)}
    pub fn outline(&mut self,x:f32,y:f32,w:f32,h:f32,r:f32,t:f32,c:u32,a:f32){self.rounded(x,y,w,h,r,t,c,a,6.)}
    /// Blurred view of the city behind a tint. `a` is the tint strength.
    pub fn glass(&mut self,x:f32,y:f32,w:f32,h:f32,r:f32,c:u32,a:f32){self.rounded(x,y,w,h,r,0.,c,a,7.)}
    pub fn line(&mut self,p:Pt,q:Pt,w:f32,c:u32,a:f32){
        let(x,y)=(q.0-p.0,q.1-p.1);let len=(x*x+y*y).sqrt();if len<0.01||a<=0.{return}
        let(u,v)=(x/len,y/len);let m=1.5/self.scale;let(hl,hw)=(len*0.5,w*0.5);
        let mid=((p.0+q.0)*0.5,(p.1+q.1)*0.5);let(a0,b0)=(hl+hw+m,hw+m);
        let uv=[(-a0,-b0),(a0,-b0),(a0,b0),(-a0,b0)];
        let pos=uv.map(|(i,j)|(mid.0+u*i-v*j,mid.1+v*i+u*j));
        self.push(pos,uv,[rgba(c,a);4],5.,[hl+hw,hw,hw,0.]);
    }
    fn advance(&mut self,c:char)->f32{
        *self.advance.entry(c).or_insert_with(||{let(f,c)=resolve(c);f.metrics(c,64.).advance_width/64.})
    }
    pub fn width(&mut self,s:&str,size:f32)->f32{s.chars().map(|c|self.advance(c)).sum::<f32>()*size}
    fn glyph(&mut self,c:char,key:u16)->Glyph{
        if let Some(g)=self.glyphs.get(&(c,key)){return *g}
        let(f,shown)=resolve(c);let(m,data)=f.rasterize(shown,key as f32*0.25);
        let g=match self.shelf.take(m.width as u32,m.height as u32){
            Some((x,y))=>{
                if m.width>0&&m.height>0{self.fresh.push(Patch{x,y,w:m.width as u32,h:m.height as u32,data});}
                Glyph{x:x as f32,y:y as f32,w:m.width as f32,h:m.height as f32,left:m.xmin as f32,top:-(m.height as f32)-m.ymin as f32}
            }
            None=>{self.full=true;Glyph::default()}
        };
        self.glyphs.insert((c,key),g);g
    }
    pub fn text(&mut self,mut x:f32,y:f32,size:f32,c:u32,a:f32,s:&str){
        let k=self.scale;let key=(size*k*4.).round().clamp(20.,2400.)as u16;let base=(y*k).round();
        for ch in s.chars(){
            let g=self.glyph(ch,key);
            if g.w>0.{
                let dst=quad((x*k+g.left).round()/k,(base+g.top)/k,g.w/k,g.h/k);let s=ATLAS as f32;
                self.shape(dst,quad(g.x/s,g.y/s,g.w/s,g.h/s),c,a,2.);
            }
            x+=self.advance(ch)*size;
        }
    }
    pub fn label(&mut self,x:f32,y:f32,size:f32,c:u32,s:&str){self.text(x,y,size,c,1.,s)}
    pub fn center(&mut self,x:f32,y:f32,size:f32,c:u32,s:&str){let w=self.width(s,size);self.label(x-w*0.5,y,size,c,s)}
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn design_area_always_fits(){
        for(w,h)in[(1920,1080),(2560,1600),(3440,1440),(800,1200),(1280,720)]{
            let(vw,vh,k)=Art::fit(w,h);
            assert!(vw>=W-0.01&&vh>=H-0.01);
            assert!((vw*k-w as f32).abs()<0.1&&(vh*k-h as f32).abs()<0.1);
        }
    }
    #[test]fn glyphs_are_cached_per_size(){
        let mut a=Art::default();a.begin(Art::fit(1920,1080));
        a.label(10.,40.,20.,WHITE,"Ağaç Ağaç");let first=a.fresh.len();
        a.label(10.,90.,20.,WHITE,"Ağaç");assert_eq!(a.fresh.len(),first);
        a.label(10.,90.,31.,WHITE,"Ağaç");assert!(a.fresh.len()>first);
        assert!(a.width("ağaç",20.)>a.width("aa",20.));
        // Unknown characters fall back instead of disappearing.
        let(_,c)=resolve('\u{1}');assert_eq!(c,'?');
        a.begin(Art::fit(1280,720));assert!(a.v.is_empty()&&a.fresh.is_empty());
        // Everything the interface writes itself comes from the main font.
        for c in "İıöÖüÜçÇşŞĞğ·–…’›%+0123456789".chars(){assert!(font().has_glyph(c),"{c}");}
    }
}
