// Optional native Explorer resource, built with the Windows SDK.
use std::{collections::BTreeMap,env,fs,path::PathBuf,process::Command};
// Locale files are plain UTF-8. Missing messages, duplicate keys and placeholder
// mismatches are build errors. Nothing has to be loaded from disk at runtime.
fn catalog(path:&str) -> BTreeMap<String,String> {
    let body=fs::read_to_string(path).unwrap_or_else(|e|panic!("{path}: {e}"));
    let mut table=BTreeMap::new();
    for row in body.lines().filter(|l|!l.trim().is_empty()&&!l.starts_with('#')){
        let (k,v)=row.split_once('=').expect("expected key=value");
        assert!(!v.trim().is_empty()&&table.insert(k.to_owned(),v.to_owned()).is_none(),"{path}: {k}");
    }
    table
}

fn placeholders(text:&str) -> Vec<usize> {
    let mut tokens=Vec::new();
    let mut tail=text;
    while let Some((head,rest))=tail.split_once('{') {
        assert!(!head.contains('}'),"invalid placeholder in {text}");
        let (n,next)=rest.split_once('}').expect("unclosed placeholder");
        tokens.push(n.parse().expect("expected numeric placeholder"));
        tail=next;
    }
    assert!(!tail.contains('}'),"invalid placeholder in {text}");
    tokens.sort_unstable();
    tokens
}

fn languages() {
    use std::fmt::Write;
    println!("cargo:rerun-if-changed=locales");
    let langs=["tr","en","de","fr","es","it","pt","nl","pl","ru","ja","zh","ko"];
    let target=env::var("CARGO_CFG_TARGET_OS").expect("Cargo target OS");
    let mut catalogs=vec![];
    let mut overlay_keys=None;
    for lang in langs {
        let mut table=catalog(&format!("locales/{lang}.txt"));
        // Keep base Windows strings untouched. Unix overrides use an ordinary
        // key for shared text, or linux.Key / macos.Key for native differences.
        if matches!(target.as_str(),"linux"|"macos") {
            let path=format!("locales/unix/{lang}.txt");
            let overlay=catalog(&path);
            let keys=overlay.keys().cloned().collect::<Vec<_>>();
            assert_eq!(overlay_keys.get_or_insert_with(||keys.clone()),&keys,"mismatched keys for {path}");
            for (key,value) in overlay {
                let (os,k)=key.split_once('.').unwrap_or(("",key.as_str()));
                assert!(matches!(os,""|"linux"|"macos"),"{path}: unsupported target {os}");
                let original=table.get_mut(k).unwrap_or_else(||panic!("{path}: unknown key {k}"));
                assert_eq!(placeholders(original),placeholders(&value),"{path}: {key}");
                if os.is_empty() || os==target { *original=value; }
            }
        }
        catalogs.push(table);
    }
    for (i,c) in catalogs.iter().enumerate(){assert!(catalogs[0].keys().eq(c.keys()),"mismatched keys for {}",langs[i]);}
    // Validate all locales above, then omit labels used only in the Windows drive picker.
    if target!="windows"{
        for catalog in &mut catalogs{
            for key in ["NtfsMftHelp","NtfsPick","NtfsHelp","ScanSettingFailed"] {
                catalog.remove(key);
            }
        }
    }
    let mut rs=String::new();
    writeln!(rs,"pub const CODES:[&str;{}]={langs:?};",langs.len()).unwrap();
    rs.push_str("#[repr(usize)] #[derive(Copy,Clone)] pub enum Key{\n");
    for k in catalogs[0].keys(){writeln!(rs,"    {k},").unwrap();}
    rs.push_str("}\npub static TEXTS:&[[&str;CODES.len()]]=&[\n");
    for k in catalogs[0].keys(){
        let mut row=vec![];
        for (i,c) in catalogs.iter().enumerate(){
            let v=&c[k];
            assert_eq!(placeholders(v),placeholders(&catalogs[0][k]),"{} {k}",langs[i]);
            row.push(v);
        }
        writeln!(rs,"    {row:?},").unwrap();
    }
    rs.push_str("];\n");
    fs::write(PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("strings.rs"),rs).unwrap();
}
fn main(){
    languages();
    println!("cargo:rerun-if-changed=build.rs");
    if env::var("CARGO_CFG_TARGET_OS").as_deref()!=Ok("windows"){ return }
    let sdk=PathBuf::from(env::var_os("ProgramFiles(x86)").unwrap_or_default()).join("Windows Kits/10/bin");
    let Ok(items)=fs::read_dir(sdk)else{return};
    let Some(rc)=items.flatten().map(|i|i.path().join("x64/rc.exe")).filter(|p|p.is_file()).max() else{return};
    let out=PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let mut icon=vec![0u8,0,1,0,1,0,32,32,0,0,1,0,32,0];
    for v in [4264u32,22,40,32,64,0x200001,0,4096,0,0,0,0]{icon.extend(v.to_le_bytes());}
    for y in (0i32..32).rev(){for x in 0i32..32{
        let u=(x-16).abs();
        let outer=(y-16).abs()*2+u<=26 && u<=11;
        let edge=outer&&(u>=10||(y-16).abs()*2+u>=22||((y-16)*2+u).abs()<3||(u<=1&&y>=16));
        let c:u32=if edge{0x60fad2}else if outer&&y<16{0x187687}else if outer&&x<16{0x18435d}else {0x091b32};
        let pixel=if (x-16).pow(2)+(y-16).pow(2)>245{0}else{c|0xff000000};
        icon.extend(pixel.to_le_bytes());
    }}
    icon.resize(4286,0);
    fs::write(out.join("city.ico"),icon).unwrap();
    let version=env!("CARGO_PKG_VERSION");
    let digits=version.replace('.',",");
    let rc_file=format!(r#"1 ICON "city.ico"
1 VERSIONINFO
FILEVERSION {digits},0
PRODUCTVERSION {digits},0
FILEOS 0x40004
FILETYPE 1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "FileDescription", "DiskSpire - 3D disk space explorer\0"
      VALUE "ProductName", "DiskSpire\0"
      VALUE "OriginalFilename", "DiskSpire.exe\0"
      VALUE "InternalName", "DiskSpire\0"
      VALUE "FileVersion", "{version}\0"
      VALUE "ProductVersion", "{version}\0"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x0409, 1200
  END
END
"#);
    fs::write(out.join("city.rc"),rc_file).unwrap();
    if Command::new(rc).args(["/nologo","/fo","city.res","city.rc"]).current_dir(&out).status().is_ok_and(|s|s.success()){
        println!("cargo:rustc-link-arg={}",out.join("city.res").display());
    }
}
