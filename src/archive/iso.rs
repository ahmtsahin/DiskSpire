//! ISO 9660 and Joliet directory records. Do not mount the image or seek into
//! regular-file extents. A directory can be reached only once.
use super::*;
use std::collections::HashSet;
const SECTOR:u64=2048;
#[derive(Clone,Copy)]
struct Extent{offset:u64,size:u64}
fn extent(record:&[u8],len:u64)->Result<Extent,String>{
    let offset=(le32(record,2) as u64+record[1] as u64)*SECTOR;
    let size=le32(record,10) as u64;
    if size>0 && offset+size>len{return Err(invalid())}
    Ok(Extent{offset,size})
}

pub(super) fn list(r:&mut (impl Read+Seek),len:u64,c:&mut Catalog<'_>)->Result<(),String>{
    let mut buffer=[0;SECTOR as usize];
    let mut root=None;
    let mut joliet=false;
    for block in 16..=79{
        read_at(r,block*SECTOR,&mut buffer)?;
        if &buffer[1..6]!=b"CD001" || buffer[6]!=1{return Err(invalid())}
        match buffer[0]{
            255=>break,
            1 if !joliet=>{},
            2 if matches!(&buffer[88..91],b"%/@"|b"%/C"|b"%/E")=>joliet=true,
            _=>continue,
        }
        if le16(&buffer,128)!=SECTOR as u16 || buffer[156]<34{return Err(invalid())}
        root=Some(extent(&buffer[156..190],len)?);
    }
    let mut pending=VecDeque::from([(String::new(),root.ok_or_else(invalid)?)]);
    let mut seen=HashSet::new();
    let mut remaining=MAX_NAMES as u64;
    while let Some((prefix,dir))=pending.pop_front(){
        if dir.size==0||!seen.insert(dir.offset){c.skip();continue}
        remaining=remaining.checked_sub(dir.size).ok_or_else(too_large)?;
        let mut segment:Option<(String,u64)>=None;
        for i in 0..dir.size.div_ceil(SECTOR){
            c.check()?;
            let n=(dir.size-i*SECTOR).min(SECTOR) as usize;
            read_at(r,dir.offset+i*SECTOR,&mut buffer[..n])?;
            let mut rows=&buffer[..n];
            while !rows.is_empty() && rows[0]!=0{
                let size=rows[0] as usize;
                if size<34||size>rows.len(){return Err(invalid())}
                let record=&rows[..size];
                rows=&rows[size..];
                let raw=record.get(33..33+record[32] as usize).ok_or_else(invalid)?;
                if raw==[0]||raw==[1]{continue}
                let decoded=if joliet{
                    if raw.len()%2!=0{return Err(invalid())}
                    let words=raw.chunks_exact(2).map(|p|u16::from_be_bytes([p[0],p[1]])).collect::<Vec<_>>();
                    String::from_utf16(&words).map_err(|_|invalid())?
                }else{String::from_utf8_lossy(raw).into_owned()};
                let leaf=decoded.strip_suffix(";1").unwrap_or(&decoded).trim_end_matches('.');
                if leaf.is_empty() || leaf.contains(['/', '\\', ':']) || leaf.chars().any(char::is_control){
                    c.skip();continue
                }
                let path=format!("{prefix}{leaf}");
                if path.len()>MAX_PATH || path.split('/').count()>MAX_DEPTH{return Err(too_large())}
                let data=extent(record,len)?;
                let folder=record[25]&2!=0;
                let mut bytes=data.size;
                if let Some((previous,initial))=segment.take(){
                    if folder||previous!=path{return Err(invalid())}
                    bytes=initial.checked_add(bytes).ok_or_else(too_large)?;
                }
                if record[25]&128!=0{
                    if folder{return Err(invalid())}
                    segment=Some((path,bytes));
                    continue
                }
                let skipped=c.skipped;
                c.entry(&path,folder,bytes)?;
                if folder && skipped==c.skipped{
                    pending.push_back((format!("{path}/"),data));
                }
            }
        }
        if segment.is_some(){return Err(invalid())}
    }
    Ok(())
}
