use super::*;
use crate::report::Command;

impl Paint<'_>{
    pub(super) fn reports_dialog(&mut self){
        let s=self.s;
        let p=&s.reports;
        let (x,y)=self.report_frame(tr!(ReportsTitle),s.live.sample);
        let scope=tail(self.a,&s.live.root.to_string_lossy(),725.,18.);
        self.bounded(x,y+105.,18.,MUTE,&format!("{}   ·   {scope}",tr!(SpaceFolder)),1040.);
        self.prose(x,y+125.,1040.,57.,20.,WHITE,tr!(ReportBody));
        let root=s.live.at(0);
        let details=[
            (tr!(LiveTotal),size(root.bytes),MINT),
            (&crate::lang::heading(tr!(Files)),num(root.files.into()),WHITE),
            (tr!(History30),num(s.series.len() as u64),WHITE),
        ];
        for (i,(label,value,c)) in details.into_iter().enumerate(){
            let l=x+352.*i as f32;
            self.a.round(l,y+200.,336.,88.,11.,INK,0.87);
            self.bounded(l+18.,y+230.,17.,MUTE,label,296.);
            self.bounded(l+17.,y+270.,31.,c,&value,296.);
        }
        let act=|cmd|if p.busy(){Nothing}else{ReportCmd(cmd)};
        for(i,(key,label,on)) in [(Command::Names,tr!(ReportNames),p.names),(Command::Check,tr!(ReportCheck),p.check)].into_iter().enumerate(){
            if i==1&&s.live.sample{continue}
            let t=y+311.+i as f32*54.;
            self.bounded(x,t+28.,19.,WHITE,label,816.);
            self.button(x+839.,t,201.,42.,act(key),if on{tr!(On)}else{tr!(Off)},if on{GOLD}else{MUTE},on);
        }
        self.a.rect(x,y+426.,1040.,1.,LINE,0.8);
        self.text(x,y+463.,17.,MUTE,tr!(ReportOutput));
        let dir=p.dir.as_ref().map(|d|tail(self.a,&d.to_string_lossy(),803.,20.)).unwrap_or_else(||tr!(PickFolder).into());
        self.bounded(x,y+497.,20.,WHITE,&dir,809.);
        self.button(x+839.,y+451.,201.,48.,act(Command::Pick),tr!(PickFolder),WHITE,false);
        self.a.round(x,y+524.,1040.,65.,12.,INK,0.8);
        let (note,c)=if p.busy(){(tr!(ReportPending).to_owned(),MINT)}
            else if !p.message.is_empty(){(p.message.clone(),GOLD)}
            else if let Some(path)=&p.saved{
                (format!("{}   ·   {}",tr!(ReportSaved),path.file_name().unwrap_or_default().to_string_lossy()),MINT)
            }else{(tr!(ReportPrivacy).to_owned(),if p.names{GOLD}else{MUTE})};
        self.prose(x+20.,y+528.,1000.,57.,18.,c,&note);
        if p.busy(){
            self.button(x+795.,y+621.,245.,53.,ReportCmd(Command::Stop),tr!(ScheduleCancel),GOLD,false);
        }else{
            if p.saved.is_some(){self.button(x,y+621.,248.,53.,act(Command::Open),tr!(ReportOpen),WHITE,false);}
            self.button(x+500.,y+621.,264.,53.,act(Command::Csv),&format!("CSV   ·   {}",tr!(ScheduleSave)),MINT,false);
            self.button(x+776.,y+621.,264.,53.,act(Command::Pdf),&format!("PDF   ·   {}",tr!(ScheduleSave)),MINT,true);
        }
    }
}
