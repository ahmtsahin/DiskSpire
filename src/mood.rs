//! Time of day. Every light in the scene is derived from one clock, so changing the
//! mood plays a short time-lapse instead of swapping palettes.
use crate::camera::V3;
#[derive(Clone,Copy,Debug)]
pub struct Mood{
    /// Elevation and azimuth of the sun or moon in radians.
    pub elev:f32,pub azim:f32,
    pub sun:V3,pub zenith:V3,pub horizon:V3,pub sky:V3,pub bounce:V3,
    /// Street lights, lit window share, wet streets, haze, stars, exposure, neon.
    pub lamp:f32,pub lit:f32,pub wet:f32,pub fog:f32,pub stars:f32,pub expo:f32,pub neon:f32
}
#[derive(Clone,Copy,PartialEq,Eq,Debug)]
pub enum Phase{Dusk,Night,Day}
impl Phase{
    pub const ALL:[Phase;3]=[Phase::Dusk,Phase::Night,Phase::Day];
    pub fn hour(self)->f32{match self{Self::Dusk=>19.3,Self::Night=>25.,Self::Day=>13.}}
    pub fn next(self)->Self{match self{Self::Dusk=>Self::Night,Self::Night=>Self::Day,Self::Day=>Self::Dusk}}
    pub fn name(self)->&'static str{match self{Self::Dusk=>tr!(Dusk),Self::Night=>tr!(Night),Self::Day=>tr!(Day)}}
}
type Key=(f32,[f32;2],V3,V3,V3,V3,V3,[f32;7]);
// hour, (elevation, azimuth), light, zenith, horizon, ambient, bounce,
// (lamp, lit, wet, fog, stars, exposure, neon)
const KEYS:[Key;11]=[
    (1.0,[0.46,-1.92],[0.24,0.34,0.60],[0.003,0.008,0.030],[0.020,0.040,0.098],[0.034,0.060,0.140],[0.020,0.022,0.034],[1.0,0.60,0.92,0.75,1.0,1.46,1.0]),
    (4.6,[0.30,-1.78],[0.12,0.17,0.31],[0.007,0.017,0.058],[0.048,0.066,0.145],[0.048,0.074,0.158],[0.022,0.023,0.032],[1.0,0.32,0.85,0.95,0.7,1.42,1.0]),
    (5.6,[0.06,-1.20],[0.0,0.0,0.0],[0.026,0.052,0.150],[0.330,0.200,0.190],[0.095,0.110,0.200],[0.035,0.031,0.036],[0.8,0.28,0.7,1.1,0.2,1.32,0.8]),
    (7.0,[0.26,-0.70],[3.10,1.60,0.72],[0.070,0.150,0.370],[0.740,0.510,0.390],[0.200,0.230,0.340],[0.080,0.064,0.054],[0.1,0.13,0.5,0.95,0.0,1.04,0.4]),
    (10.0,[0.70,-0.10],[4.40,3.75,2.95],[0.070,0.190,0.520],[0.400,0.590,0.830],[0.270,0.365,0.520],[0.165,0.145,0.120],[0.0,0.03,0.10,0.50,0.0,0.86,0.2]),
    (13.0,[0.71,0.40],[4.94,4.12,3.04],[0.043,0.173,0.605],[0.306,0.558,0.888],[0.205,0.319,0.525],[0.147,0.137,0.119],[0.0,0.04,0.20,0.24,0.0,0.83,0.33]),
    (17.0,[0.46,-0.16],[4.10,2.75,1.50],[0.066,0.155,0.430],[0.640,0.530,0.470],[0.230,0.285,0.420],[0.135,0.108,0.086],[0.05,0.09,0.15,0.70,0.0,0.92,0.35]),
    (19.3,[0.235,-0.80],[3.30,1.28,0.42],[0.014,0.030,0.125],[0.190,0.098,0.160],[0.060,0.081,0.208],[0.040,0.032,0.042],[0.95,0.52,0.70,0.80,0.15,1.30,1.0]),
    (20.6,[0.05,-1.05],[0.0,0.0,0.0],[0.009,0.021,0.088],[0.105,0.078,0.150],[0.054,0.078,0.190],[0.027,0.026,0.037],[1.0,0.60,0.8,0.85,0.5,1.38,1.0]),
    (21.4,[0.28,-1.60],[0.0,0.0,0.0],[0.006,0.015,0.060],[0.052,0.060,0.135],[0.046,0.072,0.165],[0.023,0.024,0.035],[1.0,0.66,0.88,0.80,0.8,1.43,1.0]),
    (25.0,[0.46,-1.92],[0.24,0.34,0.60],[0.003,0.008,0.030],[0.020,0.040,0.098],[0.034,0.060,0.140],[0.020,0.022,0.034],[1.0,0.60,0.92,0.75,1.0,1.46,1.0]),
];
pub fn at(hour:f32)->Mood{
    let h=(hour-1.).rem_euclid(24.)+1.;
    let i=KEYS.windows(2).position(|w|h<=w[1].0).unwrap_or(KEYS.len()-2);
    let(a,b)=(&KEYS[i],&KEYS[i+1]);
    let t=((h-a.0)/(b.0-a.0)).clamp(0.,1.);let t=t*t*(3.-2.*t);
    let f=|x:f32,y:f32|x+(y-x)*t;
    let v=|x:V3,y:V3|[f(x[0],y[0]),f(x[1],y[1]),f(x[2],y[2])];
    let p:[f32;7]=std::array::from_fn(|k|f(a.7[k],b.7[k]));
    Mood{elev:f(a.1[0],b.1[0]),azim:f(a.1[1],b.1[1]),sun:v(a.2,b.2),zenith:v(a.3,b.3),horizon:v(a.4,b.4),
        sky:v(a.5,b.5),bounce:v(a.6,b.6),lamp:p[0],lit:p[1],wet:p[2],fog:p[3],stars:p[4],expo:p[5],neon:p[6]}
}
impl Mood{
    /// Unit vector from the city towards the light.
    pub fn light(&self)->V3{
        let(s,c)=self.elev.sin_cos();let(y,x)=self.azim.sin_cos();[x*c,y*c,s]
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn clock_is_continuous(){
        let mut last=at(0.);let mut h=0.;
        while h<49.{
            h+=0.02;let m=at(h);
            let jump=(0..3).map(|k|(m.sun[k]-last.sun[k]).abs()+(m.horizon[k]-last.horizon[k]).abs()).fold(0.,f32::max);
            assert!(jump<0.16,"palette jumps by {jump} at {h}");
            // The light may only change direction abruptly while it is switched off.
            let turn=(0..3).map(|k|(m.light()[k]-last.light()[k]).abs()).fold(0.,f32::max);
            assert!(turn<0.05,"light turns by {turn} at {h}");
            assert!(m.light()[2]>0.03&&m.expo>0.5&&m.lit<=1.);
            last=m;
        }
    }
    #[test]fn phases_cycle(){
        let mut p=Phase::Dusk;for _ in 0..3{p=p.next()}assert_eq!(p,Phase::Dusk);
        assert!(at(Phase::Night.hour()).lit>at(Phase::Day.hour()).lit);
    }
}
