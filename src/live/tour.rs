//! A demo's camera follows multi-second sections of the recording rather
//! than the last write. The same timestamp produces the same framing on
//! replay, seeking and export. No file names are needed for the plan.
use super::{city, Pt, Recording, Scenario};

#[derive(Clone,Copy,Debug)]
pub(crate) struct Shot {
    pub target:Pt,
    pub angle:f32,
    pub zoom:f32,
    pub focus:Option<usize>,
}

fn mix(a:Pt,b:Pt,k:f32)->Pt{ (a.0+(b.0-a.0)*k,a.1+(b.1-a.1)*k) }
fn ease(t:f32)->f32{
    let t=t.clamp(0.,1.);
    t*t*t*(10.+t*(6.*t-15.))
}

impl Recording {
    /// Simulations have known totals. Keep the centre tower visibly growing
    /// even past 1 GB. Live observations always retain their absolute scale.
    pub(super) fn height(&self,bytes:u64)->f32{
        if bytes==0{return 0.}
        match self.scenario {
            Some(Scenario::Game)=>0.45+19.5*(bytes as f64/self.peak.max(1)as f64).powf(0.82)as f32,
            Some(Scenario::Zip)=>0.6+16.*(bytes as f64/1_200_000_000.).sqrt().min(1.)as f32,
            _=>super::tower(bytes),
        }
    }

    fn lead_in(&self,start:f32,span:f32)->Option<usize>{
        let a=&self.frames[self.index(start)];
        let b=&self.frames[self.index(start+span)];
        b.plots.iter().enumerate().filter_map(|(i,plot)|{
            let plot=plot.as_ref()?;
            let before=a.plots.get(i).and_then(Option::as_ref)
                .filter(|p|p.generation==plot.generation).map_or(0,|p|p.bytes);
            let delta=plot.bytes.saturating_sub(before);
            (delta>0).then_some((i,delta))
        }).max_by_key(|&(_,delta)|delta).map(|(i,_)|i)
    }

    pub(super) fn shot(&self,tick:f32)->Option<Shot>{
        let kind=self.scenario?;
        let end=self.duration();
        let u=(tick/end.max(0.001)).clamp(0.,1.);
        let (span,weight,zoom,turn)=match kind{
            Scenario::Game=>(end,0.,23.,0.46),
            Scenario::Zip=>(4.,0.42,17.5,0.32),
            Scenario::Npm=>(5.5,0.44,17.0,0.28),
        };
        let chapter=((tick/span).floor()*span).min(end-0.01);
        let current=self.lead_in(chapter,span);
        let previous=if chapter<=0.{None}else{self.lead_in(chapter-span,span)};
        let pan=ease((tick-chapter)/3.);
        let point=|lot:Option<usize>|mix((0.,0.),lot.map_or((0.,0.),city::grid),weight);
        let tracked=mix(point(previous),point(current),pan);
        let focus=if pan<0.45{previous.or(current)}else{current.or(previous)};
        let sample=&self.frames[self.index(tick)];
        let visible=|i:&usize|sample.plots.get(*i).and_then(Option::as_ref).is_some_and(|p|p.bytes>0);
        let focus=focus.filter(visible).or_else(||previous.filter(visible));
        // Gradually frame the whole neighborhood *before* the last sample.
        // The four-second hold then shows the entire completed city.
        let (middle,wide)=self.finale().unwrap_or(((0.,0.),zoom));
        let reveal=ease((tick-end+5.)/5.);
        Some(Shot{target:mix(tracked,middle,reveal),focus,
            angle:crate::camera::HOME_ANGLE+turn*(ease(u)-0.5),
            zoom:zoom+(wide.min(zoom)-zoom)*reveal})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::live::Session;

    #[test]
    fn camera_takes_a_continuous_path_and_limits_subject_switches(){
        for kind in Scenario::ALL{
            let s=Session::example(kind);
            let r=s.recording();
            let clean=r.anonymous();
            assert_eq!(clean.scenario,Some(kind));
            let mut last=r.shot(0.).unwrap();
            let mut changes=0;
            let mut subject=None;
            for f in 1..=(r.duration()*30.).ceil()as i32 {
                let t=(f as f32/30.).min(r.duration());
                let shot=r.shot(t).unwrap();
                let distance=(shot.target.0-last.target.0).hypot(shot.target.1-last.target.1);
                assert!(distance<0.7,"{kind:?}, {t}: pan of {distance}");
                assert!((shot.angle-last.angle).abs()<0.003);
                assert!((shot.zoom-last.zoom).abs()<0.22);
                assert_eq!(clean.shot(t).unwrap().target,shot.target);
                if let Some(i)=shot.focus{
                    assert!(r.frames[r.index(t)].plots[i].as_ref().is_some_and(|p|p.bytes>0));
                    if subject!=Some(i){changes+=1;subject=Some(i);}
                }
                last=shot;
            }
            assert!(changes>0 && changes<=6,"{kind:?}: {changes}");
            assert_eq!(last.target,r.finale().unwrap().0);
        }
    }

    #[test]
    fn simulated_download_keeps_growing_through_the_last_quarter(){
        let s=Session::example(Scenario::Game);
        let rec=s.recording();
        assert_eq!(rec.height(0),0.);
        assert!(rec.height(rec.peak/10)<rec.height(rec.peak)*0.25);
        assert!(rec.height(rec.peak*3/4)<rec.height(rec.peak)*0.9);
        assert!(rec.frames.windows(2).all(|p|rec.height(p[0].total)<rec.height(p[1].total)));
    }
}
