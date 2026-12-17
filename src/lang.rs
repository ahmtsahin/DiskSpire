//! System display language by default. Per-thread selection keeps an export
//! consistent if the user switches the UI language while encoding.
use std::{cell::Cell,sync::OnceLock};
#[cfg(windows)]
use windows_sys::Win32::Globalization::{GetUserDefaultUILanguage,LCIDToLocaleName};

include!(concat!(env!("OUT_DIR"),"/strings.rs"));
pub const AUTO:usize=usize::MAX;
pub const NAMES:[&str;CODES.len()]=["Türkçe","English","Deutsch","Français","Español","Italiano","Português","Nederlands","Polski","Русский","日本語","简体中文","한국어"];
const EN:usize=1;
thread_local!{static CHOICE:Cell<usize>=const{Cell::new(AUTO)};}
pub fn language(tag:&str)->Option<usize>{
    if tag.eq_ignore_ascii_case("auto"){return Some(AUTO)}
    let code=tag.trim().split(['-','_']).next().unwrap_or("");
    CODES.iter().position(|v|code.eq_ignore_ascii_case(v))
}
#[cfg(unix)]
pub fn system_locale()->String{crate::platform::locale()}
#[cfg(windows)]
pub fn system_locale()->String{
    let mut buffer=[0u16;85];
    let len=unsafe{LCIDToLocaleName(GetUserDefaultUILanguage() as u32,buffer.as_mut_ptr(),buffer.len() as i32,0)};
    if len>1{String::from_utf16_lossy(&buffer[..len as usize-1])}else{"en".into()}
}
pub fn system()->usize{
    static SYSTEM:OnceLock<usize>=OnceLock::new();
    *SYSTEM.get_or_init(||language(&system_locale()).filter(|&n|n<CODES.len()).unwrap_or(EN))
}
pub fn selected()->usize{CHOICE.with(Cell::get)}
pub fn current()->usize{let v=selected();if v<CODES.len(){v}else{system()}}
pub fn set(n:usize){CHOICE.with(|c|c.set(if n<CODES.len(){n}else{AUTO}))}
pub fn text(key:Key)->&'static str{TEXTS[key as usize][current()]}
pub fn message(template:&str,args:&[String])->String{
    let mut out=String::with_capacity(template.len()+24);
    let mut rest=template;
    while let Some((head,tail))=rest.split_once('{'){
        out.push_str(head);
        let (index,remaining)=tail.split_once('}').expect("message format");
        out.push_str(&args[index.parse::<usize>().expect("placeholder index")]);
        rest=remaining;
    }
    out.push_str(rest);
    out
}
macro_rules! tr{
    ($key:ident)=>{$crate::lang::text($crate::lang::Key::$key)};
}
macro_rules! msg{
    ($key:ident,$($x:expr),+ $(,)?)=>{$crate::lang::message(tr!($key),&[$(($x).to_string()),+])};
}
pub fn decimal(s:&str)->String{
    match CODES[current()]{"en"|"ja"|"ko"|"zh"=>s.to_string(),_=>s.replace('.',",")}
}
pub fn separator()->char{
    match CODES[current()]{"en"|"ja"|"ko"|"zh"=>',',"fr"|"ru"|"pl"=>' ',_=>'.'}
}
pub fn percent(s:impl AsRef<str>)->String{
    let s=decimal(s.as_ref());
    match CODES[current()]{"tr"=>format!("%{s}"),"fr"|"de"|"ru"=>format!("{s} %"),_=>format!("{s}%")}
}
pub fn date(day:u16,month:u16,hour:u16,min:u16)->String{
    let d=match CODES[current()]{
        "en"|"ja"|"zh"|"ko"=>format!("{month:02}/{day:02}"),
        "fr"|"it"|"es"|"pt"=>format!("{day:02}/{month:02}"),
        "nl"=>format!("{day:02}-{month:02}"),
        _=>format!("{day:02}.{month:02}")
    };
    format!("{d}  {hour:02}:{min:02}")
}
/// Some words are stored as units, as in "12 files". Use one as a row title.
pub fn heading(s:&str)->String{
    let mut rest=s.chars();
    rest.next().map_or_else(String::new,|c|c.to_uppercase().chain(rest).collect())
}
pub fn ago(n:u64)->String{
    match n{0=>tr!(Today).into(),1=>tr!(Yesterday).into(),_=>msg!(Ago,n)}
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn locale_variants(){
        for tag in ["tr-TR","de-AT","es-MX","fr-CA","pt-BR","zh-Hans","it-IT","ja-JP","ko-KR","ru-RU","pl-PL","en-GB","nl_NL"]{
            let i=language(tag).unwrap();assert_eq!(CODES[i],&tag[..2]);
        }
        assert_eq!(language("AUTO"),Some(AUTO));assert_eq!(language("xx-YY"),None);
    }
    #[test]fn localized_digits(){
        let old=selected();
        set(0);assert_eq!(decimal("3.5"),"3,5");assert_eq!(percent("80"),"%80");
        set(1);assert_eq!(decimal("3.5"),"3.5");assert_eq!(percent("80"),"80%");
        assert_eq!(message("{1} {0}",&["F".into(),"{0}".into()]),"{0} F");
        set(old);
    }
    #[test]fn a_unit_becomes_a_row_title_without_other_changes(){
        for (unit,title) in [("files","Files"),("Dateien","Dateien"),("файлов","Файлов"),("ファイル","ファイル"),("","")]{
            assert_eq!(heading(unit),title);
        }
    }
    #[test]fn counts_read_well_for_one_item(){
        // Every message with a bare number has to work for 1 as well as for 2.
        let old=selected();
        set(language("en").unwrap());
        for text in [msg!(PhotoPairs,1),msg!(CopyGroup,1),msg!(VaultClearCount,1,"1 GB"),msg!(Units,1)]{
            assert!(text.contains(" · 1"),"{text}");
        }
        set(old);
    }
}
