//! TAR uses interleaved headers and payloads. Seek over plain file data.
//! For .tgz, stream through a fixed scratch buffer with a hard output budget.
use super::*;

pub(super) const MAX_STREAM:u64=2*1024*1024*1024;
const MAX_EXTRA:u64=64*1024;

pub(super) fn plain(r:&mut (impl Read+Seek),len:u64,c:&mut Catalog<'_>)->Result<(),String>{
    list(r,c,|r,n|{
        let dest=r.stream_position().ok().and_then(|v|v.checked_add(n)).ok_or_else(invalid)?;
        if dest>len{return Err(invalid())}
        r.seek(SeekFrom::Start(dest)).map_err(|_|invalid())?;
        Ok(())
    })
}

pub(super) fn gzip(r:&mut impl Read,c:&mut Catalog<'_>)->Result<(),String>{
    let mut stream=flate2::read::MultiGzDecoder::new(BufReader::new(r)).take(MAX_STREAM);
    let mut scratch=[0;64*1024];
    let cancel=&c.progress.cancel;
    list(&mut stream,c,|r,mut n|{
        if n>r.limit(){return Err(too_large())}
        while n>0{
            if cancel.load(Relaxed){return Err(tr!(ScanStopped).into())}
            let block=n.min(scratch.len() as u64) as usize;
            r.read_exact(&mut scratch[..block]).map_err(|_|invalid())?;
            n-=block as u64;
        }
        Ok(())
    })
}

fn number(field:&[u8])->Result<u64,String>{
    if field[0]==0x80{
        return field[1..].iter().try_fold(0u64,|acc,&v|acc.checked_mul(256)?.checked_add(v as u64))
            .ok_or_else(invalid)
    }
    let s=std::str::from_utf8(field).map_err(|_|invalid())?.trim_matches(['\0',' ']);
    u64::from_str_radix(s,8).map_err(|_|invalid())
}

fn name(field:&[u8])->Option<&str>{
    std::str::from_utf8(field.split(|&v|v==0).next()?).ok()
}

#[derive(Default)]
struct Override{path:Option<String>,size:Option<u64>}
impl Override{
    fn pax(&mut self,mut data:&[u8])->Result<(),String>{
        while !data.is_empty(){
            let sep=data.iter().position(|&b|b==b' ').ok_or_else(invalid)?;
            let n=std::str::from_utf8(&data[..sep]).ok().and_then(|s|s.parse::<usize>().ok()).ok_or_else(invalid)?;
            if n<=sep+2 || n>data.len() || data[n-1]!=b'\n'{return Err(invalid())}
            let row=&data[sep+1..n-1];
            if let Some(value)=row.strip_prefix(b"path="){
                self.path=Some(std::str::from_utf8(value).map_err(|_|invalid())?.to_owned());
            }else if let Some(value)=row.strip_prefix(b"size="){
                self.size=Some(std::str::from_utf8(value).ok().and_then(|s|s.parse().ok()).ok_or_else(invalid)?);
            }else if row.starts_with(b"GNU.sparse."){return Err(invalid())}
            data=&data[n..];
        }
        Ok(())
    }
}

fn list<R:Read>(r:&mut R,c:&mut Catalog<'_>,mut skip:impl FnMut(&mut R,u64)->Result<(),String>)->Result<(),String>{
    let mut extra=Override::default();
    for _ in 0..MAX_ENTRIES*2{
        c.check()?;
        let mut h=[0;512];
        r.read_exact(&mut h).map_err(|_|invalid())?;
        if h.iter().all(|&b|b==0){return Ok(())}
        let expected=number(&h[148..156])?;
        h[148..156].fill(b' ');
        if h.iter().map(|&v|v as u64).sum::<u64>()!=expected{return Err(invalid())}
        let raw_len=number(&h[124..136])?;
        let kind=h[156];
        if matches!(kind,b'x'|b'L'|b'g'|b'K'){
            if raw_len>MAX_EXTRA{return Err(too_large())}
            let mut buf=vec![0;raw_len as usize];
            r.read_exact(&mut buf).map_err(|_|invalid())?;
            skip(r,(512-raw_len%512)%512)?;
            match kind{
                b'x'=>extra.pax(&buf)?,
                b'L'=>extra.path=Some(name(&buf).ok_or_else(invalid)?.to_owned()),
                _=>{}
            }
            continue
        }
        let length=extra.size.take().unwrap_or(raw_len);
        skip(r,length.checked_add(511).ok_or_else(invalid)?/512*512)?;
        let path=extra.path.take().or_else(||{
            let leaf=name(&h[..100])?;
            if &h[257..263]==b"ustar\0" && h[345]!=0 {
                Some(format!("{}/{leaf}",name(&h[345..500])?))
            }else{Some(leaf.to_owned())}
        });
        if let Some(path)=path.filter(|_|matches!(kind,0|b'0'|b'5'|b'7')){
            c.entry(&path,kind==b'5'||path.ends_with('/'),length)?;
        }else{c.skip();}
    }
    Err(too_large())
}
