use crate::{app::*,city::Class,draw::*,fx,history,mood::Phase,scan::*,shell};
use Action::*;
mod activity;
mod archive;
mod analysis;
mod schedule;
mod storage;
mod vault;
mod reports;
mod dates;
mod insights;
mod guide;
mod demos;
use std::sync::atomic::Ordering;
const BG:u32=0x071325;
const INK:u32=0x14263e;
const LINE:u32=0x36506f;
const MUTE:u32=0xb4c6dd;
const MINT:u32=0x60f1c7;
const GOLD:u32=0xffbc55;
const LOSS:u32=0xff9971;
const FAINT:u32=0x8ba4c2;
/// Vertical start of the design area below the top bar, and of the timeline.
const HEAD:f32=78.;
const FOOT:f32=865.;
/// `dx` and `dy` move right and bottom anchored groups when the window has another shape.
struct Paint<'a>{a:&'a mut Art,z:&'a mut Vec<Zone>,s:&'a App,dx:f32,dy:f32}
pub fn demo_button(s:&App,a:&mut Art,z:&mut Vec<Zone>){
    let(dx,dy)=(a.w-W,a.h-H);
    Paint{a,z,s,dx,dy}.city_demo();
}
pub fn paint(s:&App,a:&mut Art,z:&mut Vec<Zone>){
    let(dx,dy)=(a.w-W,a.h-H);
    let mut p=Paint{a,z,s,dx,dy};
    if s.archive.is_some(){
        p.archive_view();
    }else if let Some(kind)=s.demo_picker{
        p.demos(kind);
        return
    }else if s.welcome{
        p.welcome();
    }else if let Some(panel)=&s.insights{
        p.insights(panel);
    }else if let Some(session)=&s.monitor {
        if let Some(range)=session.analysis() {
            p.analysis(session,range);
        }else{p.activity(session);}
    }else{
        p.shade();p.labels();p.legend();p.top();p.highlight();p.timebar();
        if s.side{p.sidebar()}
        if s.dialog==Dialog::None&&!s.busy(){p.notices();}
        if s.dialog!=Dialog::None||s.busy(){p.overlay()}
    }
    if let Some(page)=s.guide{p.guide(page);}
    else if (s.monitor.is_some()||s.insights.is_some()) && p.z.iter().any(|z|z.4==Guide&&z.hit(s.mouse)){
        let text=tr!(GuideOpen);
        let w=p.a.width(text,17.)+36.;
        p.pane(483.,93.,w,42.,10.,0.97);
        p.text(501.,121.,17.,MINT,text);
    }
}
fn fit(a:&mut Art,s:&str,w:f32,size:f32)->String{
    if a.width(s,size)<=w{return s.into()}
    let mut out=String::new();let mut width=a.width("…",size);
    for c in s.chars(){
        width+=a.width(c.encode_utf8(&mut [0;4]),size);if width>w{break}
        out.push(c)
    }
    out.push('…');out
}
/// Reserve room for the whole shortcut, including its closing parenthesis,
/// even when a long translation needs an ellipsis at minimum button size.
fn shortcut_label(a:&mut Art,label:&str,key:&str,w:f32)->String{
    let suffix=format!(" ({key})");
    let room=w-15.-a.width(&suffix,13.);
    let mut text=fit(a,label,room,13.);
    text.push_str(&suffix);
    text
}
#[test]
fn shortcut_stays_visible_when_the_label_is_long(){
    let mut art=Art::default();
    assert_eq!(shortcut_label(&mut art,"Search","K",108.),"Search (K)");
    assert_eq!(shortcut_label(&mut art,"Ara","K",108.),"Ara (K)");
    for key in ["K","J","F1","Esc"]{
        let text=shortcut_label(&mut art,"A very long translated label",key,108.);
        assert!(text.ends_with(&format!("… ({key})")));
        assert!(art.width(&text,13.)<=94.);
    }
}
fn tail(a:&mut Art,s:&str,w:f32,size:f32)->String{
    if a.width(s,size)<=w{return s.into()}
    let rev:String=s.chars().rev().collect();fit(a,&rev,w,size).chars().rev().collect()
}
/// Name and size above a building, with a line to its roof. `area` holds the
/// left, top, right and bottom limits of the box.
pub fn callout(a:&mut Art,area:[f32;4],(x,y):Pt,name:&str,value:&str,size:f32,color:u32){
    let k=size/22.;let name=fit(a,name,280.*k,size);
    let width=a.width(&name,size)+a.width(value,size)+55.*k;let tall=49.*k;
    let left=(x-width*0.5).clamp(area[0],(area[2]-width).max(area[0]));
    let top=(y-81.*k).clamp(area[1],(area[3]-tall).max(area[1]));
    a.line((left+width*0.5,top+tall),(x,y+8.),2.*k,color,0.84);a.disc(x,y+8.,5.*k,color,1.);
    a.glass(left,top,width,tall,11.*k,BG,0.95);a.outline(left,top,width,tall,11.*k,k,LINE,0.62);
    a.outline(left,top,width,tall,11.*k,1.4*k,color,0.95);
    a.label(left+18.*k,top+33.*k,size,WHITE,&name);
    let end=a.width(value,size);a.label(left+width-18.*k-end,top+33.*k,size,color,value);
}
pub fn num(n:u64)->String{
    let s=n.to_string();let mut out=String::new();
    for (i,c) in s.chars().enumerate(){if i>0&&(s.len()-i)%3==0{out.push(crate::lang::separator())}out.push(c)}out
}
/// Unlike protected folders, a failing drive needs attention.
pub fn drive_note(t:&Tree)->Option<String>{
    let n=t.space.drive_errors;
    (n>0&&!t.historical).then(||format!("{}  ·  {}",msg!(DriveErrors,num(n.into())),tr!(DriveAdvice)))
}
fn scan_clock(seconds:f32)->String{
    let ticks=(f64::from(seconds)*100.).round() as u64;
    crate::lang::decimal(&format!("{:02}:{:02}.{:02}",ticks/6000,ticks/100%60,ticks%100))
}
fn method_label(method:Method)->&'static str{
    match method{
        Method::Automatic=>tr!(Auto),
        Method::Standard=>tr!(Standard),
        Method::Mft=>tr!(NtfsAdmin),
    }
}
fn path_lines(a:&mut Art,s:&str,w:f32,k:f32)->Vec<String>{
    let mut v=vec![];let mut w0=0.;let mut row=String::new();
    for c in s.chars(){
        let q=a.width(c.encode_utf8(&mut [0;4]),k);
        if w0+q>w{v.push(std::mem::take(&mut row));w0=0.;}
        row.push(c);w0+=q;
    }
    v.push(row);v
}
pub fn point_index(s:&App,m:Pt)->Option<usize>{
    let n=s.series.len();let (l,r)=(168.,784.+s.view.0-W);
    if n<2||m.0<l-12.||m.0>r+12.||m.1<=FOOT+s.view.1-H||m.1>=s.view.1{return None}
    Some((((m.0-l)/(r-l)*(n-1)as f32).round().max(0.)as usize).min(n-1))
}
pub fn speed_note(threads:usize,battery:bool)->String{
    let actual=worker_count(threads,battery);
    if threads!=0{msg!(ManualNote,actual)}
    else if battery{msg!(BatteryNote,actual)}
    else{msg!(AutoNote,actual)}
}
fn mix(a:u32,b:u32,t:f32)->u32{
    [16,8,0].iter().fold(0,|o,&s|{let(x,y)=(((a>>s)&255)as f32,((b>>s)&255)as f32);o|(((x+(y-x)*t).round()as u32)<<s)})
}
impl Paint<'_>{
    fn city_demo(&mut self) {
        let fade=self.a.fade;
        self.a.fade=1.;
        self.key_button(253.,802.+self.dy,302.-self.squeeze(),51.,Demos,tr!(CityDemo),"B",MINT,true);
        self.a.fade=fade;
    }
    /// The sample city has a fourth button in the bottom row. With the list
    /// open, the view buttons on its right need a part of that room.
    fn squeeze(&self)->f32{if self.s.side{38.}else{0.}}
    fn zone(&mut self,x:f32,y:f32,w:f32,h:f32,k:Action){
        self.z.push(Zone(x,y,w,h,k))
    }
    fn over(&self,x:f32,y:f32,w:f32,h:f32)->bool{Zone(x,y,w,h,Nothing).hit(self.s.mouse)}
    fn text(&mut self,x:f32,y:f32,sz:f32,c:u32,s:&str){self.a.label(x,y,sz,c,s)}
    fn bounded(&mut self,x:f32,y:f32,sz:f32,c:u32,s:&str,max:f32){
        let size=sz.min(max/self.a.width(s,1.).max(1.));
        self.text(x,y,size,c,s)
    }
    fn end(&mut self,x:f32,y:f32,sz:f32,c:u32,s:&str){let w=self.a.width(s,sz);self.text(x-w,y,sz,c,s)}
    fn cn(&mut self,x:f32,y:f32,sz:f32,c:u32,s:&str){self.a.center(x,y,sz,c,s)}
    /// Frosted panel with a hairline edge.
    fn pane(&mut self,x:f32,y:f32,w:f32,h:f32,r:f32,tint:f32){
        self.a.glass(x,y,w,h,r,BG,tint);self.a.outline(x,y,w,h,r,1.,LINE,0.62);
    }
    fn key_button(&mut self,x:f32,y:f32,w:f32,h:f32,act:Action,label:&str,key:&str,c:u32,filled:bool){
        let text=shortcut_label(self.a,label,key,w);
        self.button(x,y,w,h,act,&text,c,filled)
    }
    fn button(&mut self,x:f32,y:f32,w:f32,h:f32,act:Action,s:&str,c:u32,filled:bool){
        let enabled=act!=Nothing;let over=enabled&&self.over(x,y,w,h);let r=h*0.26;
        let sz:f32=if h>=50.{21.}else if h>=39.{18.4}else{16.6};
        let sz=sz.min(((w-15.)/self.a.width(s,1.).max(1.)).max(13.));
        let fg=if filled&&enabled{
            if over{self.a.glow(x+w*0.5,y+h*0.5,w*0.62,h*1.05,c,0.22);}
            self.a.round(x,y,w,h,r,if over{mix(c,WHITE,0.35)}else{c},1.);
            self.a.round(x+1.5,y+1.5,w-3.,h*0.46,r*0.9,WHITE,0.13);BG
        }else{
            self.a.round(x,y,w,h,r,if over{0x2b4a6c}else{INK},if enabled{if over{0.96}else{0.80}}else{0.42});
            let accent=c==MINT||c==GOLD;
            self.a.outline(x,y,w,h,r,1.3,if over||accent{c}else{LINE},if !enabled{0.35}else if over{1.}else{0.85});
            if enabled{c}else{FAINT}
        };
        let label=fit(self.a,s,w-14.,sz);self.cn(x+w*0.5,y+h*0.5+sz*0.345,sz,fg,&label);
        self.zone(x,y,w,h,act)
    }
    fn cube(&mut self,x:f32,y:f32,k:f32,c:u32){
        let p=|i:f32,j:f32|(x+i*k,y+j*k);
        for (u,v)in [(p(-0.89,-0.5),p(0.,-1.)),(p(0.,-1.),p(0.89,-0.5)),(p(0.89,-0.5),p(0.89,0.5)),(p(0.89,0.5),p(0.,1.)),(p(0.,1.),p(-0.89,0.5)),(p(-0.89,0.5),p(-0.89,-0.5)),(p(0.,0.),p(-0.89,-0.5)),(p(0.,0.),p(0.89,-0.5)),(p(0.,0.),p(0.,1.))]{
            self.a.line(u,v,(k*0.14).max(1.3),c,1.);
        }
    }
    /// Check mark drawn as two strokes, so no symbol font has to be loaded for it.
    fn tick(&mut self,x:f32,y:f32,c:u32){
        self.a.line((x-7.,y+0.5),(x-2.,y+5.5),2.6,c,1.);self.a.line((x-2.,y+5.5),(x+8.,y-6.),2.6,c,1.);
    }
    /// Darkens only the corner behind the headline instead of the whole lower city.
    fn shade(&mut self){
        let h=self.a.h;let w=self.s.clear();
        self.a.shape(quad(0.,h-560.,900f32.min(w),560.),quad(1.,0.,-1.,1.),0x020812,0.92,8.);
        self.a.shape(quad(0.,h-230.,w,230.),quad(0.,0.,1.,1.),0x030b1a,0.55,1.);
        self.a.shape(quad(0.,HEAD,w,130.),quad(0.,1.,1.,-1.),0x030b1a,0.42,1.);
    }
    fn top(&mut self){
        let s=self.s;let dx=self.dx;self.zone(0.,0.,self.a.w,HEAD+1.,Nothing);
        self.a.glass(0.,0.,self.a.w,HEAD,0.,BG,0.80);self.a.rect(0.,HEAD-1.,self.a.w,1.,LINE,0.8);
        self.a.glow(42.,38.,44.,44.,MINT,0.16);self.cube(42.,38.,19.,MINT);
        self.bounded(76.,48.5,29.,WHITE,"DiskSpire",142.);
        self.a.rect(232.,20.,1.,38.,LINE,1.);
        let name=if s.past.is_some(){tr!(History)}else if s.live.sample{tr!(SampleCity)}else{tr!(Location)};
        let scope=if s.live.sample&&s.past.is_none(){name.into()}else{format!("{}   ·   {}",name,size(s.tree().at(s.folder).bytes))};
        self.text(255.,30.,14.2,if s.live.sample||s.past.is_some(){GOLD}else{MINT},&scope);
        self.crumbs(255.,57.,20.,if s.folder!=0||s.tab!=Tab::Files{262.}else{352.});
        if s.folder!=0||s.tab!=Tab::Files{self.button(530.,19.,79.,40.,Parent,tr!(Back),WHITE,false)}
        if s.past.is_none(){
            self.key_button(620.,17.,121.,45.,Live,tr!(LiveCity),"V",MINT,false);
            if self.over(620.,17.,121.,45.) && s.dialog==Dialog::None && !s.busy() {
                let tip=if s.live.sample {tr!(LivePick)}else{tr!(LivePickHint)};
                let w=self.a.width(tip,18.)+34.;
                self.pane(620.,73.,w,44.,9.,0.96);
                self.text(637.,102.,18.,WHITE,tip);
            }
        }
        let(all,free)=s.cap;
        if s.live.sample{
            self.key_button(754.+dx,17.,197.,45.,Guide,tr!(GuideColors),"F1",MINT,false);
        }else if all>0{
            let x=754.+dx;let used=all.saturating_sub(free);let share=(used as f64/all as f64)as f32;let low=free<all/10;
            if s.past.is_none(){self.zone(x,7.,195.,65.,SpaceReport);}
            self.text(x,28.,16.,WHITE,&format!("{} / {}",size(used),size(all)));
            let mut label=msg!(Free,size(free));
            if low{label.push_str("   ·   ");label.push_str(tr!(Low));}
            self.bounded(x,67.,14.5,if low{GOLD}else{MUTE},&label,195.);
            self.a.round(x,37.,193.,8.,4.,if low{0x4a3a22}else{0x1d4a4a},1.);
            self.a.round(x,37.,(193.*share).max(8.),8.,4.,if low{GOLD}else{MINT},1.);
        }
        self.button(965.+dx,17.,139.,45.,Folder,tr!(PickFolder),MINT,true);
        self.button(1113.+dx,17.,96.,45.,Disks,tr!(Disks),WHITE,false);
        self.button(1218.+dx,17.,91.,45.,Refresh,tr!(Refresh),WHITE,false);
        self.button(1318.+dx,17.,84.,45.,Info,if s.side{tr!(Hide)}else{tr!(List)},WHITE,false);
        self.button(1411.+dx,17.,103.,45.,Settings,tr!(Settings),WHITE,false);
        self.button(1523.+dx,17.,128.,45.,Full,if s.full{tr!(Window)}else{tr!(Fullscreen)},WHITE,false);
        if s.past.is_none(){
            let x=s.clear()-614.;
            self.pane(x,96.,592.,62.,14.,0.92);
            self.key_button(x+8.,104.,108.,46.,Search,tr!(SearchFiles),"K",MINT,false);
            self.key_button(x+124.,104.,139.,46.,Duplicates,tr!(Copies),"U",WHITE,false);
            self.key_button(x+271.,104.,118.,46.,Forecast,tr!(Predict),"Y",WHITE,false);
            self.key_button(x+397.,104.,187.,46.,CompareDates,tr!(CompareDates),"T",MINT,false);
            let unread=s.alerts.unread();
            let label=if unread>0{msg!(AlertNew,unread)}else{tr!(AlertsTitle).to_owned()};
            self.pane(x,164.,592.,57.,13.,0.92);
            self.key_button(x+8.,171.,145.,43.,SpaceReport,tr!(SpaceTitle),"M",WHITE,false);
            self.key_button(x+161.,171.,188.,43.,Alerts,&label,"J",if unread>0{GOLD}else{WHITE},unread>0);
            self.key_button(x+357.,171.,115.,43.,Reports,tr!(ReportsTitle),"X",WHITE,false);
            self.key_button(x+480.,171.,104.,43.,Vault,tr!(VaultShort),"Z",MINT,false);
        }else{
            self.key_button(s.clear()-268.,102.,244.,48.,CompareDates,tr!(CompareDates),"T",MINT,false);
        }
    }
    /// Clickable path. Middle folders collapse when the line gets too long.
    fn crumbs(&mut self,x:f32,y:f32,sz:f32,room:f32){
        let s=self.s;let t=s.tree();let mut chain=vec![];let mut id=s.folder;
        while id!=0{chain.push(id);id=t.at(id).parent}
        let root=t.root.display().to_string();
        if chain.is_empty(){let p=tail(self.a,&root,room,sz);self.text(x,y,sz,WHITE,&p);return}
        chain.push(0);chain.reverse();
        let mut names:Vec<(String,Option<Id>)>=chain.iter().map(|&i|if i==0{(tail(self.a,&root,150.,sz),Some(0))}else{let n=t.at(i).title();(fit(self.a,&n,190.,sz),Some(i))}).collect();
        let gap=self.a.width("  ›  ",sz);
        while names.len()>2&&names.iter().map(|n|self.a.width(&n.0,sz)+gap).sum::<f32>()-gap>room{
            if names[1].1.is_none(){if names.len()==3{break}names.remove(2);}else{names[1]=("…".into(),None);}
        }
        let mut at=x;let last=names.len()-1;
        for(i,(name,id))in names.iter().enumerate(){
            let w=self.a.width(name,sz);let act=if i<last&&s.past.is_none(){id.map_or(Nothing,Jump)}else{Nothing};
            let hot=act!=Nothing&&self.over(at-4.,y-20.,w+8.,28.);
            self.text(at,y,sz,if i==last{WHITE}else if hot{MINT}else{MUTE},name);
            if act!=Nothing{if hot{self.a.rect(at,y+4.,w,1.3,MINT,0.9);}self.zone(at-4.,y-20.,w+8.,28.,act);}
            at+=w;if i<last{self.text(at,y,sz,FAINT,"  ›  ");at+=gap;}
        }
    }
    // Keep the result visible below the legend even when the sidebar is open.
    // This is a label, not a clickable zone over the city.
    fn scan_result(&mut self,x:f32,y:f32){
        let s=self.s;
        let mode=s.live.method;
        let color=if mode==Method::Mft{GOLD}else{MINT};
        let clock=scan_clock(s.live.elapsed);
        let method=method_label(mode);
        let label=tr!(NtfsTime);
        let first=self.a.width(label,16.).min(160.);
        let digits=self.a.width(&clock,21.).min(132.);
        let left=x+44.+first+13.+digits+17.;
        let last=self.a.width(method,16.).min(136.);
        self.pane(x,y,left-x+last+33.,45.,12.,0.92);
        let (cx,cy)=(x+23.,y+23.);
        self.a.outline(cx-8.,cy-8.,16.,16.,8.,1.7,color,1.);
        self.a.round(cx-3.,cy-12.,6.,2.,1.,color,1.);
        self.a.line((cx,cy),(cx+3.,cy-4.),1.8,color,1.);
        self.bounded(x+44.,y+28.,16.,MUTE,label,first);
        self.bounded(x+57.+first,y+30.,21.,WHITE,&clock,digits);
        self.a.rect(left,y+11.,1.,23.,LINE,0.9);
        self.bounded(left+16.,y+28.,16.,color,method,last);
    }
    /// What the colours mean and how the current level is divided between them.
    fn legend(&mut self){
        let s=self.s;
        let visible=s.shares.iter().copied().fold(0u64,u64::saturating_add);
        // History stores the full root size but only the largest 512 children.
        // A cache or cart view deliberately covers only its own selection.
        let other=s.unlisted_bytes();
        let total=visible+other;
        let mut items:Vec<_>=Class::ALL.iter().enumerate()
            .map(|(i,c)|(c.color(),s.shares[i],c.name(),size(s.shares[i]))).collect();
        if other>0 {items.push((MUTE,other,tr!(RangeOther),size(other)));}
        // Fit all translated labels and sizes to the space left by the sidebar.
        let (x,y)=(24.,96.);
        let parts=items.iter().filter(|i|i.1>0).count() as f32;
        let fixed=36.+18.*items.len() as f32+24.*(items.len()-1) as f32+7.*parts;
        let units: f32=items.iter().map(|(_,b,n,v)|self.a.width(n,1.)+
            if *b>0 {self.a.width(v,1.)} else {0.}).sum();
        let room=if s.past.is_some(){282.}else{630.}+69.;
        let font=15.5f32.min((s.clear()-room-x-fixed)/units.max(1.));
        let compact=font<13. && items.len()==4;
        let w=if compact{s.clear()-room-x}else{fixed+font*units};
        self.pane(x,y,w+69.,64.,13.,0.82);
        self.zone(x,y,w+69.,64.,Guide);
        self.guide_icon(x+w-2.,y+11.);
        let result=!s.live.sample && s.past.is_none() && !s.busy();
        if result{self.scan_result(x,y+72.);}
        if s.guide.is_none() && s.dialog==Dialog::None && self.over(x,y,w+69.,64.){
            let tip=format!("{} (F1)",tr!(GuideWhat));
            let width=(self.a.width(&tip,17.)+36.).min(w+69.);
            let top=y+if result{125.}else{72.};
            self.pane(x,top,width,39.,10.,0.98);
            self.bounded(x+18.,top+26.,17.,MINT,&tip,width-36.);
        }
        if total>0{
            let free=w-36.-2.5*(parts-1.);
            let floor=4.;let scale=(free-floor*parts)/total as f32;let mut at=x+18.;
            for (c,b,_,_) in &items{if *b>0{let l=floor+*b as f32*scale;self.a.round(at,y+if compact{7.}else{14.},l,8.,4f32.min(l*0.5),*c,1.);at+=l+2.5;}}
        }else{self.a.round(x+18.,y+14.,w-36.,8.,4.,LINE,0.6);}
        if compact{
            for (i,(c,b,n,v)) in items.iter().enumerate(){
                let base=x+18.+(i%2)as f32*(w*0.5-6.);
                let top=y+if total>0{32.}else{39.}+(i/2)as f32*19.;
                self.a.round(base,top-10.,9.,9.,3.,*c,if *b>0{1.}else{0.5});
                self.bounded(base+16.,top,14.4,if *b>0{WHITE}else{FAINT},&format!("{n}  {v}"),w*0.5-39.);
            }
            return
        }
        let mut at=x+18.;
        for (c,b,n,v) in items {
            let a=if b>0{1.}else{0.45};
            self.a.round(at,y+37.,11.,11.,3.5,c,a);self.a.text(at+18.,y+48.,font,WHITE,a,n);
            at+=18.+self.a.width(n,font);
            if b>0{self.a.text(at+7.,y+48.,font,FAINT,1.,&v);at+=7.+self.a.width(&v,font);}
            at+=24.;
        }
    }
    fn labels(&mut self){
        let s=self.s;let a=s.id();let right=s.clear()-20.;let floor=FOOT+self.dy;
        for &(id,(x,y))in &s.scene.labels{
            let primary=id==a;
            if !primary&&s.hover!=Some(id){continue}
            if y>floor||x<0.||x>right||y<HEAD-40.{continue}
            let n=s.tree().at(id);let name=n.title();let c=if primary{GOLD}else{MINT};
            let born=s.fx.filter(|_|primary).map(|f|s.time-f).filter(|&t|t>fx::BIRTH);
            let(head,value)=(fit(self.a,&name,270.,20.),if born.is_some(){tr!(Park).into()}else if n.alias(){tr!(HardLink).into()}else{size(n.bytes)});
            let c=if born.is_some(){MINT}else{c};
            let class=Class::of(n,s.tree().as_of);
            let category=class.name();
            let extra=if s.hover==Some(id)&&born.is_none(){self.a.width(category,16.)+33.}else{0.};
            let(wh,wv)=(self.a.width(&head,20.),self.a.width(&value,20.));let w=wh+wv+48.+extra;
            let px=if primary{x-w-58.}else{x+36.}.clamp(22.,(right-w).max(22.));
            let top=if s.past.is_none() && s.archive.is_none() && (!s.live.sample||px+w>s.clear()-615.){229.}else{176.};
            let py=(y-if primary{92.}else{66.}).clamp(top,floor-130.);
            self.a.line((if px>x{px+16.}else{px+w-16.},py+42.),(x,y+18.),1.6,c,0.9);
            self.a.glow(x,y+18.,15.,15.,c,0.45);self.a.disc(x,y+18.,6.,BG,0.9);self.a.disc(x,y+18.,4.2,c,1.);
            self.a.glass(px,py,w,43.,11.,BG,0.78);self.a.outline(px,py,w,43.,11.,1.5,c,0.95);
            if extra>0.{
                self.a.disc(px+20.,py+22.,5.,class.neon(),1.);
                self.text(px+31.,py+27.,16.,class.neon(),category);
                self.a.rect(px+extra+5.,py+11.,1.,21.,LINE,0.95);
            }
            self.text(px+17.+extra,py+28.5,20.,WHITE,&head);self.text(px+w-17.-wv,py+28.5,20.,c,&value);
        }
    }
    fn highlight(&mut self){
        let s=self.s;let id=s.id();let dy=self.dy;let edge=s.clear();
        let t=s.fx.map(|f|s.time-f);
        let mut title=if s.tab==Tab::Cart{tr!(TotalSelected)}else{tr!(SelectedSize)};
        let mut col=MINT;let mut value=s.shown as u64;
        let mut subtitle=if s.live.sample&&id>0{tr!(DemoHint).into()}else if id>0{format!("{}   ·   {}",s.tree().at(id).title(),msg!(FileCount,num(s.tree().at(id).files as u64)))}else{tr!(NoItems).into()};
        if let Some(dt)=t{
            let f=((dt-fx::CHARGE)/fx::FALL).clamp(0.,1.)as f64;
            value=(s.weight(&s.marked)as f64*(f*f*(3.-2.*f)))as u64;
            title=if s.pending_refresh{tr!(Moved)}else{tr!(Preview)};
            subtitle=if s.pending_refresh{tr!(NotFreed).into()}else{tr!(Simulation).into()};
        }else if s.past.is_some(){
            title=tr!(PastSize);col=GOLD;
            if id>0{
                let old=s.tree().at(id).bytes;
                subtitle=match s.comparison{
                    Some(now)=>msg!(Change,size(now),format!("{}{}",if now>=old{"+"}else{"–"},size(now.abs_diff(old)))),
                    None=>tr!(Missing).into(),
                }
            }
        }
        else if id!=0&&s.tree().at(id).old(){title=tr!(Stale);}
        if id==0{
            title=if s.tab==Tab::Cart{tr!(EmptyCart)}else if s.tab==Tab::Caches{tr!(NoCache)}else{tr!(EmptyFolder)};
        }
        self.text(40.,670.+dy,22.,0xe6f0ff,title);
        let display=if t.is_some(){format!("+{}",size(value))}else if id!=0&&s.tree().at(id).alias(){
            subtitle=tr!(HardWarning).into();tr!(HardLink).to_owned()
        }else{size(value)};
        let wide=self.a.width(&display,80.);self.a.glow(38.+wide*0.5,722.+dy,wide*0.75,78.,col,0.10);
        self.bounded(35.,749.+dy,80.,col,&display,705.);
        let line=fit(self.a,&subtitle,680.,20.);self.text(41.,783.+dy,20.,0xcfe0f5,&line);
        let y=802.+dy;
        let button=if t.is_none(){tr!(PreviewBtn)}else{tr!(Rebuild)};
        self.button(39.,y,201.,51.,if id==0{Nothing}else{Preview},button,MINT,!s.live.sample&&t.is_none()&&s.past.is_none());
        if s.live.sample && s.past.is_none(){
            self.city_demo();
            self.button(566.-self.squeeze(),y,202.,51.,Folder,tr!(OwnFolder),WHITE,false);
        }else if s.live.sample{
            self.button(253.,y,226.,51.,Folder,tr!(OwnFolder),MINT,true);
        }else if s.past.is_some(){
            self.button(254.,y,180.,51.,Today,tr!(ReturnToday),MINT,true)
        }else{
            let selected=s.cart.contains(&id);
            self.button(254.,y,205.,51.,if shell::allowed(&s.live,id){Toggle}else{Nothing},if selected{tr!(Remove)}else{tr!(Add)},WHITE,false);
            self.button(472.,y,187.,51.,Cart,&format!("{} ({})",tr!(Cleanup),s.cart.len()),GOLD,false);
        }
        if id!=0&&s.past.is_none(){
            let at=if s.live.sample{779.-self.squeeze()}else{670.};
            self.button(at,y,162.,51.,if s.exporting||s.busy(){Nothing}else{Clip},if s.exporting{tr!(Preparing)}else{tr!(SaveClip)},WHITE,false);
        }
        if !s.side{
            self.a.glass(edge-552.,727.+dy,534.,66.,13.,BG,0.52);
            let fs=17.0f32.min(494./self.a.width(tr!(PanHelp),1.));self.end(edge-32.,753.+dy,fs,0xdfeafa,tr!(PanHelp));
            let fs=17.0f32.min(494./self.a.width(tr!(ClickHelp),1.));self.end(edge-32.,779.+dy,fs,MUTE,tr!(ClickHelp));
            self.button(edge-377.,y+1.,158.,49.,Overhead,if s.over{tr!(View3D)}else{tr!(TopView)},WHITE,false);
            self.button(edge-207.,y+1.,175.,49.,Reset,tr!(Center),WHITE,false);
        }else{
            self.button(edge-275.,y+1.,130.,49.,Overhead,if s.over{"3D"}else{tr!(TopView)},WHITE,false);
            self.button(edge-135.,y+1.,116.,49.,Reset,tr!(Center),WHITE,false);
        }
    }
    fn timebar(&mut self){
        let s=self.s;let(dx,dy)=(self.dx,self.dy);let top=FOOT+dy;let w=self.a.w;
        self.a.glass(0.,top,w,H-FOOT,0.,BG,0.82);self.zone(0.,top,w,H-FOOT,Nothing);self.a.rect(0.,top,w,1.,LINE,0.8);
        if s.series.len()>1{self.chart(top)}else{
            self.text(27.,top+33.,18.,WHITE,tr!(History30));
            self.bounded(27.,top+58.,16.,MUTE,tr!(NextScan),390.);
            let text=msg!(Stats,num(s.ids.len()as u64),num(s.tree().at(s.folder).files as u64),num(s.tree().at(s.folder).skipped as u64));
            self.bounded(439.,top+43.,18.,if s.tree().at(0).skipped>0{GOLD}else{MUTE},&text,698.+dx);
        }
        let y=top+17.;
        if s.past.is_some(){self.button(1152.+dx,y,104.,42.,Today,tr!(Today),MINT,true);}
        else if !s.live.sample{self.button(1152.+dx,y,104.,42.,Demo,tr!(Demo),WHITE,false);}
        // Time of day.
        let x=1272.+dx;self.a.round(x,y,264.,42.,11.,INK,0.85);self.a.outline(x,y,264.,42.,11.,1.2,LINE,0.8);
        for(i,p)in Phase::ALL.into_iter().enumerate(){
            let at=x+4.+i as f32*86.;let on=s.phase==p;let hot=self.over(at,y+4.,84.,34.);
            if on{self.a.round(at,y+4.,84.,34.,8.,0x2c5273,1.);self.a.outline(at,y+4.,84.,34.,8.,1.2,MINT,0.9);}else if hot{self.a.round(at,y+4.,84.,34.,8.,0x223d5c,1.);}
            let sz=16.8f32.min(76./self.a.width(p.name(),1.));self.cn(at+42.,y+27.,sz,if on{MINT}else{WHITE},p.name());self.zone(at,y,86.,42.,Light(p));
        }
        self.button(1550.+dx,y,46.,42.,Less,"–",WHITE,false);
        self.button(1603.+dx,y,46.,42.,More,"+",WHITE,false);
    }
    /// Total size over the last 30 days. Points are clickable.
    fn chart(&mut self,top:f32){
        let s=self.s;let n=s.series.len();let(l,r)=(168.,784.+self.dx);let(hi,lo)=(top+13.,top+62.);
        let(min,max)=s.series.iter().fold((u64::MAX,0),|(a,b),&v|(a.min(v),b.max(v)));
        // An area needs a zero baseline. Small changes are drawn as a line on their own scale.
        let area=min as f64<=max as f64*0.8;let pad=((max-min)as f64*0.25).max(max as f64*0.002).max(1.);
        let(y0,y1)=if area{(0.,max as f64)}else{(min as f64-pad,max as f64+pad)};
        let x=|i:usize|l+(r-l)*i as f32/(n-1)as f32;let y=|v:u64|lo-((v as f64-y0)/(y1-y0).max(1.))as f32*(lo-hi);
        let now=if s.past.is_some(){s.past_i}else{n-1};
        let when=|i:usize|if s.live.sample{crate::lang::ago(30usize.saturating_sub(i)as u64)}else{history::stamp(s.snaps[i].time)};
        self.bounded(27.,top+32.,15.,MUTE,&when(0),126.);self.text(27.,top+56.,18.,WHITE,&size(s.series[0]));
        self.a.rect(l,lo,r-l,1.,LINE,0.9);
        let step=n.div_ceil(400);let mut points:Vec<usize>=(0..n).step_by(step).collect();if points.last()!=Some(&(n-1)){points.push(n-1)}
        for p in points.windows(2){
            let(a,b)=((x(p[0]),y(s.series[p[0]])),(x(p[1]),y(s.series[p[1]])));let done=p[1]<=now;let c=if done{MINT}else{FAINT};
            if area{self.a.fade([a,b,(b.0,lo),(a.0,lo)],c,[if done{0.20}else{0.08},if done{0.20}else{0.08},0.02,0.02]);}
            self.a.line(a,b,2.,c,if done{1.}else{0.5});
        }
        let(px,py)=(x(now),y(s.series[now]));
        self.a.glow(px,py,20.,20.,MINT,0.5);self.a.disc(px,py,7.5,BG,1.);self.a.disc(px,py,5.5,if s.past.is_some(){GOLD}else{MINT},1.);
        let hover=point_index(s,s.mouse);
        let i=hover.unwrap_or(now);let gx=x(i);let gy=y(s.series[i]);
        if hover.is_some(){
            self.a.rect(gx-0.5,top+6.,1.,lo-top-6.,WHITE,0.35);
            self.a.disc(gx,gy,6.5,BG,1.);self.a.disc(gx,gy,4.5,WHITE,1.);
        }
        let current=s.series[n-1];let value=s.series[i];let bx=r+24.;
        self.a.rect(bx,top+15.,1.,46.,LINE,1.);
        self.text(bx+19.,top+32.,18.,WHITE,&format!("{}   ·   {}",when(i),size(value)));
        let desc=if i+1==n{tr!(LastScan).into()}else{msg!(Delta,format!("{}{}",if current>=value{"+"}else{"–"},size(current.abs_diff(value))))};
        self.text(bx+19.,top+56.,16.,if i+1==n{MUTE}else if current>=value{GOLD}else{MINT},&desc);
        self.zone(l-12.,top,r-l+24.,H-FOOT,Scrub);
    }
    fn sidebar(&mut self){
        let s=self.s;let x0=s.clear();let o=x0-1190.;let dy=self.dy;
        let t=s.tree();let id=s.id();let rows=s.rows();
        self.zone(x0,HEAD,PANEL,FOOT-HEAD+dy,Nothing);
        self.a.glass(x0,HEAD,PANEL,FOOT-HEAD+dy,0.,BG,0.80);self.a.rect(x0,HEAD,1.,FOOT-HEAD+dy,LINE,0.9);
        if s.archive.is_some(){
            self.bounded(x0+27.,127.,21.,MINT,tr!(LiveReadOnly),PANEL-54.);
        }else{
            for (x,w,tb,k,txt) in [
                (1212.,129.,Tab::Files,Files,tr!(Items).into()),
                (1347.,151.,Tab::Caches,Caches,tr!(Caches).into()),
                (1505.,145.,Tab::Cart,Cart,format!("{} ({})",tr!(List),s.cart.len()))
            ]{
                let enabled=s.past.is_none()||tb==Tab::Files;
                self.button(x+o,97.,w,41.,if enabled{k}else{Nothing},&txt,if tb==s.tab{MINT}else{WHITE},s.tab==tb)
            }
        }
        let count=s.ids.len();
        let head=match s.tab{Tab::Files=>tr!(BySize),Tab::Caches=>tr!(Matches),Tab::Cart=>tr!(ToReview)};
        let range=if count>s.page_size(){
            format!("{} {}–{}",tr!(Map),s.page()+1,(s.page()+s.page_size()).min(count))
        }else{head.into()};
        self.text(1217.+o,168.,16.5,MUTE,&range);
        let caption=if count==0{msg!(Units,0)}else{format!("{}–{} / {}",s.scroll+1,(s.scroll+rows).min(count),num(count as u64))};
        self.end(1642.+o,168.,16.5,MUTE,&caption);
        let largest=s.ids.first().map_or(1,|&k|t.at(k).bytes).max(1);
        for (i,&k) in s.ids.iter().enumerate().skip(s.scroll).take(rows){
            let n=t.at(k);let active=k==id;let color=Class::of(n,t.as_of).color();
            let y=181.+(i-s.scroll)as f32*44.;let x=1208.+o;
            if active{self.a.round(x,y,437.,42.,9.,0x27506c,0.92);self.a.outline(x,y,437.,42.,9.,1.2,MINT,0.75);}
            else if s.hover==Some(k)||self.over(x,y,437.,42.){self.a.round(x,y,437.,42.,9.,0x1c3653,0.9);}
            if !t.historical&&s.cart.contains(&k){self.tick(x+19.,y+20.,MINT)}else{self.cube(x+19.,y+20.,8.5,mix(color,WHITE,0.12));}
            let name=if s.tab!=Tab::Files&&n.parent!=0{format!("{}/{}",t.at(n.parent).title(),n.title())}else{n.title()};
            let label=if s.tab!=Tab::Files{tail(self.a,&name,275.,18.)}else{fit(self.a,&name,275.,18.)};
            self.text(x+41.,y+23.,18.,WHITE,&label);
            let value=if n.alias(){fit(self.a,tr!(HardLink),100.,17.5)}else{size(n.bytes)};
            self.end(x+426.,y+23.,17.5,if active{WHITE}else{MUTE},&value);
            // Length compares the item with the largest one on this level.
            let len=(385.*(n.bytes as f64/largest as f64)as f32).max(3.);
            self.a.round(x+41.,y+32.5,385.,3.5,1.75,LINE,0.45);self.a.round(x+41.,y+32.5,len,3.5,1.75,color,1.);
            self.zone(x,y,438.,43.,Choose(i));
        }
        if count>rows{
            let all=rows as f32*44.-2.;let len=(all*rows as f32/count as f32).max(18.);
            self.a.round(1655.+o,181.,4.,all,2.,LINE,0.8);
            self.a.round(1655.+o,181.+s.scroll as f32/(count-rows)as f32*(all-len),4.,len,2.,MINT,1.);
        }
        if count==0{
            let msg=match s.tab{Tab::Cart=>tr!(EmptyHint),Tab::Caches=>tr!(NoMatch),Tab::Files=>tr!(EmptyFolder)};
            self.cn(1431.+o,303.,20.,MUTE,msg);
            self.button(1325.+o,340.,210.,44.,Parent,tr!(Back),WHITE,false);
        }
        self.a.rect(1215.+o,543.+dy,433.,1.,LINE,0.9);
        if s.archive.is_some(){self.archive_details();return}
        if id!=0{
            let n=t.at(id);let class=Class::of(n,t.as_of);
            self.a.round(1216.+o,563.+dy,13.,13.,4.,class.color(),1.);
            let name=fit(self.a,&n.title(),404.,23.);self.text(1238.+o,578.+dy,23.,WHITE,&name);
            let path=tail(self.a,&t.path(id).to_string_lossy(),428.,15.5);
            self.text(1216.+o,606.+dy,15.5,MUTE,&path);
            let mut kind=if !n.dir(){tr!(File)}else{typename(n.cache)};
            if n.skipped>0{kind=tr!(Partial)}else if n.alias(){kind=tr!(HardLink)}else if n.guarded&&!t.historical{kind=tr!(Protected)}
            let part=t.at(s.folder).bytes.max(1);
            let share=if s.tab==Tab::Files{format!("   ·   {}",crate::lang::percent(format!("{:.1}",n.bytes as f64*100./part as f64)))}else{String::new()};
            let desc=if t.sample{format!("{kind}   ·   {}{share}",tr!(Data))}else{format!("{kind}   ·   {}{share}",msg!(FileCount,num(n.files as u64)))};
            self.bounded(1216.+o,637.+dy,17.,if n.cache>0||n.skipped>0{GOLD}else{MUTE},&desc,430.);
            let epoch=if s.past.is_some(){tr!(Readonly).into()}
                else if n.alias(){tr!(HardWarning).into()}
                else if !t.sample&&n.guarded{
                    s.guard_path.as_ref().map(|p| tail(self.a,p,423.,17.)).unwrap_or_else(||tr!(GuardNote).into())
                }
                else if !t.sample&&n.skipped>0{tr!(SkipNote).into()}
                else{format!("{}   ·   {}",tr!(Modified),human_age(n.modified))};
            self.bounded(1216.+o,664.+dy,17.,MUTE,&epoch,430.);
            if s.can_open_archive(id){
                self.key_button(1214.+o,684.+dy,205.,43.,Archive,tr!(ArchiveOpen),"I",MINT,true);
            }else{
                self.button(1214.+o,684.+dy,205.,43.,if n.dir()&&!t.historical{Dive}else{Nothing},tr!(Enter),WHITE,false);
            }
            self.button(1429.+o,684.+dy,217.,43.,if t.sample||t.historical{Nothing}else{Reveal},tr!(Reveal),WHITE,false);
        }
        let(x,y)=(1214.+o,740.+dy);
        if s.tab==Tab::Caches{
            self.button(x,y,432.,44.,if t.sample||count==0{Nothing}else{Stale},tr!(AddOld),GOLD,false);
        }else if s.tab==Tab::Cart{
            self.button(x,y,432.,44.,if count>0{Toggle}else{Nothing},tr!(Remove),WHITE,false);
        }else if t.historical{
            self.button(x,y,432.,44.,Today,tr!(ExitHistory),MINT,false);
        }else{
            self.button(x,y,432.,44.,Caches,tr!(FindCache),GOLD,false);
        }
        let text=if s.cart.is_empty(){tr!(EmptyCart).into()}else{format!("{}   ·   {}   ·   {}",tr!(Review),msg!(Units,s.cart.len()),size(s.weight_live()))};
        let can=!s.cart.is_empty()&&!t.historical&&!t.sample;
        self.button(x,798.+dy,432.,47.,if can{Review}else{Nothing},&text,MINT,can);
    }
    fn notices(&mut self){
        let s=self.s;
        let history=s.past.is_some();
        let mut text=String::new();
        let failing=drive_note(&s.live).filter(|_|s.time>=s.until&&!history&&s.fx.is_none());
        if s.time<s.until{text=fit(self.a,&s.message,1010.,18.5);}
        else if history{text=tr!(HistoryHint).into()}
        else if let Some(note)=&failing{text=fit(self.a,note,1010.,18.5);}
        else if s.live.at(0).skipped>0&&s.fx.is_none(){text=msg!(SkippedNote,num(s.live.at(0).skipped as u64));}
        let detail=match (s.scan_fallback(),s.live.method){
            (true,_)=>Some(tr!(NtfsFallback)),
            (_,Method::Automatic|Method::Mft)=>Some(tr!(ScanEstimate)),
            _=>None,
        };
        if let Some(note)=detail.filter(|_|!history && !s.live.sample && s.fx.is_none()){
            let w=(self.a.width(note,17.)+50.).min(1060.);
            let top=if text.is_empty(){586.}else{537.}+self.dy;
            self.pane(34.,top,w,42.,11.,0.88);
            self.a.round(44.,top+11.,3.5,20.,1.75,GOLD,1.);
            self.bounded(60.,top+27.,17.,GOLD,note,w-50.);
        }
        if !text.is_empty(){
            let w=self.a.width(&text,18.5)+50.;let y=586.+self.dy;let c=if history||failing.is_some(){GOLD}else{MINT};
            self.pane(34.,y,w,42.,11.,0.82);self.a.round(44.,y+11.,3.5,20.,1.75,c,1.);self.text(60.,y+27.5,18.5,WHITE,&text);
        }
    }
    /// Modal card centred on the design area, as tall as its content.
    fn card(&mut self,h:f32)->(f32,f32){
        let(x,y)=(380.+self.dx*0.5,(470.5+self.dy*0.5-h*0.5).round());self.pane(x,y,912.,h,22.,0.80);(x,y)
    }
    // The main drive row always follows the user's scan setting. Only the
    // separate MFT action can prompt for permission to query the index.
    #[cfg(windows)]
    fn ntfs_drive_picker(&mut self,n:usize,info:&str,tint:u32){
        let s=self.s;
        let pitch=if n>9{54.}else{63.};
        let rows=pitch*n as f32;
        let show_mft=s.ntfs_drives.iter().take(n).any(|&v|v);
        let height=rows+if show_mft{230.}else{187.};
        let x=((self.a.w-1114.)*0.5).round();
        let y=((self.a.h-height)*0.5).round();
        let left=x+40.;
        self.pane(x,y,1114.,height,22.,0.97);
        self.cube(left+17.,y+44.,16.,MINT);
        self.bounded(left+52.,y+54.,30.,WHITE,tr!(SelectDrive),715.);
        self.key_button(x+866.,y+20.,208.,46.,Cancel,tr!(Cancel),"Esc",WHITE,false);
        self.prose(left,y+66.,1034.,46.,18.5,tint,info);
        for(i,path) in s.drives.iter().take(n).enumerate(){
            let eligible=s.ntfs_drives.get(i).copied().unwrap_or(false);
            let top=y+120.+i as f32*pitch;
            let width=if eligible{804.}else{1034.};
            let (total,free)=s.drive_stats.get(i).copied().unwrap_or_default();
            let hot=self.over(left,top,width,47.);
            self.a.round(left,top,width,47.,11.,if hot{0x2b4a6c}else{INK},0.95);
            self.a.outline(left,top,width,47.,11.,1.2,if hot{MINT}else{LINE},0.9);
            let name=path.display().to_string();
            let method=if s.force_standard{Method::Standard}else{Method::Automatic};
            let label=format!("{}   ·   {}",name.trim_end_matches('\\'),method_label(method));
            self.bounded(left+16.,top+25.,19.,WHITE,&label,width-275.);
            let stats=format!("{} / {}",msg!(Free,size(free)),size(total));
            let sz=16f32.min(233./self.a.width(&stats,1.).max(1.));
            self.end(left+width-16.,top+24.,sz,MUTE,&stats);
            let used=total.saturating_sub(free) as f64/total.max(1) as f64;
            self.a.round(left+16.,top+35.,width-32.,4.,2.,LINE,0.7);
            self.a.round(left+16.,top+35.,((width-32.)*used as f32).max(4.),4.,2.,if free<total/10{GOLD}else{MINT},1.);
            self.zone(left,top,width,47.,Drive(i));
            if eligible{
                self.button(left+817.,top,217.,47.,MftDrive(i),tr!(NtfsAdmin),GOLD,false);
            }
        }
        let setting=format!("{}   ›   {}   ·   {}",tr!(Settings),tr!(NtfsPick),
            if s.force_standard{tr!(Standard)}else{tr!(Auto)});
        for(i,(color,help)) in [(MINT,setting.as_str()),(GOLD,tr!(NtfsMftHelp))].into_iter().enumerate(){
            if i==1 && !show_mft{break}
            let top=y+122.+rows+43.*i as f32;
            self.a.round(left,top+9.,4.,25.,2.,color,1.);
            self.prose(left+18.,top,1016.,43.,17.5,if i==0{MUTE}else{GOLD},help);
        }
    }
    fn scan_stopwatch(&mut self,p:&Progress){
        let s=self.s;
        let (x,y)=self.card(615.);let mid=x+456.;
        let waiting=s.waiting_admin();
        let mode=s.scan_mode();
        let color=if waiting{GOLD}else{MINT};
        let get=|v:&std::sync::atomic::AtomicU64|v.load(Ordering::Relaxed);
        let bytes=get(&p.bytes);
        // A byte count is only an estimate of progress on a known volume.
        // Unknown folder sizes and pending consent use an indeterminate ring.
        let share=(!waiting && s.goal>0).then(||(bytes as f64/s.goal as f64).min(0.99) as f32);
        let (cx,cy)=(mid,y+217.);
        let turn=if s.calm{0.25}else{(s.time-s.busy_start)*0.42};
        self.a.glow(cx,cy,212.,212.,color,0.10);
        let header=format!("{}   ·   {}",tr!(Scanning),method_label(mode));
        self.cn(mid,y+42.,21.,WHITE,&header);
        for i in 0..96{
            let f=i as f32/96.;
            let (sn,c)=(f*std::f32::consts::TAU-std::f32::consts::FRAC_PI_2).sin_cos();
            let lit=match share{Some(v)=>if f<v{0.95}else{0.16},None=>0.14+0.86*(1.-(turn-f).rem_euclid(1.)*2.6).max(0.)};
            let long=if i%8==0{15.}else{10.};
            self.a.line((cx+c*(150.-long),cy+sn*(150.-long)),(cx+c*150.,cy+sn*150.),2.6,color,lit);
        }
        let clock=scan_clock(s.scan_seconds());
        let label_size=17.5f32.min(202./self.a.width(tr!(NtfsTime),1.).max(1.));
        self.cn(mid,y+159.,label_size,MUTE,tr!(NtfsTime));
        let digit_size=51f32.min(242./self.a.width(&clock,1.).max(1.));
        self.cn(mid,y+220.,digit_size,WHITE,&clock);
        let volume=size(bytes);
        let volume_size=25f32.min(206./self.a.width(&volume,1.).max(1.));
        self.cn(mid,y+263.,volume_size,color,&volume);
        if let Some(v)=share{
            let note=msg!(Approx,crate::lang::percent(format!("{:.0}",v*100.)));
            let sz=17.5f32.min(182./self.a.width(&note,1.).max(1.));
            self.cn(mid,y+298.,sz,MUTE,&note);
        }
        let status=if waiting{Some(tr!(NtfsWaiting))}else if s.scan_fallback(){Some(tr!(NtfsFallback))}else{None};
        if let Some(label)=status{
            let sz=18.5f32.min(816./self.a.width(label,1.).max(1.));
            self.cn(mid,y+398.,sz,GOLD,label);
        }
        for(i,(v,name))in[(get(&p.dirs),tr!(Folders)),(get(&p.files),tr!(Files)),(get(&p.skipped),tr!(Skipped))].into_iter().enumerate(){
            let at=mid+(i as f32-1.)*240.;
            self.cn(at,y+456.,27.,WHITE,&num(v));
            self.cn(at,y+483.,17.,MUTE,name);
        }
        self.button(mid-122.,y+523.,244.,52.,Cancel,tr!(Stop),WHITE,false);
    }
    fn overlay(&mut self){
        let s=self.s;let(w,h)=(self.a.w,self.a.h);
        self.z.clear();self.a.rect(0.,0.,w,h,0x030916,0.55);
        if let Some(p)=s.progress(){self.scan_stopwatch(p);return}
        if s.trashing(){
            let(x,y)=self.card(250.);let mid=x+456.;
            self.cn(mid,y+83.,28.,WHITE,tr!(Rechecking));
            self.prose(x+52.,y+98.,808.,76.,19.,MINT,tr!(VaultReview));
            self.cn(mid,y+211.,19.,MUTE,tr!(Wait));return
        }
        match s.dialog{
            Dialog::Vault=>self.vault_dialog(),
            Dialog::Reports=>self.reports_dialog(),
            Dialog::SystemSpace=>self.system_report(),
            Dialog::Space=>self.space_report(),
            Dialog::Alerts=>self.growth_alerts(),
            Dialog::Schedule=>self.schedule_dialog(),
            Dialog::Dates=>self.date_picker(),
            Dialog::Languages=>{
                use crate::lang::{AUTO,NAMES,selected,system};
                let (x,y)=self.card(624.);let l=x+44.;
                self.text(l,y+64.,32.,WHITE,tr!(Language));
                let follow=format!("{}   ·   {}",tr!(Follow),NAMES[system()]);
                self.button(l,y+96.,820.,49.,Language(AUTO),&follow,MINT,selected()==AUTO);
                for (i,&label) in NAMES.iter().enumerate(){
                    let dx=(i%3)as f32*278.;let row=(i/3)as f32;
                    let on=selected()==i;
                    self.button(l+dx,y+172.+row*66.,264.,53.,Language(i),label,if on{MINT}else{WHITE},on)
                }
                self.a.rect(l,y+512.,820.,1.,LINE,0.7);
                self.text(l,y+561.,17.,MUTE,tr!(Session));
                self.button(x+678.,y+532.,188.,51.,Cancel,tr!(Back),MINT,false);
            }
            Dialog::Settings=>{
                let extra=if cfg!(windows){113.}else{0.};
                let (x,y)=self.card(763.+extra);let l=x+44.;
                self.text(l,y+65.,32.,WHITE,tr!(Settings));
                self.end(x+866.,y+115.,16.,MUTE,tr!(Session));
                let auto=if crate::lang::selected()==crate::lang::AUTO{format!("{} · ",crate::platform::NAME)}else{String::new()};
                let button=format!("{}   ·   {auto}{}",tr!(Language),crate::lang::NAMES[crate::lang::current()]);
                self.button(l+239.,y+32.,365.,46.,Languages,&button,WHITE,false);
                self.text(l,y+115.,20.,MINT,tr!(Quality));
                for (i,key) in [tr!(Auto).to_string(),format!("{}  ·  {}",tr!(Balanced),crate::lang::percent("80")),format!("{}  ·  {}",tr!(Economy),crate::lang::percent("62"))].iter().enumerate(){
                    self.button(l+i as f32*278.,y+133.,264.,45.,Quality(i),key,if s.quality==i{MINT}else{WHITE},s.quality==i);
                }
                self.bounded(l,y+206.,17.5,MUTE,tr!(ScaleHint),819.);
                self.text(l,y+263.,20.,MINT,tr!(ScanSpeed));
                let count=worker_count(0,s.battery);
                let workers=|label:&str,n:usize|if cfg!(windows){
                    msg!(Threads,n)
                }else{format!("{label}  ·  {}",msg!(Threads,n))};
                for (i,(n,key)) in [(0,format!("{}  ·  {}",tr!(Auto),msg!(Threads,count))),(6,workers(tr!(Standard),6)),(12,workers(tr!(Fast),12))].iter().enumerate(){
                    self.button(l+i as f32*278.,y+281.,264.,45.,Threads(*n),key,if s.threads==*n{MINT}else{WHITE},s.threads==*n);
                }
                self.bounded(l,y+354.,17.5,MUTE,&speed_note(s.threads,s.battery),819.);
                self.text(l,y+412.,20.,MINT,tr!(ClipSetting));
                self.button(l,y+430.,210.,44.,AutoClip,&format!("{}  ·  {}",tr!(Auto),if s.auto_clip{tr!(On)}else{tr!(Off)}),MINT,s.auto_clip);
                self.button(l+224.,y+430.,225.,44.,ShowClips,tr!(ClipFolder),WHITE,false);
                self.bounded(l,y+507.,17.5,MUTE,tr!(ClipPrivacy),819.);
                self.bounded(l,y+535.,17.5,MUTE,tr!(ClipInfo),819.);
                self.a.rect(l,y+565.,820.,1.,LINE,0.7);
                #[cfg(windows)]
                {
                    // This preference persists independently of the session's
                    // worker count and the scheduled-scan configuration.
                    self.bounded(l,y+613.,21.,MINT,tr!(NtfsPick),252.);
                    for (i,(force,label)) in [(false,tr!(Auto)),(true,tr!(Standard))].into_iter().enumerate(){
                        let on=force==s.force_standard;
                        self.button(l+278.+278.*i as f32,y+583.,264.,45.,ForceStandard(force),
                            label,if on{MINT}else{WHITE},on);
                    }
                    let failed=s.time<s.until && s.message==tr!(ScanSettingFailed);
                    let (note,color)=if failed{(tr!(ScanSettingFailed),GOLD)}else{(tr!(NtfsHelp),MUTE)};
                    self.prose(l,y+631.,820.,43.,17.5,color,note);
                    self.a.rect(l,y+678.,820.,1.,LINE,0.7);
                }
                let y=y+extra;
                self.button(l,y+586.,296.,48.,Scheduling,tr!(AutoScans),MINT,false);
                self.bounded(l+313.,y+615.,18.,MUTE,&s.schedule_summary,505.);
                self.a.rect(l,y+654.,820.,1.,LINE,0.7);
                self.bounded(l,y+708.,17.,MUTE,tr!(Keys),593.);
                self.button(x+678.,y+677.,188.,51.,Cancel,tr!(OK),MINT,true);
            }
            Dialog::Disks=>{
                let n=s.drives.len().min(12);let rows=n.div_ceil(2).max(1)as f32;
                // A drive can disappear before a failed request returns here.
                // Keep its error visible even when no eligible drives remain.
                let failed=cfg!(windows) && s.time<s.until &&
                    [tr!(NtfsDenied),tr!(NtfsFailed),tr!(NtfsChanged),tr!(NtfsUnavailable)].contains(&s.message.as_str());
                let (info,tint)=if failed{(s.message.as_str(),GOLD)}else{(tr!(Meta),MUTE)};
                #[cfg(windows)]
                if n>0{self.ntfs_drive_picker(n,info,tint);return}
                let(x,y)=self.card(261.+rows*57.);let(l,_)=(x+52.,0.);
                self.text(l,y+77.,32.,WHITE,tr!(SelectDrive));
                self.bounded(l,y+121.,19.5,tint,info,808.);
                if n==0{self.text(l,y+176.,19.,GOLD,tr!(NoDrive));}
                for (i,p)in s.drives.iter().enumerate().take(12){
                    let (total,free)=s.drive_stats.get(i).copied().unwrap_or_default();let used=total.saturating_sub(free);
                    let(bx,by)=(l+407.*(i%2)as f32,y+153.+57.*(i/2)as f32);
                    let hot=self.over(bx,by,389.,50.);
                    self.a.round(bx,by,389.,50.,11.,if hot{0x2b4a6c}else{INK},0.95);self.a.outline(bx,by,389.,50.,11.,1.2,if hot{MINT}else{LINE},0.9);
                    let name=p.display().to_string();self.text(bx+16.,by+26.,20.,WHITE,name.trim_end_matches('\\'));
                    self.end(bx+373.,by+25.,16.,MUTE,&format!("{} / {}",msg!(Free,size(free)),size(total)));
                    let low=free<total/10;let f=if total>0{(used as f64/total as f64)as f32}else{0.};
                    self.a.round(bx+16.,by+36.,357.,4.,2.,LINE,0.7);self.a.round(bx+16.,by+36.,(357.*f).max(4.),4.,2.,if low{GOLD}else{MINT},1.);
                    self.zone(bx,by,389.,50.,Drive(i));
                }
                self.button(l+1.,y+173.+rows*57.,200.,48.,Cancel,tr!(Cancel),WHITE,false)
            }
            Dialog::Review=>self.cleanup_review(),
            _=>()
        }
    }
}

#[cfg(test)]
mod scan_ui_tests{
    use super::*;

    #[test]
    fn scan_clock_is_localized_and_carries_hundredths_into_minutes(){
        let previous=crate::lang::selected();
        crate::lang::set(crate::lang::language("en").unwrap());
        assert_eq!(scan_clock(0.),"00:00.00");
        assert_eq!(scan_clock(59.999),"01:00.00");
        assert_eq!(scan_clock(6005.125),"100:05.13");
        crate::lang::set(crate::lang::language("tr").unwrap());
        assert_eq!(scan_clock(65.25),"01:05,25");
        crate::lang::set(previous);
    }

    #[test]
    fn a_failing_drive_gets_its_own_note_only_on_the_current_scan(){
        let mut t=Tree::default();
        assert!(drive_note(&t).is_none());
        t.space.drive_errors=12;
        let note=drive_note(&t).unwrap();
        assert!(note.contains("12") && note.contains(tr!(DriveAdvice)));
        // A saved scan knows nothing about the drive as it is today.
        t.historical=true;
        assert!(drive_note(&t).is_none());
    }

    #[test]
    fn stopwatch_has_no_click_target_and_progress_exposes_only_stop(){
        let mut a=App::new();
        let mut art=Art::default();
        let mut zones=vec![];
        for mode in [Method::Automatic,Method::Standard,Method::Mft]{
            let tree=std::sync::Arc::get_mut(&mut a.live).unwrap();
            tree.method=mode;tree.elapsed=63.25;
            let mut p=Paint{a:&mut art,z:&mut zones,s:&a,dx:0.,dy:0.};
            p.scan_result(24.,168.);
            assert!(p.z.is_empty());
            p.scan_stopwatch(&Progress::default());
            assert_eq!(p.z.len(),1);
            assert_eq!(p.z[0].4,Cancel);
            zones.clear();
        }
    }

    #[cfg(windows)]
    #[test]
    fn mft_is_a_separate_target_only_on_eligible_rows(){
        let mut s=App::new();
        s.drives=(b'C'..=b'N').map(|c|std::path::PathBuf::from(format!("{}:\\",c as char))).collect();
        s.ntfs_drives=vec![true,false,true];
        let mut art=Art::default();
        let mut zones=vec![];
        let previous=crate::lang::selected();
        for lang in 0..crate::lang::CODES.len(){
            crate::lang::set(lang);
            for force in [false,true]{
                s.force_standard=force;
                for dialog in [Dialog::Disks,Dialog::Settings]{
                    s.dialog=dialog;
                    art.begin((W,H,1.));
                    Paint{a:&mut art,z:&mut zones,s:&s,dx:0.,dy:0.}.overlay();
                    let has=|act|zones.iter().any(|z|z.4==act);
                    if dialog==Dialog::Disks{
                        for i in 0..12{
                            assert!(has(Drive(i)));
                            assert_eq!(has(MftDrive(i)),matches!(i,0|2));
                        }
                    }else{
                        for k in [ForceStandard(false),ForceStandard(true),Threads(0),Threads(6),Threads(12),Scheduling]{
                            assert!(has(k));
                        }
                    }
                    for (i,z) in zones.iter().enumerate(){
                        assert!(z.0>=0. && z.1>=0. && z.0+z.2<=W && z.1+z.3<=H);
                        for other in &zones[..i]{
                            assert!(z.0+z.2<=other.0 || other.0+other.2<=z.0 ||
                                z.1+z.3<=other.1 || other.1+other.3<=z.1,"{:?} and {:?}",z.4,other.4);
                        }
                    }
                }
            }
        }
        crate::lang::set(previous);
    }
}
