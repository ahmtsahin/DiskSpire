//! Virtual archive city, drawn by the explorer renderer. Native actions and
//! the history slider are intentionally absent in this view.
use super::*;

impl Paint<'_>{
    pub(super) fn archive_view(&mut self){
        let s=self.s;
        let w=self.a.w;
        let session=s.archive.as_ref().unwrap();
        let Some(tree)=session.tree.as_ref() else{
            self.a.rect(0.,0.,w,self.a.h,0x030916,0.65);
            let (x,y)=self.card(278.);
            self.cube(x+62.,y+63.,18.,MINT);
            self.bounded(x+98.,y+74.,29.,WHITE,tr!(ArchiveReading),766.);
            let count=session.progress.files.load(Ordering::Relaxed);
            let size=size(session.progress.bytes.load(Ordering::Relaxed));
            self.bounded(x+48.,y+135.,22.,MINT,&format!("{}   ·   {size}",msg!(FileCount,num(count))),816.);
            self.button(x+334.,y+186.,244.,49.,Cancel,tr!(Cancel),WHITE,false);
            return
        };
        let edge=s.clear();
        let foot=FOOT+self.dy;
        let root=tree.at(0);
        let packed=tree.space.allocated;
        self.shade();self.labels();
        self.zone(0.,0.,w,HEAD,Nothing);
        self.a.glass(0.,0.,w,HEAD,0.,BG,0.92);
        self.a.rect(0.,HEAD-1.,w,1.,LINE,0.92);
        self.cube(44.,39.,18.,MINT);
        self.bounded(79.,49.,28.,WHITE,tr!(ArchiveCity),239.);
        self.a.rect(340.,18.,1.,42.,LINE,1.);
        let format=tree.root.extension().unwrap_or_default().to_string_lossy().to_ascii_uppercase();
        self.bounded(363.,29.,15.,MINT,&format!("{format}   ·   {}",tr!(Archive)),w-1044.);
        self.crumbs(363.,57.,20.,w-1044.);
        self.guide_icon(w-662.,18.);
        self.button(w-589.,16.,143.,46.,Parent,tr!(Back),WHITE,false);
        self.button(w-432.,16.,140.,46.,Full,if s.full{tr!(Window)}else{tr!(Fullscreen)},WHITE,false);
        self.key_button(w-278.,16.,253.,46.,Cancel,tr!(ArchiveExit),"Esc",MINT,false);

        self.pane(23.,99.,557.,76.,12.,0.88);
        self.bounded(43.,130.,21.,WHITE,&format!("{}   ·   {}",tr!(LiveTotal),size(tree.at(s.folder).bytes)),510.);
        self.bounded(43.,158.,17.,if root.skipped>0{GOLD}else{MUTE},
            &msg!(Stats,num(s.ids.len() as u64),num(tree.at(s.folder).files as u64),num(root.skipped as u64)),510.);
        if let Some(&id)=s.ids.get(s.selected){
            let n=tree.at(id);
            self.text(37.,foot-164.,21.,WHITE,tr!(SelectedSize));
            self.bounded(32.,foot-89.,73.,MINT,&size(n.bytes),edge-426.);
            let name=fit(self.a,&n.title(),edge-420.,24.);
            self.text(39.,foot-43.,24.,WHITE,&name);
        }
        self.button(edge-358.,foot-79.,158.,49.,Overhead,if s.over{"3D"}else{tr!(TopView)},WHITE,false);
        self.button(edge-188.,foot-79.,163.,49.,Reset,tr!(Center),WHITE,false);
        self.sidebar();

        self.zone(0.,foot,w,H-FOOT,Nothing);
        self.a.glass(0.,foot,w,H-FOOT,0.,BG,0.94);
        self.a.rect(0.,foot,w,1.,LINE,0.8);
        let max=root.bytes.max(packed).max(1) as f32;
        for (i,(caption,n,color)) in [(tr!(ArchiveSize),packed,0x8dbbff),(tr!(ArchiveUnpacked),root.bytes,MINT)].into_iter().enumerate(){
            let y=foot+26.+28.*i as f32;
            self.bounded(29.,y,17.5,WHITE,caption,227.);
            self.a.round(272.,y-10.,545.,9.,4.,LINE,0.5);
            let length=545.*(n as f32/max);
            if length>0.{self.a.round(272.,y-10.,length.max(2.),9.,(length*0.5).clamp(1.,4.),color,0.96);}
            self.end(960.,y,18.,color,&size(n));
        }
        self.a.rect(987.,foot+14.,1.,47.,LINE,0.85);
        let note=if root.skipped>0 {tr!(ArchiveFiltered)}else{tr!(ArchiveScope)};
        self.prose(1012.,foot+9.,w-1040.,57.,18.,if root.skipped>0{GOLD}else{MUTE},note);
    }

    pub(super) fn archive_details(&mut self){
        let s=self.s;let t=s.tree();
        let x=s.clear()+25.;let y=HEAD+465.+self.dy;
        if s.id()!=0{
            let n=t.at(s.id());
            self.cube(x+12.,y+40.,10.,Class::of(n,t.as_of).neon());
            let name=fit(self.a,&n.title(),393.,22.);
            self.text(x+38.,y+48.,22.,WHITE,&name);
            let path=tail(self.a,&t.path(s.id()).to_string_lossy(),428.,16.);
            self.text(x,y+81.,16.,MUTE,&path);
            let share=crate::lang::percent(format!("{:.1}",100.*n.bytes as f64/t.at(s.folder).bytes.max(1) as f64));
            self.bounded(x,y+126.,19.,MINT,&format!("{}   ·   {}   ·   {share}",size(n.bytes),msg!(FileCount,num(n.files as u64))),429.);
            self.button(x,y+153.,431.,48.,if n.dir(){Dive}else{Nothing},tr!(Enter),MINT,n.dir());
        }
        self.prose(x,y+218.,430.,76.,18.,MUTE,tr!(GuideSelect));
    }
}
