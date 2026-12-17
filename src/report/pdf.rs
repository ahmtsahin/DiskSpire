//! Self-contained A4 pages. Use the same installed glyphs as the app and
//! flatten them into the page to avoid shipping or embedding proprietary fonts.
use super::*;
use crate::{camera::Camera,city::{Map,World,LIMIT},draw::{self,Art},gpu::Gpu,mood,scan::size};
use image::{Rgb,RgbImage,codecs::jpeg::JpegEncoder};

const W:u32=1240;
const H:u32=1754;
const NAVY:u32=0x0b1c31;
const SLATE:u32=0x49607a;
const GREEN:u32=0x007660;
const MINT:u32=0x56efc3;
const PALE:u32=0xeaf1f6;
const WHITE:u32=0xffffff;
fn color(c:u32)->Rgb<u8>{Rgb([(c>>16)as u8,(c>>8)as u8,c as u8])}
struct Page(RgbImage);
impl Page{
    fn rect(&mut self,x:u32,y:u32,w:u32,h:u32,c:u32){
        let rgb=color(c);
        for row in y..(y+h).min(H){for col in x..(x+w).min(W){self.0.put_pixel(col,row,rgb);}}
    }
    fn text(&mut self,x:u32,baseline:u32,px:u32,c:u32,s:&str,width:u32){
        let mut left=x as f32;
        let rgb=color(c);
        let mut chars=s.chars().peekable();
        while let Some(ch)=chars.next(){
            let (f,mut ch)=draw::resolve(ch);
            let stop=left+f.metrics(ch,px as f32).advance_width+if chars.peek().is_some(){px as f32}else{0.}>(x+width)as f32;
            if stop{ch='…'}
            let (m,alpha)=f.rasterize(ch,px as f32);
            let xx=left.round()as i32+m.xmin;
            let yy=baseline as i32-m.height as i32-m.ymin;
            for (i,&k) in alpha.iter().enumerate().filter(|(_,k)|**k!=0){
                let x=(xx+(i%m.width)as i32)as u32;
                let y=(yy+(i/m.width)as i32)as u32;
                if x>=W||y>=H{continue}
                let p=self.0.get_pixel_mut(x,y);
                for (old,new) in p.0.iter_mut().zip(rgb.0){
                    *old=((*old as u32*(255-k as u32)+new as u32*k as u32)/255)as u8;
                }
            }
            left+=m.advance_width;
            if stop{break}
        }
    }
    fn new(data:&Data<'_>,title:&str,no:usize)->Self{
        let mut p=Page(RgbImage::from_pixel(W,H,color(WHITE)));
        p.rect(0,0,W,161,NAVY);
        p.rect(61,44,7,76,MINT);
        p.text(92,75,31,MINT,"DiskSpire",200);
        p.text(92,122,36,WHITE,title,745);
        p.text(879,72,23,WHITE,&history::full_stamp(data.at),334);
        if data.job.tree.sample{p.text(879,120,23,MINT,tr!(Data),320);}
        p.rect(60,1660,1120,2,PALE);
        p.text(60,1707,22,SLATE,if data.job.names{tr!(ReportNames)}else{tr!(ReportPrivacy)},975);
        p.text(1104,1707,26,GREEN,&format!("{no:02}"),88);
        p
    }
    fn jpeg(self)->io::Result<Vec<u8>>{
        let mut bytes=vec![];
        JpegEncoder::new_with_quality(&mut bytes,92).encode_image(&self.0).map_err(io::Error::other)?;
        Ok(bytes)
    }
    fn line(&mut self,a:(u32,u32),b:(u32,u32)){
        let steps=a.0.abs_diff(b.0).max(a.1.abs_diff(b.1)).max(1);
        for i in 0..=steps{
            let at=|x,y|(x*(steps-i)+y*i)/steps;
            self.rect(at(a.0,b.0),at(a.1,b.1),5,5,GREEN);
        }
    }
}

fn skyline(source:&Tree)->io::Result<RgbImage>{
    let (w,h)=(1600,900);
    let mut gpu=pollster::block_on(Gpu::new(Default::default(),w,h,false,0)).map_err(io::Error::other)?;
    let mut world=World::default();
    let mut ids=source.top(0);source.sort(&mut ids);ids.truncate(LIMIT);
    let mut nodes=vec![source.at(0).clone()];
    nodes[0].name.clear();nodes[0].start=1;nodes[0].end=1+ids.len() as u32;
    for id in ids{
        let mut node=source.at(id).clone();
        node.name.clear();node.start=0;node.end=0;node.parent=0;
        nodes.push(node);
    }
    let tree=Tree{nodes,sample:true,..Tree::default()};
    let items=tree.top(0);
    let dims=Art::fit(w,h);
    world.pixel_scale=dims.2;
    let cam=Camera{cx:dims.0/2.,cy:dims.1*0.66,..Camera::default()};
    world.draw(Map{tree:&tree,items:&items,selection:0,hover:None,baseline:items.first().map_or(0,|&i|tree.at(i).bytes),
        removed:&[],revived:&[],since:0.,preview:None,time:9.,cam,view:(dims.0,dims.1),rise:9.,
        mood:mood::at(19.3),low:0.,shift:0.3});
    gpu.art.begin(dims);
    if !gpu.render(&mut world).map_err(io::Error::other)?{return Err(io::Error::other(tr!(NoFrame)))}
    let mut rgb=Vec::with_capacity((w*h*3) as usize);
    gpu.capture(|buf|for p in buf.chunks_exact(4){rgb.extend_from_slice(&[p[2],p[1],p[0]]);});
    let raw=RgbImage::from_raw(w,h,rgb).ok_or_else(||io::Error::other(tr!(NoFrame)))?;
    Ok(image::imageops::resize(&raw,1120,630,image::imageops::FilterType::Triangle))
}
fn cover(data:&Data<'_>)->io::Result<Page>{
    let mut p=Page::new(data,tr!(SpaceClusters),1);
    let j=data.job;
    let t=&j.tree;
    let label=if j.names{t.root.to_string_lossy().to_string()}else{
        format!("{}   ·   {}",tr!(SpaceFolder),msg!(Units,t.at(0).children().len()))
    };
    p.text(60,222,28,NAVY,&label,1108);
    let city=skyline(t)?;
    image::imageops::replace(&mut p.0,&city,60,255);
    let zero=||tr!(NoReading).to_owned();
    for(i,(key,value)) in [
        (tr!(LiveTotal),size(t.at(0).bytes)),(&crate::lang::heading(tr!(Files)),crate::ui::num(t.at(0).files.into())),
        (tr!(ForecastSpace),if j.cap.0>0{size(j.cap.1)}else{zero()})].into_iter().enumerate(){
        let x=60+i as u32*380;
        p.rect(x,917,360,127,PALE);p.text(x+20,962,24,SLATE,key,320);p.text(x+20,1022,40,GREEN,&value,320);
    }
    p.text(60,1117,30,NAVY,tr!(History30),1080);
    p.rect(60,1151,1120,195,PALE);
    if j.series.len()>1{
        let hi=*j.series.iter().max().unwrap();let lo=*j.series.iter().min().unwrap();
        let mut prev=None;
        for (i,&val) in j.series.iter().enumerate(){
            let pos=(88+(i*1050/(j.series.len()-1))as u32,1310-((val-lo) as f64*130./(hi-lo).max(1)as f64)as u32);
            if let Some(a)=prev{p.line(a,pos);}
            prev=Some(pos);
        }
        let stamp=|i:usize|j.snaps.get(i).map_or_else(String::new,|s|history::full_stamp(s.time));
        p.text(60,1389,22,SLATE,&format!("{}   {}",size(j.series[0]),stamp(0)),531);
        let last=j.series.len()-1;
        p.text(730,1389,22,GREEN,&format!("{}   {}",size(j.series[last]),stamp(last)),448);
    }else{p.text(96,1263,26,SLATE,tr!(NextScan),1050);}
    p.text(60,1460,30,NAVY,tr!(ForecastTitle),1090);
    for(i,days) in crate::forecast::HORIZONS.into_iter().enumerate(){
        let x=60+i as u32*380;
        p.text(x,1510,22,SLATE,&msg!(ForecastHorizon,days),360);
        p.text(x,1559,28,GREEN,&data.forecast.projected[i].map_or_else(zero,size),354);
    }
    p.text(60,1622,21,SLATE,&format!("{}    ·    {}",tr!(ForecastAssume),msg!(SpaceSkipped,t.at(0).skipped)),1095);
    if let Some(note)=crate::ui::drive_note(t){p.text(60,1652,21,SLATE,&note,1095);}
    Ok(p)
}
fn listing(data:&Data<'_>,title:&str,items:&[Id],pages:&mut Vec<Vec<u8>>)->io::Result<()>{
    for (chunk,rows) in items.chunks(25).take(4).enumerate(){
        if data.job.cancelled(){return Err(io::ErrorKind::Interrupted.into())}
        let mut p=Page::new(data,title,pages.len()+1);
        p.text(65,226,23,SLATE,&format!("{}  /  {}",chunk*25+rows.len(),items.len()),254);
        if items.len()>100{p.text(380,226,23,SLATE,&msg!(ReportLimit,100),780);}
        for (i,&id) in rows.iter().enumerate(){
            let y=249+i as u32*55;
            let n=data.job.tree.at(id);
            if i%2==0{p.rect(60,y,1120,52,PALE);}
            p.text(78,y+35,22,SLATE,&format!("{:02}",chunk*25+i+1),65);
            p.text(151,y+35,23,NAVY,&data.label(id),811);
            p.text(993,y+35,24,GREEN,&size(n.bytes),178);
        }
        pages.push(p.jpeg()?);
    }
    Ok(())
}
fn copies(data:&Data<'_>,pages:&mut Vec<Vec<u8>>)->io::Result<()>{
    let Some(report)=&data.duplicates else{return Ok(())};
    let mut pairs=report.groups.iter().flat_map(|g|g.ids.iter().skip(1).map(|&id|(g.ids[0],id,g.bytes))).take(101).collect::<Vec<_>>();
    let limited=pairs.len()>100;pairs.truncate(100);
    let mut title=format!("{}   ·   {}",tr!(Copies),msg!(CopyGroup,report.groups.len()));
    if limited{title.push_str(&format!("   ·   {}",msg!(ReportLimit,100)));}
    for index in 0..pairs.len().div_ceil(12).max(1){
        if data.job.cancelled(){return Err(io::ErrorKind::Interrupted.into())}
        let mut p=Page::new(data,&title,pages.len()+1);
        p.text(63,223,23,SLATE,&msg!(SpaceSkipped,report.skipped),1090);
        if pairs.is_empty(){p.text(63,347,31,NAVY,tr!(NoCopies),1100);}
        for (i,&(first,other,b)) in pairs.iter().skip(index*12).take(12).enumerate(){
            let y=252+i as u32*114;
            p.rect(60,y,1120,108,PALE);
            p.text(81,y+42,23,NAVY,&data.label(first),872);
            p.text(81,y+84,23,SLATE,&data.label(other),872);
            p.text(981,y+65,24,GREEN,&size(b),190);
        }
        pages.push(p.jpeg()?);
    }
    Ok(())
}

pub(super) fn write(data:&Data<'_>,out:&mut impl Write)->io::Result<()>{
    let mut pages=vec![cover(data)?.jpeg()?];
    listing(data,tr!(ReportTop),&data.files,&mut pages)?;
    listing(data,tr!(Caches),&data.caches,&mut pages)?;
    copies(data,&mut pages)?;
    let mut pdf=b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let mut offsets=Vec::new();
    let count=pages.len();
    let mut object=|bytes:&[u8]|->io::Result<()>{
        offsets.push(pdf.len());
        writeln!(pdf,"{} 0 obj",offsets.len())?;
        pdf.extend_from_slice(bytes);
        pdf.extend_from_slice(b"\nendobj\n");Ok(())
    };
    object(b"<< /Type /Catalog /Pages 2 0 R >>")?;
    let kids=(0..count).map(|i|format!("{} 0 R ",3+i*3)).collect::<String>();
    object(format!("<< /Type /Pages /Count {count} /Kids [{kids}] >>").as_bytes())?;
    for (i,image) in pages.into_iter().enumerate(){
        let id=3+i*3;
        object(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /XObject << /Im {} 0 R >> >> /Contents {} 0 R >>",id+1,id+2).as_bytes())?;
        let mut stream=format!("<< /Type /XObject /Subtype /Image /Width {W} /Height {H} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>\nstream\n",image.len()).into_bytes();
        stream.extend(image);stream.extend(b"\nendstream");object(&stream)?;
        let draw="q 595 0 0 842 0 0 cm /Im Do Q";
        object(format!("<< /Length {} >>\nstream\n{draw}\nendstream",draw.len()).as_bytes())?;
    }
    let xref=pdf.len();let size=offsets.len()+1;
    writeln!(pdf,"xref\n0 {size}\n0000000000 65535 f ")?;
    for offset in offsets{writeln!(pdf,"{offset:010} 00000 n ")?;}
    writeln!(pdf,"trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF")?;
    out.write_all(&pdf)
}
