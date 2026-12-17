use super::*;
use crate::{
    app::insights::{Command as Cmd, Content, Copies, Panel, Projection, GROUPS, MEMBERS, ROWS, WIDTH},
    forecast::{Reason,HORIZONS},search::{Filter,Search as Query},duplicates::photos,
};
const PURPLE:u32=0xd4a0ff;
const L:f32=26.;
const WIDE:f32=WIDTH-2.*L;
const ROW:f32=60.;

fn days(n:u32)->String {msg!(ForecastUnits,n)}
fn wrap(a:&mut Art,s:&str)->Vec<String>{
    let mut lines=Vec::new();
    let mut line=String::new();
    for word in s.split_whitespace(){
        let next=if line.is_empty(){word.to_owned()}else{format!("{line} {word}")};
        if a.width(&next,20.)>WIDE {
            if !line.is_empty(){lines.push(std::mem::take(&mut line));}
            let mut pieces=path_lines(a,word,WIDE,20.);
            line=pieces.pop().unwrap_or_default();
            lines.extend(pieces);
        }else{line=next}
    }
    if !line.is_empty(){lines.push(line);}
    lines
}
fn relative(tree:&Tree,id:Id)->String {
    let path=tree.path(id);
    path.strip_prefix(&tree.root).unwrap_or(&path).to_string_lossy().into_owned()
}

impl Paint<'_>{
    pub(super) fn insights(&mut self,p:&Panel){
        let w=self.a.w;let h=self.a.h;
        let (active,accent,title)=match &p.content {
            Content::Find(_)=>(Search,MINT,tr!(SearchFiles)),
            Content::Copies(_)=>(Duplicates,PURPLE,"Duplicate City"),
            Content::Photos(_)=>(Insight(Cmd::Similar),PURPLE,tr!(SimilarPhotos)),
            Content::Future(_)=>(Forecast,GOLD,tr!(ForecastTitle)),
        };
        // The labels and arcs sit over the buildings but behind the panel.
        if matches!(active,Duplicates|Insight(Cmd::Similar)) {self.links(p);}
        if let Some(id)=p.selected_id() {
            if let Some(&(_,point))=self.s.scene.labels.iter().find(|(k,_)|*k==id) {
                let n=p.tree.at(id);
                if point.0>WIDTH && point.0<w && point.1>92. && point.1<h-90. {
                    let cost=if n.alias(){tr!(HardLink).into()}else{size(n.bytes)};
                    callout(self.a,[WIDTH+24.,112.,w-24.,h-129.],point,&n.title(),&cost,21.,accent);
                }
            }
        }
        self.zone(0.,0.,WIDTH,h,Nothing);
        self.a.rect(0.,0.,WIDTH,h,BG,0.976);
        self.a.rect(WIDTH-1.,0.,1.,h,LINE,0.9);
        self.a.glow(39.,40.,38.,38.,accent,0.16);self.cube(42.,40.,18.,accent);
        self.text(75.,50.,29.,WHITE,"DiskSpire");
        let context=if p.tree.sample{tr!(SampleCity)}else{tr!(Location)};
        self.bounded(245.,45.,16.,accent,context,159.);
        self.guide_icon(419.,18.);
        self.a.rect(L,79.,WIDE,1.,LINE,0.85);
        self.bounded(L,124.,32.,WHITE,title,WIDE);
        let path=tail(self.a,&p.tree.root.to_string_lossy(),WIDE,17.);
        self.text(L,155.,17.,MUTE,&path);

        let x=WIDTH+21.;
        self.pane(x,19.,715.,64.,16.,0.93);
        let mut left=x+9.;
        for (act,name,tint,width) in [(Search,tr!(SearchFiles),MINT,126.),(Duplicates,tr!(Copies),PURPLE,152.),
            (Insight(Cmd::Similar),tr!(SimilarPhotos),PURPLE,218.),(Forecast,tr!(ForecastTitle),GOLD,180.)]{
            self.button(left,28.,width,46.,act,name,tint,active==act);left+=width+7.;
        }
        self.button(w-408.,28.,135.,46.,Reset,tr!(Center),WHITE,false);
        self.key_button(w-261.,28.,237.,46.,Cancel,tr!(Back),"Esc",WHITE,false);
        match &p.content{
            Content::Find(query)=>self.find(p,query),
            Content::Copies(c)=>self.copies(p,c),
            Content::Photos(g)=>self.similar(p,g),
            Content::Future(f)=>self.prediction(f),
        }
        let bottom=h-80.;
        self.pane(x,bottom,w-x-24.,60.,14.,0.94);
        self.zone(x,bottom,w-x-24.,60.,Nothing);
        let status=if p.tree.sample{tr!(DemoHint)}else{tr!(LiveReadOnly)};
        let status=if let Some(id)=p.selected_id(){relative(&p.tree,id)}
            else if active==Forecast{tr!(ForecastCity).to_owned()}else{status.to_owned()};
        let demo_search=p.tree.sample && active==Search && p.selected_id().is_some();
        let right=if demo_search{408.}else if p.tree.sample {205.}else if p.selected_id().is_some(){435.}else{40.};
        let label=tail(self.a,&status,w-x-right-65.,19.);
        self.text(x+22.,bottom+37.,19.,accent,&label);
        if p.tree.sample{
            if demo_search {self.button(w-421.,bottom+8.,185.,44.,Dive,tr!(Locate),MINT,false);}
            self.button(w-222.,bottom+8.,185.,44.,Folder,tr!(PickFolder),MINT,false);
        }else if p.selected_id().is_some(){
            self.button(w-462.,bottom+8.,223.,44.,Reveal,tr!(Reveal),WHITE,false);
            self.button(w-227.,bottom+8.,190.,44.,Dive,tr!(Locate),MINT,true);
        }
    }

    fn pager(&mut self,y:f32,start:usize,len:usize,per:usize,members:bool){
        let label=format!("{}–{}  /  {}",num((start+1).min(len)as u64),num((start+per).min(len)as u64),num(len as u64));
        self.bounded(L,y+26.,16.,MUTE,&label,WIDE-120.);
        for (i,(d,enabled,name)) in [(-1,start>0,"‹"),(1,start+per<len,"›")].iter().enumerate(){
            let cmd=if members{Cmd::Members(*d)}else{Cmd::Page(*d)};
            self.button(WIDTH-L-102.+i as f32*55.,y,47.,36.,if *enabled{Insight(cmd)}else{Nothing},name,WHITE,false);
        }
    }
    fn result_row(&mut self,y:f32,id:Id,i:usize,p:&Panel,tint:u32){
        let selected=i==p.selected;
        let n=p.tree.at(id);let cost=if n.alias(){fit(self.a,tr!(HardLink),121.,18.)}else{size(n.bytes)};
        if selected||self.over(L-5.,y,WIDE+10.,ROW-3.){
            self.a.round(L-5.,y,WIDE+10.,ROW-3.,9.,tint,if selected{0.14}else{0.07});
        }
        if selected{self.a.round(L-5.,y+6.,3.,ROW-16.,1.5,tint,1.);}
        let name=fit(self.a,&n.title(),WIDE-145.,19.);
        self.text(L+9.,y+23.,19.,WHITE,&name);
        self.end(WIDTH-L-7.,y+23.,18.,tint,&cost);
        let when=if let Content::Find(query)=&p.content{
            let t=query.active_time(n);
            Some(if t==0{"—".to_string()}else{human_age(t)})
        }else{None};
        let extra=when.as_ref().map_or(0.,|s|self.a.width(s,14.)+16.);
        let location=tail(self.a,&relative(&p.tree,id),WIDE-20.-extra,15.);
        self.text(L+9.,y+46.,15.,MUTE,&location);
        if let Some(when)=when{self.end(WIDTH-L-7.,y+46.,14.,FAINT,&when);}
        self.zone(L-5.,y,WIDE+10.,ROW-3.,Insight(Cmd::Pick(i)));
    }
    fn find(&mut self,p:&Panel,s:&Query){
        let filter=|v|Insight(Cmd::Filter(v));
        self.a.round(L,181.,WIDE,55.,12.,INK,0.9);
        self.a.outline(L,181.,WIDE,55.,12.,1.6,MINT,0.92);
        let q=tail(self.a,&s.text,WIDE-37.,20.);
        if q.is_empty(){self.bounded(L+18.,215.,19.,FAINT,tr!(FindHint),WIDE-30.);}
        else{self.text(L+17.,215.,20.,WHITE,&q);}
        let at=L+15.+self.a.width(&q,20.);
        if (self.s.time*2.)as i32%2==0{self.a.rect(at,197.,1.8,24.,MINT,0.95);}
        self.text(L,262.,15.,FAINT,".zip    >1GB    unused:6m    age:180d    ext:mp4,mov");
        for (i,v) in [100_000_000,1_000_000_000].into_iter().enumerate(){
            self.button(L+139.*i as f32,280.,130.,40.,filter(Filter::Size(v)),&format!("> {}",size(v)),MINT,s.min_bytes==v);
        }
        self.button(L+278.,280.,168.,40.,filter(Filter::Reset),tr!(ResetFilters),WHITE,false);
        let basis=if s.by_access{tr!(Accessed)}else{tr!(Modified)};
        self.button(L,332.,155.,40.,filter(Filter::Access),&format!("{basis}  ↔"),WHITE,false);
        for (i,d) in [30u64,180].into_iter().enumerate(){
            self.button(L+165.+i as f32*144.,332.,137.,40.,filter(Filter::Age(d)),&msg!(AgeMin,d),MINT,s.days==d);
        }
        let mut x=L;
        // Keep the active extension visible even when the row is full.
        let facets=&s.result.facets;
        let active=facets.iter().position(|v|*v==s.extension);
        for i in active.into_iter().chain((0..facets.len()).filter(|&i|Some(i)!=active)){
            let ext=&facets[i];
            let width=(self.a.width(ext,16.)+33.).clamp(53.,110.);
            if x+width>WIDTH-L+0.5{break}
            self.button(x,387.,width,35.,filter(Filter::Extension(i)),&format!(".{ext}"),MINT,s.extension==*ext);
            x+=width+6.;
        }
        self.a.rect(L,441.,WIDE,1.,LINE,0.85);
        self.bounded(L,471.,17.,MUTE,tr!(FindScope),WIDE-175.);
        self.end(WIDTH-L,471.,15.,FAINT,if s.showing_access(){tr!(Accessed)}else{tr!(Modified)});
        let count=num(s.result.count as u64);
        self.bounded(L,512.,28.,WHITE,&format!("{count} {}",tr!(Files)),264.);
        self.end(WIDTH-L,512.,25.,MINT,&size(s.result.bytes));
        let start=p.selected/ROWS*ROWS;
        if s.pending||s.result.ids.is_empty(){
            self.bounded(L,590.,21.,MUTE,if s.pending{tr!(Scanning)}else{tr!(NoMatches)},WIDE);
        }else{
            for(i,&id)in s.result.ids.iter().enumerate().skip(start).take(ROWS){
                self.result_row(527.+(i-start)as f32*ROW,id,i,p,MINT);
            }
            self.pager(891.,start,s.result.ids.len(),ROWS,false);
        }
        if !s.pending {
            let mut notices=Vec::new();
            if !s.result.ids.is_empty(){notices.push(tr!(GuideSearch).to_string());}
            if s.result.count>p.visible().len(){notices.push(msg!(LiveLimited,num(p.visible().len()as u64),count));}
            if s.uses_access{
                notices.push(tr!(AccessHint).into());
            }
            if p.tree.at(0).skipped>0 {notices.push(tr!(RangePartial).into());}
            if !notices.is_empty(){self.notice_on_city(&notices.join("   ·   "),MINT);}
        }
    }
    fn notice_on_city(&mut self,s:&str,tint:u32){
        let width=(self.a.width(s,17.)+39.).min(self.a.w-WIDTH-42.);
        self.pane(WIDTH+21.,96.,width,41.,10.,0.94);
        self.bounded(WIDTH+40.,123.,17.,tint,s,width-28.);
    }
    fn scan_progress(&mut self,(done,total):(usize,usize)){
            self.text(L,237.,25.,PURPLE,tr!(Scanning));
            let caption=if total>0 {format!("{} / {}",num(done as u64),num(total as u64))}else{"…".to_string()};
            self.text(L,282.,29.,WHITE,&caption);
            self.a.round(L,311.,WIDE,9.,4.,LINE,0.6);
            if done>0{self.a.round(L,311.,WIDE*done as f32/total.max(1)as f32,9.,4.,PURPLE,1.);}
            self.button(L,367.,WIDE,49.,Cancel,tr!(Cancel),WHITE,false);
    }
    fn comparison_failed(&mut self){
        self.prose(L,215.,WIDE,80.,20.,GOLD,tr!(Failed));
        self.button(L,330.,WIDE,52.,Insight(Cmd::Verify),tr!(ScanAgain),PURPLE,true);
    }
    fn copies(&mut self,p:&Panel,c:&Copies){
        if p.rescanning(){return self.scan_progress((0,0))}
        if let Some(task)=&c.task{return self.scan_progress(task.progress())}
        if c.failed{return self.comparison_failed()}
        let Some(report)=&c.report else{
            self.text(L,223.,22.,PURPLE,"SHA-256");
            let lines=wrap(self.a,tr!(CheckBody));
            for(i,line)in lines.iter().enumerate(){self.text(L,270.+i as f32*28.,20.,WHITE,line);}
            self.bounded(L,410.,17.,MUTE,tr!(LiveReadOnly),WIDE);
            self.button(L,448.,WIDE,52.,Insight(Cmd::Verify),tr!(CheckCopies),PURPLE,true);
            return
        };
        self.bounded(L,204.,18.,MUTE,tr!(ExtraBytes),WIDE);
        self.bounded(L,268.,54.,PURPLE,&size(c.extra),WIDE);
        let count=report.groups.len();
        self.bounded(L,308.,21.,WHITE,&msg!(CopyGroup,num(count as u64)),240.);
        if !p.tree.sample{
            self.button(281.,279.,191.,39.,Insight(Cmd::Verify),tr!(ScanAgain),WHITE,false);
        }
        if p.cart_changed||report.skipped>0 {
            let mut notices=Vec::new();
            if p.cart_changed{notices.push(tr!(PhotoCartChanged).to_owned());}
            if count!=0{notices.push(tr!(GuideCopies).to_owned());}
            if report.skipped>0{notices.push(msg!(Excluded,num(report.skipped as u64)));}
            self.notice_on_city(&notices.join("   ·   "),GOLD);
        }
        let Some(group)=report.groups.get(c.group) else {
            self.bounded(L,409.,20.,MUTE,tr!(NoCopies),WIDE);return
        };
        let start=c.group/GROUPS*GROUPS;
        for (i,g) in report.groups.iter().enumerate().skip(start).take(GROUPS){
            let y=337.+(i-start)as f32*58.;let active=i==c.group;
            if active||self.over(L,y,WIDE,55.){
                self.a.round(L-6.,y,WIDE+12.,55.,10.,PURPLE,if active{0.17}else{0.07});
            }
            let tint=if active{PURPLE}else{MUTE};
            self.a.disc(L+21.,y+27.,15.,tint,0.16);
            self.cn(L+21.,y+33.,16.,tint,&num(g.ids.len()as u64));
            let name=fit(self.a,&p.tree.at(g.ids[0]).title(),WIDE-188.,19.);
            self.text(L+49.,y+24.,19.,WHITE,&name);
            self.text(L+49.,y+44.,15.,MUTE,&format!("{} × {}",num(g.ids.len()as u64),size(g.bytes)));
            self.end(WIDTH-L-7.,y+33.,19.,tint,&size(g.redundant_bytes()));
            self.zone(L-6.,y,WIDE+12.,55.,Insight(Cmd::Group(i)));
        }
        self.pager(578.,start,count,GROUPS,false);
        self.a.rect(L,632.,WIDE,1.,LINE,0.8);
        self.bounded(L,666.,19.,WHITE,tr!(GroupFiles),270.);
        let label=msg!(CopyCount,num(group.ids.len()as u64));
        self.end(WIDTH-L,666.,16.,PURPLE,&label);
        let first=p.selected/MEMBERS*MEMBERS;
        for (i,&id) in group.ids.iter().enumerate().skip(first).take(MEMBERS){
            self.result_row(686.+(i-first)as f32*ROW,id,i,p,PURPLE);
        }
        self.pager(888.,first,group.ids.len(),MEMBERS,true);
        if report.skipped==0&&!p.cart_changed {
            let note=if p.tree.sample{tr!(GuideCopies).to_owned()}else{format!("{}   ·   {}",tr!(Verified),tr!(GuideCopies))};
            self.notice_on_city(&note,PURPLE);
        }
    }

    fn similar(&mut self,p:&Panel,g:&photos::Gallery){
        if p.rescanning(){return self.scan_progress((0,0))}
        if let Some(progress)=g.progress(){return self.scan_progress(progress)}
        if g.failed{return self.comparison_failed()}
        let Some(report)=&g.report else{
            self.bounded(L,217.,20.,PURPLE,"JPEG   PNG   GIF   WebP   BMP   TIFF",WIDE);
            self.prose(L,244.,WIDE,88.,20.,WHITE,tr!(PhotoBody));
            self.bounded(L,374.,18.,MUTE,tr!(LiveReadOnly),WIDE);
            self.button(L,410.,WIDE,52.,Insight(Cmd::Verify),tr!(PhotoCheck),PURPLE,true);
            return
        };
        let count=report.pairs.len();
        let percent=|v:u16|crate::lang::percent(format!("{:.1}",v as f32/10.));
        if !p.tree.sample{
            self.button(281.,181.,191.,39.,Insight(Cmd::Verify),tr!(ScanAgain),WHITE,false);
        }
        if report.skipped>0 || report.limited || p.tree.at(0).skipped>0 || p.cart_changed{
            let mut notices=Vec::new();
            if p.cart_changed{notices.push(tr!(PhotoCartChanged).to_owned());}
            if p.tree.at(0).skipped>0||report.limited{notices.push(tr!(RangePartial).to_string())}
            if report.skipped>0{notices.push(msg!(Excluded,num(report.skipped as u64)))}
            if report.limited&&count>0{notices.push(msg!(PhotoLimited,num(count as u64)))}
            self.notice_on_city(&notices.join("   ·   "),GOLD);
        }
        let Some(pair)=g.current() else{
            let note=if report.examined==0{tr!(PhotoEmpty)}else{tr!(PhotoNone)};
            self.prose(L,302.,WIDE,80.,21.,MUTE,note);return
        };
        self.bounded(L,209.,19.,MUTE,tr!(PhotoScore),232.);
        self.bounded(L,269.,53.,PURPLE,&percent(pair.score),261.);
        self.prose(L,287.,WIDE,76.,18.,WHITE,tr!(PhotoGuide));
        self.a.rect(L,386.,WIDE,1.,LINE,0.8);
        let card_w=425.;
        let center=(self.a.w+WIDTH)*0.5;
        let top=self.a.h-409.;
        for (i,&id) in pair.ids.iter().enumerate(){
            let selected=p.selected==i;
            let node=p.tree.at(id);
            let (w,h)=pair.sizes[i];
            let mark=if i==0{"A"}else{"B"};
            let y=402.+i as f32*79.;
            let x=center-card_w-9.+i as f32*(card_w+18.);
            let tint=if selected{PURPLE}else{WHITE};
            if selected||self.over(L,y,WIDE,73.){self.a.round(L-5.,y,WIDE+10.,73.,10.,PURPLE,if selected{0.14}else{0.06});}
            self.a.disc(L+21.,y+36.,15.,PURPLE,0.22);
            self.cn(L+21.,y+42.,16.,tint,mark);
            let path=tail(self.a,&relative(&p.tree,id),WIDE-58.,18.);
            self.text(L+48.,y+30.,18.,tint,&path);
            self.bounded(L+48.,y+56.,16.,MUTE,&format!("{w} × {h}   ·   {}",size(node.bytes)),WIDE-58.);
            self.zone(L-5.,y,WIDE+10.,73.,Insight(Cmd::Pick(i)));

            self.pane(x,top,card_w,313.,16.,0.96);
            self.a.outline(x,top,card_w,313.,16.,1.7,tint,if selected{1.}else{0.3});
            self.text(x+19.,top+31.,18.,tint,mark);
            let title=fit(self.a,&node.title(),card_w-66.,18.);
            self.text(x+46.,top+31.,18.,WHITE,&title);
            self.a.round(x+16.,top+47.,card_w-32.,213.,8.,0x020916,1.);
            if let Some(img)=&g.previews[i]{
                self.a.photo(i,[x+20.,top+51.,card_w-40.,205.],img);
            }else{
                let label=if g.waiting{tr!(Scanning)}else{tr!(PhotoUnavailable)};
                self.cn(x+card_w*0.5,top+160.,18.,MUTE,label);
            }
            self.bounded(x+19.,top+293.,18.,MUTE,&format!("{w} × {h}"),152.);
            if pair.larger()==Some(i){
                self.bounded(x+181.,top+293.,17.,MINT,tr!(PhotoKeep),card_w-200.);
            }
            self.zone(x,top,card_w,313.,Insight(Cmd::Pick(i)));
        }
        self.a.rect(L,576.,WIDE,1.,LINE,0.8);
        self.bounded(L,609.,20.,WHITE,&msg!(PhotoPairs,num(count as u64)),WIDE);
        let start=g.index/photos::ROWS*photos::ROWS;
        for (i,entry) in report.pairs.iter().enumerate().skip(start).take(photos::ROWS){
            let y=626.+(i-start)as f32*63.;
            let selected=i==g.index;
            if selected||self.over(L,y,WIDE,59.){self.a.round(L-5.,y,WIDE+10.,59.,10.,PURPLE,if selected{0.17}else{0.07});}
            let tint=if selected{PURPLE}else{WHITE};
            for (j,&id) in entry.ids.iter().enumerate(){
                let file=fit(self.a,&p.tree.at(id).title(),WIDE-135.,16.8);
                self.text(L+11.,y+23.+j as f32*22.,16.8,if j==0{tint}else{MUTE},&file);
            }
            self.end(WIDTH-L-9.,y+37.,20.,tint,&percent(entry.score));
            self.zone(L-5.,y,WIDE+10.,59.,Insight(Cmd::Group(i)));
        }
        if count>photos::ROWS{self.pager(889.,start,count,photos::ROWS,false);}
    }

    // Animate the connections in the same camera projection as the roof
    // labels. Bound the number of segments even for very large groups.
    fn links(&mut self,p:&Panel){
        let Some(id)=p.selected_id() else{return};
        let labels=&self.s.scene.labels;
        let Some(&(_,start))=labels.iter().find(|(k,_)|*k==id) else{return};
        for (j,&(other,end)) in labels.iter().filter(|(k,_)|*k!=id).take(18).enumerate(){
            let lift=(0.32*(end.0-start.0).abs()+110.).min(255.);
            let mid=((start.0+end.0)*0.5,(start.1.min(end.1)-lift).max(85.));
            let path=|t:f32|{
                let u=1.-t;
                (start.0*u*u+mid.0*2.*u*t+end.0*t*t,start.1*u*u+mid.1*2.*u*t+end.1*t*t)
            };
            let mut last=start;
            for i in 1..=28{
                let at=path(i as f32/28.);
                self.a.line(last,at,11.,0x8e46ff,0.17);
                self.a.line(last,at,4.,0xa958ff,0.93);
                self.a.line(last,at,1.55,0xf5edff,1.);
                last=at;
            }
            let pos=path(if self.s.calm{0.5}else{(self.s.time*0.52+j as f32*0.23).fract()});
            self.a.glow(pos.0,pos.1,22.,22.,PURPLE,0.88);self.a.disc(pos.0,pos.1,4.,WHITE,1.);
            self.a.disc(end.0,end.1,11.,BG,0.94);self.a.disc(end.0,end.1,7.,PURPLE,1.);
            if let Some(i)=p.visible().iter().position(|k|*k==other){
                self.zone(end.0-15.,end.1-15.,30.,30.,Insight(Cmd::Pick(p.page()+i)));
            }
        }
        self.a.glow(start.0,start.1,33.,33.,PURPLE,0.85);self.a.disc(start.0,start.1,8.,WHITE,1.);
    }

    fn prediction(&mut self,p:&Projection){
        let Some(f)=&p.data else{
            self.bounded(L,255.,19.,MUTE,if p.load.is_some(){tr!(CompareLoading)}else{tr!(ForecastMissing)},WIDE);
            return
        };
        let ready=f.reason==Reason::Ready;
        self.bounded(L,204.,19.,MUTE,tr!(ForecastEta),WIDE);
        let eta=match f.eta_days{
            Some(n) if ready=>days(n.ceil().max(1.)as u32),
            _ if f.reason==Reason::Full=>tr!(ForecastFull).into(),
            _=>"—".to_string(),
        };
        self.bounded(L,273.,58.,if ready{GOLD}else{MUTE},&eta,if ready{264.}else{WIDE});
        if let Some(d)=f.eta_days.filter(|d|ready&&*d<36525.){
            let stamp=history::full_stamp(now().saturating_add((d*DAY as f64)as u64));
            if let Some(date)=stamp.get(..10){self.end(WIDTH-L,268.,21.,GOLD,&format!("≈ {date}"));}
        }
        self.bounded(L,318.,18.,MUTE,tr!(ForecastSpace),245.);
        self.end(WIDTH-L,318.,20.,WHITE,&if f.total>0{size(f.free)}else{"—".into()});
        self.bounded(L,357.,18.,MUTE,tr!(ForecastRate),243.);
        self.end(WIDTH-L,357.,20.,WHITE,&if ready{size(f.daily.round()as u64)}else{"—".into()});
        self.bounded(L,396.,17.,MUTE,&msg!(ForecastPoints,num(f.series.len()as u64)),WIDE);

        let top=419.;let height=124.;
        self.a.round(L,top,WIDE,height,12.,INK,0.95);
        for i in 1..=3{self.a.rect(L+10.,top+height*i as f32/4.,WIDE-20.,1.,LINE,0.48);}
        if let (Some(first),Some(last))=(f.series.first(),f.series.last()){
            let max=f.series.iter().map(|pt|pt.free).max().unwrap_or(1).max(1);
            let left=L+14.;let right=WIDTH-L-14.;let at=if ready{left+(right-left)*0.65}else{right};
            let y=|bytes:u64|top+height-13.-(height-26.)*(bytes as f64/max as f64)as f32;
            let mut previous=None;
            for pt in &f.series{
                let d=last.time.saturating_sub(first.time);
                let x=if d==0{at}else{left+(at-left)*pt.time.saturating_sub(first.time)as f32/d as f32};
                let here=(x,y(pt.free));
                if let Some(before)=previous {self.a.line(before,here,2.7,MINT,0.95);}
                self.a.disc(x,here.1,2.8,MINT,1.);previous=Some(here);
            }
            if ready{
                self.a.rect(at,top+5.,1.,height-10.,WHITE,0.38);
                if let Some(b)=f.projected[p.horizon] {
                    let a=y(f.free);let end=y(b);
                    let to=at+(right-at)*(f.eta_days.unwrap_or(1.)/HORIZONS[p.horizon]as f64).min(1.)as f32;
                    let line=|t:f32|(at+(to-at)*t,a+(end-a)*t);
                    for j in 0..10{self.a.line(line(j as f32/10.),line((j as f32+0.58)/10.),2.5,GOLD,1.);}
                    self.a.disc(to,end,4.,GOLD,1.);
                }
            }
            self.text(L,570.,15.,FAINT,&history::stamp(first.time));
            if ready{self.cn(at,570.,15.,MUTE,tr!(Today));}
            self.end(WIDTH-L,570.,15.,if ready{GOLD}else{MUTE},&if ready{format!("+{}",msg!(DayShort,HORIZONS[p.horizon]))}else{tr!(Today).into()});
        }
        for(i,&d)in HORIZONS.iter().enumerate(){
            self.button(L+152.*i as f32,604.,142.,45.,if ready{Insight(Cmd::Horizon(i))}else{Nothing},&days(d),GOLD,ready&&i==p.horizon);
        }
        if ready{
            self.bounded(L,704.,19.,MUTE,&msg!(ForecastHorizon,HORIZONS[p.horizon]),WIDE);
            self.bounded(L,769.,49.,GOLD,&size(f.projected[p.horizon].unwrap_or(f.free)),WIDE);
            self.bounded(L,822.,18.,MUTE,tr!(TrendUsed),260.);
            self.end(WIDTH-L,822.,21.,WHITE,&size(f.growth(HORIZONS[p.horizon]as f64)));
            self.bounded(L,896.,17.,GOLD,tr!(ForecastAssume),WIDE);
        }else{
            let text=match f.reason{
                Reason::Unavailable=>tr!(ForecastMissing),Reason::VolumeChanged=>tr!(ForecastChanged),
                Reason::Volatile=>tr!(ForecastVolatile),Reason::Flat=>tr!(ForecastFlat),
                Reason::Gaining=>tr!(ForecastGaining),Reason::Full=>tr!(ForecastFull),
                _=>tr!(ForecastNeed)
            };
            let lines=wrap(self.a,text);
            for(i,line)in lines.iter().enumerate(){self.text(L,709.+i as f32*30.,20.,GOLD,line);}
            if f.reason==Reason::Insufficient||f.reason==Reason::VolumeChanged{
                self.button(L,810.,WIDE,49.,Scheduling,tr!(ConfigureScans),MINT,false);
            }
        }
    }
}
