//! The same paginated path viewer is used for cleanup, recovery and vault
//! maintenance. A display limit never decides whether a file can be restored.
use super::*;
use crate::shell::vault::{Command as V,Prompt,LIMITS,PAGE};
use std::path::Path;

impl Paint<'_>{
    fn vault_frame(&mut self,height:f32)->(f32,f32){
        let x=((self.a.w-1110.)*0.5).round();
        let y=((self.a.h-height)*0.5).round();
        self.pane(x,y,1110.,height,23.,0.976);
        (x+40.,y)
    }

    fn vault_path(&mut self,l:f32,y:f32,path:&Path){
        const ROWS:usize=6;
        let lines=path_lines(self.a,&path.to_string_lossy(),982.,18.);
        let pages=lines.len().div_ceil(ROWS).max(1);
        let page=self.s.vault.path_page.min(pages-1);
        self.a.round(l,y,1030.,203.,14.,INK,0.83);
        let baseline=if pages==1{y+108.-(lines.len().saturating_sub(1)as f32)*12.}else{y+30.};
        for(i,line)in lines.iter().skip(ROWS*page).take(ROWS).enumerate(){
            self.text(l+24.,baseline+i as f32*24.,18.,WHITE,line);
        }
        if pages>1{
            self.bounded(l+24.,y+184.,16.,MUTE,tr!(VaultPathReview),543.);
            self.button(l+605.,y+160.,114.,35.,if page>0{VaultCmd(V::Path(page-1))}else{Nothing},
                tr!(SchedulePrev),WHITE,false);
            self.cn(l+807.,y+183.,17.,MINT,&msg!(VaultPage,page+1,pages));
            self.button(l+895.,y+160.,114.,35.,if page+1<pages{VaultCmd(V::Path(page+1))}else{Nothing},
                tr!(ScheduleNext),WHITE,false);
        }
    }

    pub(super) fn cleanup_review(&mut self){
        let s=self.s;
        let t=&s.live;
        let v=&s.vault;
        let estimate=&v.estimate;
        let (l,y)=self.vault_frame(800.);
        let id=s.cart[s.review];
        let n=t.at(id);
        self.bounded(l,y+48.,18.,GOLD,&format!("{}   ·   {} / {}",tr!(Cart),s.review+1,s.cart.len()),635.);
        self.bounded(l,y+98.,30.,WHITE,tr!(WillMove),710.);
        self.key_button(l+735.,y+45.,295.,49.,Vault,tr!(VaultOverview),"Z",MINT,false);
        self.vault_path(l,y+121.,&t.path(id));
        let info=format!("{}   ·   {}   ·   {} {}",size(n.bytes),msg!(FileCount,num(n.files as u64)),tr!(Modified),human_age(n.modified));
        self.bounded(l,y+360.,18.,MINT,&info,635.);
        self.end(l+1030.,y+360.,19.,WHITE,&format!("{}   ·   {}",tr!(Total),size(s.weight_live())));
        self.bounded(l,y+397.,17.,MUTE,tr!(CheckContent),1030.);
        let missing=||tr!(NoReading).to_owned();
        let required=if estimate.lower_bound{msg!(VaultMin,size(estimate.required))}else{size(estimate.required)};
        let net=if v.measuring(){"…".to_owned()}else{
            estimate.net.map(|n|format!("{}{}",if n<0{"−"}else if n>0{"+"}else{""},size(n.unsigned_abs()as u64))).unwrap_or_else(missing)
        };
        let available=estimate.available.map(size).unwrap_or_else(missing);
        for (i,(caption,value,c)) in [
            (tr!(VaultNeeded),required,WHITE),
            (tr!(VaultAvailable),available,if estimate.blocked{GOLD}else{WHITE}),
            (tr!(VaultNet),net,if estimate.net.is_some_and(|n|n>0){MINT}else{GOLD}),
        ].into_iter().enumerate(){
            let x=l+348.*i as f32;
            self.a.round(x,y+419.,334.,99.,13.,c,0.075);
            self.bounded(x+16.,y+451.,17.,MUTE,caption,302.);
            self.bounded(x+16.,y+496.,31.,c,&value,302.);
        }
        let dir=tail(self.a,&v.dir.to_string_lossy(),735.,17.);
        self.bounded(l,y+552.,17.,MUTE,&format!("{}   ·   {dir}",tr!(VaultLocation)),1025.);
        let issue=if !v.message.is_empty(){&v.message}
            else if v.measuring(){tr!(VaultWork)}
            else if estimate.blocked{tr!(VaultFull)}
            else{match estimate.same{Some(true)=>tr!(VaultSame),Some(false)=>tr!(VaultOther),None=>tr!(Logical)}};
        self.prose(l,y+565.,1030.,49.,19.,if v.ready()&&estimate.same==Some(false){MINT}else{GOLD},issue);
        let expiring=estimate.expiring();
        let note=if expiring>0{
            format!("{}  {}",msg!(VaultExpiredCredit,size(expiring)),tr!(VaultReview))
        }else{tr!(VaultReview).into()};
        self.prose(l,y+615.,1030.,65.,18.,if expiring>0{GOLD}else{MUTE},&note);
        self.a.rect(l,y+694.,1030.,1.,LINE,0.85);
        let b=y+718.;
        self.button(l,b,180.,51.,Cancel,tr!(Cancel),WHITE,false);
        if s.review>0{self.button(l+194.,b,180.,51.,Prev,tr!(Previous),WHITE,false);}
        if s.review+1<s.cart.len(){self.button(l+719.,b,311.,51.,Next,tr!(Next),MINT,true);}
        else{self.button(l+635.,b,395.,51.,if v.ready(){Confirm}else{Nothing},tr!(Confirm),GOLD,false);}
    }

    pub(super) fn vault_dialog(&mut self){
        let v=&self.s.vault;
        let (l,y)=self.vault_frame(824.);
        let r=l+1030.;
        let busy=v.busy();
        self.a.glow(l+18.,y+46.,54.,54.,MINT,0.12);
        self.cube(l+18.,y+46.,17.,MINT);
        self.bounded(l+51.,y+57.,31.,WHITE,tr!(VaultTitle),600.);
        let meter=if v.offline{tr!(NoReading).into()}else{format!("{}  /  {}",size(v.used),size(v.limit))};
        self.end(r,y+55.,21.,MINT,&meter);
        let ratio=(v.used as f64/v.limit.max(1)as f64).min(1.)as f32;
        self.a.round(l,y+80.,1030.,9.,4.,LINE,0.65);
        if ratio>0.{self.a.round(l,y+80.,(1030.*ratio).max(8.),9.,4.,if ratio>0.9{GOLD}else{MINT},1.);}
        let at=y+744.;
        if let Some(q)=&v.prompt{
            let (title,note,accept)=match q{
                Prompt::One=>(tr!(VaultRemove),tr!(VaultDeleteNote),tr!(VaultConfirmDelete)),
                Prompt::All=>(tr!(VaultClear),tr!(VaultDeleteNote),tr!(VaultConfirmDelete)),
                Prompt::Move{..}=>(tr!(VaultMove),tr!(VaultMoveNote),tr!(VaultMove)),
                Prompt::Reconnect(_)=>(tr!(VaultReconnect),tr!(VaultReconnectNote),tr!(VaultReconnect)),
                Prompt::NewLocal(_)=>(tr!(VaultNewLocal),tr!(VaultNewLocalNote),tr!(VaultNewLocal)),
                Prompt::Interrupted=>(tr!(VaultRepair),tr!(VaultRepairNote),tr!(VaultRepairConfirm)),
            };
            self.bounded(l,y+156.,30.,WHITE,title,1025.);
            let summary=match q{
                Prompt::One=>size(v.entries[v.selected.unwrap()].bytes),
                Prompt::Interrupted=>msg!(VaultPartial,v.pending_count(),size(v.pending_bytes())),
                Prompt::Reconnect(_)|Prompt::NewLocal(_)=>tr!(VaultLocation).into(),
                _=>msg!(VaultClearCount,v.entries.len(),size(v.entries.iter().map(|e|e.bytes).sum())),
            };
            self.bounded(l,y+213.,23.,MINT,&summary,1025.);
            let path=match q{
                Prompt::One=>&v.entries[v.selected.unwrap()].original,
                Prompt::Move{destination,..}=>destination,
                Prompt::Reconnect(destination)|Prompt::NewLocal(destination)=>destination,
                _=>&v.dir,
            };
            self.vault_path(l,y+238.,path);
            self.prose(l,y+469.,1030.,133.,23.,GOLD,note);
            if busy{self.bounded(l,y+667.,20.,MINT,tr!(VaultWork),1025.);}
            self.a.rect(l,y+720.,1030.,1.,LINE,0.82);
            self.button(l,at,220.,49.,if busy{Nothing}else{VaultCmd(V::Back)},tr!(Cancel),WHITE,false);
            self.button(r-350.,at,350.,49.,if busy{Nothing}else{VaultCmd(V::Confirm)},accept,GOLD,false);
            return
        }
        if v.can_reconnect(){
            self.bounded(l,y+156.,27.,WHITE,tr!(VaultLocation),1025.);
            self.vault_path(l,y+179.,&v.dir);
            self.prose(l,y+401.,1030.,72.,21.,GOLD,&v.message);
            self.prose(l,y+480.,1030.,83.,19.,WHITE,tr!(VaultReconnectNote));
            self.prose(l,y+570.,1030.,99.,18.,MUTE,tr!(VaultNewLocalNote));
            self.a.rect(l,y+720.,1030.,1.,LINE,0.82);
            self.key_button(l,at,183.,49.,Cancel,tr!(Back),"Esc",WHITE,false);
            self.button(l+303.,at,336.,49.,VaultCmd(V::Home),tr!(VaultNewLocal),GOLD,false);
            self.button(r-361.,at,361.,49.,VaultCmd(V::Move),tr!(VaultReconnect),MINT,true);
            return
        }
        if let Some(row)=v.selected.and_then(|i|v.entries.get(i)){
            self.bounded(l,y+150.,21.,MINT,&history::full_stamp(row.time),650.);
            self.end(r,y+150.,20.,MUTE,&msg!(FileCount,num(row.files as u64)));
            self.bounded(l,y+219.,46.,WHITE,&size(row.bytes),1000.);
            self.vault_path(l,y+249.,&row.original);
            self.prose(l,y+475.,1030.,88.,20.,MUTE,tr!(VaultHint));
            let cart=!self.s.cart.is_empty();
            let info=if busy{tr!(VaultBusy)}else if !v.message.is_empty(){&v.message}else if cart{tr!(VaultCart)}else{""};
            self.prose(l,y+577.,1030.,88.,19.,if busy{MINT}else{GOLD},info);
            self.a.rect(l,y+720.,1030.,1.,LINE,0.82);
            self.button(l,at,171.,49.,if busy{Nothing}else{VaultCmd(V::Back)},tr!(Back),WHITE,false);
            self.button(l+192.,at,255.,49.,if busy{Nothing}else{VaultCmd(V::Remove)},tr!(VaultRemove),GOLD,false);
            self.button(r-284.,at,284.,49.,if busy||cart{Nothing}else{VaultCmd(V::Restore)},tr!(VaultRestore),MINT,true);
            return
        }
        let act=|cmd|if v.offline||busy{Nothing}else{VaultCmd(cmd)};
        let path=tail(self.a,&v.dir.to_string_lossy(),582.,18.);
        self.bounded(l,y+125.,18.,WHITE,&path,582.);
        self.button(r-429.,y+100.,201.,40.,act(V::Move),tr!(VaultMove),MINT,false);
        if v.custom(){
            self.button(r-218.,y+100.,218.,40.,act(V::Home),tr!(VaultHome),WHITE,false);
        }else{
            self.button(r-218.,y+100.,218.,40.,if v.used>0{act(V::Open)}else{Nothing},tr!(VaultOpen),WHITE,false);
        }
        self.bounded(l,y+185.,20.,WHITE,tr!(VaultQuota),305.);
        for (i,gb) in LIMITS.into_iter().enumerate(){
            let bytes=gb*1_000_000_000;
            let active=v.limit==bytes;
            self.button(l+332.+i as f32*142.,y+156.,130.,42.,
                if v.used>bytes{Nothing}else{act(V::Limit(gb))},
                &format!("{gb} GB"),if active{MINT}else{WHITE},active);
        }
        self.prose(l,y+204.,1030.,46.,17.,MUTE,tr!(VaultNote));
        if v.pending_count()>0{
            self.a.round(l,y+255.,1030.,53.,9.,GOLD,0.09);
            self.bounded(l+15.,y+289.,19.,GOLD,&msg!(VaultPartial,v.pending_count(),size(v.pending_bytes())),636.);
            self.button(r-335.,y+261.,325.,40.,act(V::Repair),tr!(VaultRepair),GOLD,false);
        }else{
            self.bounded(l,y+287.,19.,MINT,tr!(VaultOverview),644.);
        }
        if v.entries.is_empty(){
            self.a.round(l,y+320.,1030.,266.,17.,INK,0.65);
            self.cube(l+515.,y+391.,22.,MINT);
            let text=if v.offline{tr!(VaultOffline)}else if v.pending_count()>0{tr!(VaultRepair)}else{tr!(VaultEmpty)};
            self.bounded(l+40.,y+457.,26.,WHITE,text,950.);
            self.prose(l+40.,y+475.,950.,80.,18.,MUTE,if v.pending_count()>0{tr!(VaultRepairNote)}else{tr!(VaultReview)});
        }
        for (i,row) in v.entries.iter().enumerate().skip(v.page*PAGE).take(PAGE){
            let t=y+321.+(i%PAGE)as f32*59.;
            self.a.round(l,t,1030.,54.,10.,INK,0.77);
            self.a.disc(l+21.,t+27.,5.,if row.expired(){GOLD}else{MINT},1.);
            let path=tail(self.a,&row.original.to_string_lossy(),579.,18.);
            self.text(l+39.,t+22.,18.,WHITE,&path);
            let mut line=format!("{}   ·   {}",history::full_stamp(row.time),msg!(FileCount,num(row.files as u64)));
            if row.expired(){line.push_str("   ·   ");line.push_str(tr!(VaultExpire));}
            self.bounded(l+39.,t+44.,15.,MUTE,&line,566.);
            self.end(r-236.,t+35.,19.5,MINT,&size(row.bytes));
            self.button(r-210.,t+7.,197.,40.,act(V::Choose(i)),tr!(Review),WHITE,false);
        }
        let (msg,color)=if v.message.is_empty(){(tr!(VaultHint),MUTE)}else{(v.message.as_str(),GOLD)};
        self.prose(l,y+625.,1030.,70.,18.,color,msg);
        self.a.rect(l,y+719.,1030.,1.,LINE,0.82);
        let pages=v.entries.len().div_ceil(PAGE);
        if pages>1{
            self.button(l,at,141.,46.,if v.page==0{Nothing}else{act(V::Page(-1))},tr!(SchedulePrev),WHITE,false);
            self.cn(l+202.,at+30.,18.,MUTE,&format!("{} / {pages}",v.page+1));
            self.button(l+260.,at,141.,46.,if v.page+1<pages{act(V::Page(1))}else{Nothing},tr!(ScheduleNext),WHITE,false);
        }
        self.button(r-454.,at,243.,48.,if v.entries.is_empty(){Nothing}else{act(V::Empty)},tr!(VaultClear),GOLD,false);
        self.key_button(r-197.,at,197.,48.,Cancel,tr!(Back),"Esc",MINT,false);
    }
}
