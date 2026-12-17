//! Illustrated, keyboard-accessible selector shared by the welcome view,
//! the sample city and all three replays. The screen behind it stays frozen.
use super::*;
use crate::live::Scenario;

const CARD:f32=382.;
const TALL:f32=423.;

impl Paint<'_>{
    pub(super) fn demos(&mut self,selected:Scenario){
        let (w,h)=(self.a.w,self.a.h);
        let (x,y)=(((w-1262.)*0.5).round(),((h-642.)*0.5).round());
        self.z.clear();
        self.a.rect(0.,0.,w,h,0x020918,0.66);
        self.zone(0.,0.,w,h,Cancel);
        self.pane(x,y,1262.,642.,26.,0.97);
        self.zone(x,y,1262.,642.,Nothing);
        self.a.glow(x+58.,y+63.,54.,54.,MINT,0.14);
        self.cube(x+58.,y+63.,23.,MINT);
        self.bounded(x+105.,y+59.,33.,WHITE,tr!(CityDemo),852.);
        self.bounded(x+105.,y+92.,19.,MUTE,tr!(DemoPick),852.);
        self.key_button(x+1027.,y+40.,196.,47.,Cancel,tr!(Back),"Esc",WHITE,false);
        let cy=y+128.;
        let left=|i:usize| x+38.+402.*i as f32;
        // Paint the same hit area that input::key resolves for Enter and
        // arrow navigation. Keep keyboard focus when outside every card.
        for(i,kind)in Scenario::ALL.into_iter().enumerate(){
            self.zone(left(i),cy,CARD,TALL,PlayDemo(kind));
        }
        let focus=self.z.iter().rev().find_map(|z|match z.4{
            PlayDemo(kind) if z.hit(self.s.mouse)=>Some(kind),_=>None,
        }).unwrap_or(selected);
        for(i,kind)in Scenario::ALL.into_iter().enumerate(){
            self.demo_card(left(i),cy,i,kind,focus==kind);
        }
        self.a.rect(x+39.,y+576.,1184.,1.,LINE,0.8);
        self.a.disc(x+48.,y+608.,5.,MINT,1.);
        self.bounded(x+65.,y+614.,18.,MUTE,tr!(SafeDemo),932.);
        self.end(x+1220.,y+614.,17.,FAINT,"←    →      Enter");
    }

    fn demo_card(&mut self,x:f32,y:f32,i:usize,kind:Scenario,selected:bool){
        let (accent,body,stat)=match kind{
            Scenario::Game=>(MINT,tr!(GameStory),"100 GB"),
            Scenario::Zip=>(GOLD,tr!(ZipStory),"8 GB"),
            Scenario::Npm=>(0xc6a0ff,tr!(NpmStory),"422 MB"),
        };
        let hue=mix(0x0d1d32,accent,if selected{0.085}else{0.022});
        self.a.round(x,y,CARD,TALL,18.,hue,1.);
        self.a.outline(x,y,CARD,TALL,18.,if selected{2.}else{1.2},if selected{accent}else{LINE},1.);
        let left=x+22.;
        self.a.round(x+12.,y+12.,CARD-24.,176.,12.,0x071429,1.);
        self.a.glow(x+191.,y+100.,172.,86.,accent,if selected{0.22}else{0.135});
        // A small skyline, drawn in the card's own coordinate system.
        for k in 0..21{
            let px=x+26.+16.*k as f32;
            let height=9.+crate::city::rnd((k+31*i)as u32+42)*43.;
            self.a.round(px,y+181.-height,13.,height,1.5,accent,0.10);
            for m in 1..(height/7.)as i32{
                if (k+m as usize)%3!=0{self.a.rect(px+3.,y+180.-m as f32*7.,6.,1.7,accent,0.30);}
            }
        }
        let mid=x+CARD*0.5;
        self.a.round(left,y+22.,34.,34.,9.,accent,0.15);
        self.cn(left+17.,y+46.,19.,accent,&(i+1).to_string());
        self.end(x+CARD-24.,y+45.,17.,accent,stat);
        match kind {
            Scenario::Game=>self.controller(mid,y+100.,accent),
            Scenario::Zip=>self.archive(mid,y+100.,accent),
            Scenario::Npm=>self.terminal(mid,y+100.,accent),
        }
        self.bounded(left,y+232.,29.,WHITE,kind.title(),CARD-44.);
        self.a.disc(left+5.,y+258.,4.,accent,1.);
        let seconds=if kind==Scenario::Npm{25}else{24};
        self.bounded(left+17.,y+264.,17.,accent,&format!("{}   ·   {seconds} s",kind.source()),CARD-64.);
        self.prose(left,y+276.,CARD-44.,72.,18.,MUTE,body);
        let play=PlayDemo(kind);
        self.button(left,y+357.,CARD-44.,46.,play,tr!(PlayDemo),accent,selected);
        let px=mid-(self.a.width(tr!(PlayDemo),18.4)*0.5)-25.;
        let py=y+380.;
        self.a.shape([(px,py-7.),(px+11.,py),(px,py+7.),(px,py+7.)],[(0.,0.);4],
            if selected{BG}else{accent},1.,0.);
    }

    fn controller(&mut self,x:f32,y:f32,c:u32){
        // Rounded grips, analog sticks, D-pad and face buttons.
        let fill=0x143439;
        for (inset,tint) in [(0.,c),(3.,fill)]{
            for dir in [-1.,1.]{
                let a=(x+dir*45.,y-10.);
                let b=(x+dir*61.,y+33.);
                self.a.disc(a.0,a.1,28.-inset,tint,1.);
                self.a.disc(b.0,b.1,18.-inset,tint,1.);
                let w=26.-inset;let l=17.-inset;
                self.a.shape([(a.0-dir*w,a.1+5.),(a.0+dir*w,a.1-9.),(b.0+dir*l,b.1-6.),(b.0-dir*l,b.1+6.)],
                    [(0.,0.);4],tint,1.,0.);
            }
            self.a.round(x-55.+inset,y-35.+inset,110.-2.*inset,58.-2.*inset,19.,tint,1.);
        }
        self.a.round(x-55.,y-12.,25.,7.,2.,c,1.);
        self.a.round(x-46.,y-21.,7.,25.,2.,c,1.);
        for(dx,dy)in [(0.,-10.),(10.,0.),(0.,10.),(-10.,0.)]{
            self.a.disc(x+43.+dx,y-9.+dy,4.,c,1.);
        }
        for dir in [-1.,1.]{
            self.a.disc(x+dir*18.,y+7.,9.,c,0.8);
            self.a.disc(x+dir*18.,y+7.,6.,INK,1.);
        }
        self.a.round(x-10.,y-22.,20.,4.,2.,WHITE,0.88);
    }
    fn archive(&mut self,x:f32,y:f32,c:u32){
        self.a.round(x-61.,y-42.,57.,29.,7.,c,1.);
        self.a.round(x-61.,y-31.,120.,68.,8.,c,1.);
        self.a.round(x-57.,y-27.,112.,60.,6.,0x503824,1.);
        for (i,color)in [0xcd965b,0xffe6aa].into_iter().enumerate(){
            self.a.round(x-46.+7.*i as f32,y-37.+7.*i as f32,85.,44.,4.,color,1.);
        }
        self.a.round(x-62.,y-20.,126.,63.,8.,c,1.);
        self.a.round(x-59.,y-17.,120.,57.,6.,0x52371d,1.);
        for i in 0..6{self.a.rect(x-7.+(i%2)as f32*6.,y-17.+5.*i as f32,9.,4.,c,1.);}
        self.a.round(x-8.,y+13.,18.,20.,5.,c,1.);
        self.a.round(x-3.,y+21.,8.,8.,2.,0x52371d,1.);
    }
    fn terminal(&mut self,x:f32,y:f32,c:u32){
        self.a.round(x-69.,y-45.,138.,90.,11.,0x281e43,1.);
        self.a.outline(x-69.,y-45.,138.,90.,11.,3.,c,1.);
        self.a.rect(x-67.,y-22.,134.,2.,c,0.7);
        for i in 0..3{self.a.disc(x-54.+12.*i as f32,y-33.,3.,c,1.);}
        self.a.line((x-50.,y-5.),(x-37.,y+7.),3.8,c,1.);
        self.a.line((x-37.,y+7.),(x-50.,y+19.),3.8,c,1.);
        self.text(x-27.,y+17.,28.,WHITE,"npm");
        self.a.rect(x+36.,y+17.,16.,3.,c,1.);
    }
}
