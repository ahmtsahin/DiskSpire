pub use crate::input::Options;
use crate::{app::{Action,App},draw::{Art,H},gpu::Gpu,shell,scan::size,
    input::{ClickTarget,ClipWriter,Drag,Governor,deadline,key,rate}};
use windows_sys::Win32::{
    Foundation::*,Graphics::{Dwm::DwmSetWindowAttribute,Gdi::ScreenToClient},
    UI::{WindowsAndMessaging::*,HiDpi::*,Input::KeyboardAndMouse::{GetKeyState,ReleaseCapture,SetCapture,VK_CONTROL,VK_MENU}},
    System::{LibraryLoader::GetModuleHandleW,Power::{GetSystemPowerStatus,SYSTEM_POWER_STATUS},
        ProcessStatus::{GetProcessMemoryInfo,PROCESS_MEMORY_COUNTERS},Threading::{GetCurrentProcess,GetProcessTimes}},
    Media::{timeBeginPeriod,timeEndPeriod}
};
use std::{ptr::{null,null_mut},mem::zeroed,sync::atomic::{AtomicPtr,AtomicU8,Ordering::Relaxed},time::Instant};
fn wide(s:&str)->Vec<u16>{s.encode_utf16().chain([0]).collect()}
pub fn error(s:&str){unsafe{MessageBoxW(null_mut(),wide(s).as_ptr(),wide("DiskSpire").as_ptr(),MB_OK|MB_ICONERROR);}}
/// Windows starts a window program without a terminal, so the command line
/// modes would print nothing when typed into one. Borrow the terminal of the
/// shell for every stream that the shell has not redirected. Returns whether
/// an error message can be read anywhere.
pub fn use_terminal(output:bool)->bool{unsafe{
    use windows_sys::Win32::{Storage::FileSystem::*,System::Console::*};
    const STREAMS:[u32;2]=[STD_OUTPUT_HANDLE,STD_ERROR_HANDLE];
    let valid=|h:HANDLE|!h.is_null()&&h!=INVALID_HANDLE_VALUE&&GetFileType(h)!=FILE_TYPE_UNKNOWN;
    // A terminal inherited from the parent works only once attached to it.
    let ready=|h:HANDLE|GetFileType(h)!=FILE_TYPE_CHAR||GetConsoleMode(h,&mut 0)!=0;
    let given=STREAMS.map(|id|Some(GetStdHandle(id)).filter(|&h|valid(h)));
    if given[0].map_or(!output,ready)&&given[1].is_some_and(ready){return true}
    if AttachConsole(ATTACH_PARENT_PROCESS)==0{return given[1].is_some_and(ready)}
    for (i,id) in STREAMS.into_iter().enumerate(){
        // Under cmd.exe, attaching replaces even a redirected file or pipe.
        SetStdHandle(id,match given[i]{
            Some(h)=>h,
            // Raw video frames are of no use in a terminal.
            None if i==0&&!output=>null_mut(),
            None=>CreateFileW(wide("CONOUT$").as_ptr(),GENERIC_READ|GENERIC_WRITE,
                FILE_SHARE_READ|FILE_SHARE_WRITE,null(),OPEN_EXISTING,0,null_mut()),
        });
    }
    // The shell has not waited and shows its prompt already. Start below it.
    if output&&given[0].is_none(){println!();}
    valid(GetStdHandle(STD_ERROR_HANDLE))
}}
pub fn confirm(owner:isize,items:&[shell::Item],bytes:u64)->bool{unsafe{
    let count=items.len();
    let mut names=items.iter().take(6).map(|p|p.path.to_string_lossy()).collect::<Vec<_>>().join("\n");
    if count>6{names.push('\n');names.push_str(&msg!(OtherItems,count-6));}
    let q=format!("{}\n{} · {}\n\n{}\n\n{}",tr!(Question),msg!(Units,count),size(bytes),names,tr!(Warning));
    MessageBoxW(owner as _,wide(&q).as_ptr(),wide(&format!("DiskSpire · {}",tr!(FinalConfirm))).as_ptr(),MB_YESNO|MB_DEFBUTTON2|MB_ICONWARNING)==IDYES
}}
/// Everything a frame needs. The message loop and the window procedure reach it through
/// one pointer and never hold a reference while Windows may call back.
struct Stage{app:App,gpu:Gpu,host:Host,last:Instant,frames:u32,fault:Option<String>,due:Instant,rate:u32,
    high_surrogate:Option<u16>}
static STAGE:AtomicPtr<Stage>=AtomicPtr::new(null_mut());
static CURSOR:AtomicU8=AtomicU8::new(0);
const RESIZE_TIMER:usize=7;

unsafe fn clipboard_text(h:HWND)->String{
    use windows_sys::Win32::System::{DataExchange::{OpenClipboard,GetClipboardData,CloseClipboard},
        Memory::{GlobalLock,GlobalSize,GlobalUnlock}};
    const CF_UNICODETEXT:u32=13;
    if OpenClipboard(h)==0{return String::new()}
    let handle=GetClipboardData(CF_UNICODETEXT);
    let mut text=String::new();
    if !handle.is_null(){
        let ptr=GlobalLock(handle).cast::<u16>();
        if !ptr.is_null(){
            // A clipboard owner may return an unterminated or very large value.
            let units=std::slice::from_raw_parts(ptr,(GlobalSize(handle)/2).min(1024));
            let end=units.iter().position(|&x|x==0).unwrap_or(units.len());
            text=String::from_utf16_lossy(&units[..end]);
            GlobalUnlock(handle);
        }
    }
    CloseClipboard();
    text
}

fn decode_unit(high:&mut Option<u16>,unit:u16)->Option<char>{
    if (0xd800..=0xdbff).contains(&unit){*high=Some(unit);return None}
    let first=high.take();
    if (0xdc00..=0xdfff).contains(&unit){
        char::decode_utf16([first?,unit]).next()?.ok()
    }else{char::from_u32(unit as u32)}
}

unsafe extern "system" fn proc(h:HWND,m:u32,w:WPARAM,l:LPARAM)->LRESULT{
    match m{
        WM_UNICHAR if w==UNICODE_NOCHAR as usize=>1,
        WM_CHAR|WM_UNICHAR=>{
            // DefWindowProc may send committed IME characters directly to
            // the window, bypassing our PeekMessage loop.
            let ptr=STAGE.load(Relaxed);
            if !ptr.is_null() && (*ptr).app.search_active(){
                let s=&mut *ptr;
                let ch=if m==WM_CHAR{decode_unit(&mut s.high_surrogate,w as u16)}
                    else{s.high_surrogate=None;char::from_u32(w as u32)};
                if let Some(ch)=ch.filter(|ch|!ch.is_control()){
                    s.app.search_text(ch.encode_utf8(&mut [0;4]));
                    s.due=Instant::now();
                }
                return 0
            }
            DefWindowProcW(h,m,w,l)
        }
        WM_CLOSE=>{PostQuitMessage(0);0}
        WM_ERASEBKGND=>1,
        WM_DESTROY=>{PostQuitMessage(0);0}
        WM_GETMINMAXINFO=>{(*(l as *mut MINMAXINFO)).ptMinTrackSize=POINT{x:940,y:580};0}
        WM_SETCURSOR if l as u32&0xffff==HTCLIENT=>{
            SetCursor(LoadCursorW(null_mut(),match CURSOR.load(Relaxed){1=>IDC_HAND,2=>IDC_SIZEALL,_=>IDC_ARROW}));1
        }
        // Windows runs its own loop while a window is moved or resized. Keep drawing.
        WM_ENTERSIZEMOVE=>{SetTimer(h,RESIZE_TIMER,15,None);0}
        WM_EXITSIZEMOVE=>{KillTimer(h,RESIZE_TIMER);0}
        WM_TIMER if w==RESIZE_TIMER=>{
            let s=STAGE.load(Relaxed);
            if !s.is_null() && Instant::now()>=(*s).due{frame(s);}
            0
        }
        _=>DefWindowProcW(h,m,w,l),
    }
}
const STYLE:u32=WS_OVERLAPPEDWINDOW;
struct Host{h:HWND,full:bool,place:WINDOWPLACEMENT}
impl Host{
    unsafe fn create()->Result<Self,String>{
        let cls=wide("DiskSpire.Native.v3");let inst=GetModuleHandleW(null());
        let mut wc:WNDCLASSW=zeroed();wc.style=CS_DBLCLKS;
        wc.lpfnWndProc=Some(proc);wc.hInstance=inst;wc.lpszClassName=cls.as_ptr();
        wc.hCursor=LoadCursorW(null_mut(),IDC_ARROW);wc.hIcon=LoadIconW(inst,1usize as _);
        RegisterClassW(&wc);
        let h=CreateWindowExW(0,cls.as_ptr(),wide("DiskSpire").as_ptr(),STYLE,0,0,1280,720,null_mut(),null_mut(),inst,null());
        if h.is_null(){return Err(tr!(WindowError).into())}
        // Dark title bar in the colour of the HUD. Older Windows versions ignore this.
        let(dark,tint)=(1u32,0x00251307u32);
        DwmSetWindowAttribute(h,20,&dark as *const u32 as _,4);DwmSetWindowAttribute(h,35,&tint as *const u32 as _,4);
        Ok(Self{h,full:false,place:zeroed()})
    }
    unsafe fn position(&mut self,full:bool,quiet:bool){
        let (sx,sy)=(GetSystemMetrics(SM_CXSCREEN),GetSystemMetrics(SM_CYSCREEN));
        let width=(sx*87/100).min(sy*151/100).min(2400);
        let mut r=RECT{left:0,top:0,right:width,bottom:width*9/16};AdjustWindowRect(&mut r,STYLE,0);
        let(w,h)=(r.right-r.left,r.bottom-r.top);
        SetWindowPos(self.h,if quiet{HWND_BOTTOM}else{HWND_TOP},(sx-w)/2,(sy-h)/2,w,h,SWP_FRAMECHANGED|if quiet{SWP_NOACTIVATE}else{0});
        if full{self.switch(true,quiet);}
    }
    unsafe fn present(&self,quiet:bool){
        ShowWindow(self.h,if quiet{SW_SHOWNOACTIVATE}else{SW_SHOW});
        if !quiet{SetForegroundWindow(self.h);}
    }
    /// Full screen covers the monitor the window is on and returns to the same place.
    unsafe fn switch(&mut self,full:bool,quiet:bool){
        use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW,MonitorFromWindow,MONITORINFO,MONITOR_DEFAULTTONEAREST};
        if full==self.full{return}
        self.full=full;let keep=if quiet{SWP_NOACTIVATE}else{0};
        if full{
            self.place.length=std::mem::size_of::<WINDOWPLACEMENT>()as u32;GetWindowPlacement(self.h,&mut self.place);
            let mut m:MONITORINFO=zeroed();m.cbSize=std::mem::size_of::<MONITORINFO>()as u32;
            GetMonitorInfoW(MonitorFromWindow(self.h,MONITOR_DEFAULTTONEAREST),&mut m);let r=m.rcMonitor;
            SetWindowLongPtrW(self.h,GWL_STYLE,(WS_POPUP|(GetWindowLongPtrW(self.h,GWL_STYLE)as u32&WS_VISIBLE))as isize);
            SetWindowPos(self.h,if quiet{HWND_BOTTOM}else{HWND_TOP},r.left,r.top,r.right-r.left,r.bottom-r.top,SWP_FRAMECHANGED|keep);
        }else{
            SetWindowLongPtrW(self.h,GWL_STYLE,(STYLE|WS_VISIBLE)as isize);SetWindowPlacement(self.h,&self.place);
            SetWindowPos(self.h,null_mut(),0,0,0,0,SWP_NOMOVE|SWP_NOSIZE|SWP_NOZORDER|SWP_FRAMECHANGED);
        }
    }
    unsafe fn size(&self)->(u32,u32){
        let mut r:RECT=zeroed();GetClientRect(self.h,&mut r);
        (r.right.max(0)as u32,r.bottom.max(0)as u32)
    }
}
impl Drop for Host{
    fn drop(&mut self){unsafe{DestroyWindow(self.h);timeEndPeriod(1);}}
}
/// Advances and draws once. Returns false when nothing could be shown.
unsafe fn frame(stage:*mut Stage)->bool{
    let s=&mut *stage;let(w,h)=s.host.size();let now=Instant::now();
    if IsIconic(s.host.h)!=0||w==0||h==0{s.last=now;return false}
    s.due=deadline(s.due,now,s.rate);
    let demo=s.app.monitor.as_ref().is_some_and(|session|session.demo);
    let dt=(now-s.last).as_secs_f32().min(if demo{1.}else if s.rate<=5{0.4}else{0.12});s.last=now;
    s.app.advance(dt);s.gpu.resize(w,h);s.gpu.art.begin(Art::fit(w,h));s.app.paint(&mut s.gpu.art);
    match s.gpu.render(&mut s.app.scene){Ok(shown)=>{s.frames+=shown as u32;shown}Err(e)=>{s.fault=Some(e);false}}
}
fn read_stats()->(u64,f64){unsafe{
    let (mut birth,mut death,mut k,mut u)=(zeroed(),zeroed(),zeroed(),zeroed());
    GetProcessTimes(GetCurrentProcess(),&mut birth,&mut death,&mut k,&mut u);
    let ticks=|t:FILETIME|((t.dwHighDateTime as u64)<<32)+t.dwLowDateTime as u64;
    let mut p:PROCESS_MEMORY_COUNTERS=zeroed();p.cb=std::mem::size_of::<PROCESS_MEMORY_COUNTERS>()as u32;
    GetProcessMemoryInfo(GetCurrentProcess(),&mut p,p.cb);
    (ticks(k)+ticks(u),p.WorkingSetSize as f64/1048576.)
}}
/// Windows setting "Animation effects" is off.
fn prefers_calm()->bool{unsafe{let mut on:BOOL=1;SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION,0,&mut on as *mut BOOL as _,0);on==0}}
/// Running on battery or with battery saver on: never more than 30 frames per second.
pub fn saving_power()->bool{unsafe{let mut p:SYSTEM_POWER_STATUS=zeroed();GetSystemPowerStatus(&mut p)!=0&&(p.SystemStatusFlag==1||p.ACLineStatus==0)}}
pub unsafe fn run(o:Options)->Result<(),String>{
    let _com=shell::Com::init();
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    let mut host=Host::create()?;let h=host.h;
    let mut app=App::new();app.hwnd=h as isize;app.calm=prefers_calm();
    app.threads=o.threads;app.quality=o.quality;app.battery=saving_power();
    // Allocate the correct multisample/depth targets once, before showing the window.
    host.position(o.full||o.bench,o.bench);app.full=host.full;
    let (width,height)=host.size();
    let initial=if o.bench{o.quality}else{o.quality.max(app.battery as usize)};
    let gpu=pollster::block_on(Gpu::new(h as isize,width.max(84),height.max(48),o.measure,initial))?;
    host.present(o.bench);
    o.open_scene(&mut app);
    let stage=Box::into_raw(Box::new(Stage{app,gpu,host,last:Instant::now(),frames:0,fault:None,due:Instant::now(),rate:60,high_surrogate:None}));
    STAGE.store(stage,Relaxed);
    timeBeginPeriod(1);
    let result=turn(stage,h,&o.bench);
    STAGE.store(null_mut(),Relaxed);drop(Box::from_raw(stage));
    result
}
unsafe fn turn(stage:*mut Stage,h:HWND,bench:&bool)->Result<(),String>{
    let mut msg:MSG=zeroed();
    let mut drag:Option<Drag>=None;
    let mut first_click=None;
    let mut ignore_up=false;let mut saver=(Instant::now(),saving_power());
    let mut hidden_at=None::<Instant>;
    let mut film=ClipWriter::default();
    let mut mark=None::<(Instant,u64)>;let mut rule=Governor::default();
    while !(*stage).app.quit{
        while PeekMessageW(&mut msg,null_mut(),0,0,PM_REMOVE)!=0{
            if msg.message==WM_QUIT{let app=&mut(*stage).app;if !app.trashing(){app.action(Action::Close);}continue}
            if msg.hwnd==h&&input(stage,&msg,&mut drag,&mut ignore_up,&mut first_click){continue}
            TranslateMessage(&msg);DispatchMessageW(&msg);
        }
        let s=&mut *stage;
        if s.app.quit{break}
        if s.app.full!=s.host.full{s.host.switch(s.app.full,false)}
        let now=Instant::now();
        film.poll(&mut s.app);
        if IsIconic(h)!=0{
            s.app.poll_watch();
            MsgWaitForMultipleObjectsEx(0,null(),250,QS_ALLINPUT,MWMO_INPUTAVAILABLE);s.last=now;s.due=now;rule.pause();continue
        }
        if (now-saver.0).as_secs()>=4{saver=(now,saving_power())}
        s.app.battery=saver.1;
        let front=GetForegroundWindow()==h;
        if !front {first_click=None;}
        if front||*bench{hidden_at=None;}else if hidden_at.is_none(){hidden_at=Some(now);}
        let low_background=hidden_at.is_some_and(|t|(now-t).as_secs_f32()>1.5);
        let fps=if *bench{60}else{rate(front,saver.1,s.app.busy()||s.app.exporting,s.app.lively(),s.app.quality==2)};
        if fps!=s.rate{s.rate=fps;s.due=now;}
        if now<s.due{MsgWaitForMultipleObjectsEx(0,null(),((s.due-now).as_secs_f32()*1000.).ceil()as u32,QS_ALLINPUT,MWMO_INPUTAVAILABLE);continue}
        let level=if *bench{s.app.quality}else if low_background{2}else{
            s.app.quality.max(rule.level).max(saver.1 as usize)
        };
        s.gpu.set_quality(level);
        // A pointer outside the window no longer points at anything.
        let mut p:POINT=zeroed();GetCursorPos(&mut p);ScreenToClient(h,&mut p);let(w,hh)=s.host.size();
        if drag.is_none()&&(p.x<0||p.y<0||p.x>=w as i32||p.y>=hh as i32){s.app.mouse=(-10.,-10.);}
        CURSOR.store(if drag.is_some_and(|d|d.moved){2}else if s.app.hit(s.app.mouse)!=Action::Nothing{1}else{0},Relaxed);
        let quick=fps==60;
        let before=s.last;let shown=frame(stage);
        let s=&mut *stage;if let Some(e)=s.fault.take(){return Err(e)}
        if quick&&shown&&!s.app.busy()&&s.app.time>3.&&!*bench{
            rule.watch((now-before).as_secs_f32().min(0.25));
        }else{rule.pause()}
        if *bench{
            if s.app.time>6.&&mark.is_none(){mark=Some((now,read_stats().0));s.frames=0;s.gpu.timings();}
            if let Some((start,ticks))=mark{
                let len=now.duration_since(start).as_secs_f64();
                if len>=10.{
                    let(cpu,rss)=read_stats();let cores=std::thread::available_parallelism().unwrap().get();let(w,h)=s.host.size();
                    let gpu=s.gpu.timings().map_or(String::new(),|t|format!(" | {t}"));
                    let text=format!("{} | {w}x{h} | {:.2} FPS | CPU {:.3}% | {:.1} MiB | {} objects{}",s.gpu.name,s.frames as f64/len,(cpu-ticks)as f64/(100000.*len*cores as f64),rss,s.app.scene.count(),gpu);
                    std::fs::write("disk-check.txt",text).map_err(|e|e.to_string())?;break
                }
            }
        }
    }
    film.finish();
    Ok(())
}
/// Ctrl combinations only act on their explicit bindings. AltGr also sets
/// Ctrl on Windows, so let the text input path translate it as a character.
fn key_down(app:&mut App,code:u8,repeat:bool,ctrl:bool,alt:bool,clipboard:impl FnOnce()->String)->bool{
    if ctrl && !alt{
        if !repeat{
            match code{
                b'F'=>app.action(Action::Search),
                b'V' if app.search_active()=>app.search_text(&clipboard()),
                _=>{}
            }
        }
        return true
    }
    if alt{return false}
    if app.search_active(){
        match code{
            27=>if !repeat{app.action(Action::Cancel)},
            13=>if !repeat{app.action(Action::Dive)},
            8=>app.search_backspace(),
            33..=40=>key(app,code),
            112|122=>if !repeat{key(app,code)},
            // Let TranslateMessage convert the active layout, dead keys
            // and IME sequences to Unicode WM_CHAR messages.
            _=>return false,
        }
    }else if !repeat||(33..=40).contains(&code){key(app,code);}
    true
}

/// Handles one mouse or keyboard message. Returns true when it is done with it.
unsafe fn input(stage:*mut Stage,msg:&MSG,drag:&mut Option<Drag>,ignore_up:&mut bool,first_click:&mut Option<ClickTarget>)->bool{
    let s=&mut *stage;let(w,h)=s.host.size();let(_,vh,k)=Art::fit(w.max(1),h.max(1));let app=&mut s.app;
    let p=((msg.lParam as i16)as f32/k,((msg.lParam>>16)as i16)as f32/k);let foot=865.+vh-H;
    // Windows sends WM_LBUTTONDBLCLK in place of the second button-down.
    if matches!(msg.message,WM_KEYDOWN|WM_SYSKEYDOWN|WM_MOUSEWHEEL|WM_LBUTTONDOWN|WM_RBUTTONDOWN) {
        *first_click=None;
    }
    match msg.message{
        WM_KEYDOWN=>{
            let mut code=msg.wParam as u8;
            if app.demo_picker.is_some()&&(0x61..=0x63).contains(&code){code=code-0x61+b'1';}
            let repeat=msg.lParam&(1<<30)!=0;
            let ctrl=GetKeyState(VK_CONTROL as i32)<0;
            let alt=GetKeyState(VK_MENU as i32)<0;
            if !key_down(app,code,repeat,ctrl,alt,||unsafe{clipboard_text(msg.hwnd)}){return false}
            s.due=Instant::now();
        }
        WM_KILLFOCUS=>{s.high_surrogate=None;return false}
        WM_LBUTTONDOWN|WM_RBUTTONDOWN=>{
            SetCapture(msg.hwnd);
            *drag = Some(Drag::begin(app,p,msg.message==WM_RBUTTONDOWN));
            *ignore_up=false;
        }
        WM_MOUSEMOVE=>{
            app.mouse=p; app.stirred=app.time;
            if msg.wParam&3==0{*drag=None;}
            else if let Some(active)=drag{active.update(app,p,foot);}
        }
        WM_LBUTTONDBLCLK=>{
            if let Some(target)=first_click.take(){target.open(app);}
            *ignore_up=true;*drag=None;
        }
        WM_LBUTTONUP|WM_RBUTTONUP=>{
            ReleaseCapture();let was=drag.take();
            if !*ignore_up&&was.is_some_and(|d|!d.moved){
                if msg.message==WM_RBUTTONUP{app.action(Action::Info)}
                else{*first_click=ClickTarget::click(app,p);}
            }
            *ignore_up=false;
        }
        WM_MOUSEWHEEL=>app.wheel((msg.wParam>>16)as i16 as f32/120.),
        _=>return false
    }
    true
}

#[cfg(test)]
#[test]
fn ctrl_shortcuts_do_not_reach_plain_commands_and_keep_search_paste(){
    use crate::{app::insights::Content,scan};
    let root=crate::tests::fixture("win-modifiers");
    std::fs::write(root.join("note.txt"),b"example").unwrap();
    let mut a=App::new();
    a.install(scan::scan_with(&root,Default::default(),1).unwrap());
    let no_clipboard=||->String{panic!("unexpected clipboard access")};
    for code in [b'A',b'V',b'S',b'Z',b'U',b'X',b'B',b'K']{
        assert!(key_down(&mut a,code,false,true,false,no_clipboard));
        assert!(a.cart.is_empty() && a.monitor.is_none() && a.movie.is_none());
        assert!(a.insights.is_none() && a.demo_picker.is_none());
        assert_eq!(a.dialog,crate::app::Dialog::None);
    }
    assert!(key_down(&mut a,b'A',false,false,false,no_clipboard));
    assert_eq!(a.cart.len(),1);
    assert!(key_down(&mut a,b'F',false,true,false,no_clipboard));
    assert!(a.search_active());
    assert!(key_down(&mut a,b'V',false,true,false,||"note.txt".into()));
    assert!(key_down(&mut a,b'V',true,true,false,no_clipboard));
    assert!(!key_down(&mut a,b'V',false,true,true,no_clipboard));
    let Content::Find(query)=&a.insights.as_ref().unwrap().content else{panic!()};
    assert_eq!(query.text,"note.txt");
    std::fs::remove_dir_all(&root).unwrap();
}

#[cfg(test)]
#[test]
fn search_input_combines_utf16_pairs_without_losing_the_next_letter(){
    let mut high=None;
    assert_eq!(decode_unit(&mut high,0xd83d),None);
    assert_eq!(decode_unit(&mut high,0xde80),Some('🚀'));
    assert_eq!(decode_unit(&mut high,0xd83d),None);
    assert_eq!(decode_unit(&mut high,'İ' as u16),Some('İ'));
    assert_eq!(decode_unit(&mut high,0xde80),None);
}
