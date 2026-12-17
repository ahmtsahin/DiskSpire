//! Native desktop host for Unix. All rendering, file operations and gestures
//! use the same application state machine as the Win32 host.
pub use crate::input::Options;
pub(crate) use crate::platform::saving_power;
pub(crate) use crate::shell::{confirm, error};
#[cfg(target_os = "linux")]
use crate::shell::{request_paste, poll_paste};

use crate::{
    app::{Action, App, Dialog},
    draw::{Art, Pt, H},
    gpu::Gpu,
    input::{deadline, key, rate, ClickTarget, ClipWriter, Drag, Governor},
};
use std::{
    sync::{Arc, mpsc::{Receiver, TryRecvError}},
    time::{Duration, Instant},
};
use winit::{
    application::ApplicationHandler,
    dpi::{LogicalSize, PhysicalSize},
    event::{ElementState, Ime, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::{Key, KeyCode, ModifiersState, PhysicalKey},
    window::{CursorIcon, Fullscreen, Window, WindowId},
};

#[cfg(target_os = "macos")]
fn request_paste() -> Option<Receiver<String>> {
    use std::{io::Read, process::{Command, Stdio}};
    let (sender, receiver) = std::sync::mpsc::channel();
    // Keep pasteboard providers off the window thread. Limit the amount
    // copied even if the clipboard contains an entire document.
    std::thread::spawn(move || {
        let Ok(mut child) = Command::new("/usr/bin/pbpaste").args(["-Prefer", "txt"])
            .env("LC_CTYPE","en_US.UTF-8").stdin(Stdio::null())
            .stdout(Stdio::piped()).stderr(Stdio::null()).spawn() else { return };
        let mut bytes = Vec::new();
        if let Some(stdout) = child.stdout.take() {
            if stdout.take(4096).read_to_end(&mut bytes).is_ok() {
                let _ = sender.send(String::from_utf8_lossy(&bytes).into_owned());
            }
        }
        if bytes.len() == 4096 { let _ = child.kill(); }
        let _ = child.wait();
    });
    Some(receiver)
}

#[cfg(target_os = "macos")]
fn route_quit_to_window() {
    use objc2::sel;
    use objc2_app_kit::NSApplication;
    use objc2_foundation::MainThreadMarker;
    let Some(mtm)=MainThreadMarker::new() else { return };
    // SAFETY: winit installs the default app menu before the resumed callback.
    // Its terminate: action would bypass the in-progress trash guard. Let the
    // window delegate handle Quit (including Cmd+Q) like a close request.
    unsafe {
        let Some(main)=NSApplication::sharedApplication(mtm).mainMenu() else { return };
        if main.numberOfItems()==0 {return}
        let Some(menu)=main.itemAtIndex(0).and_then(|item|item.submenu()) else {return};
        for i in 0..menu.numberOfItems() {
            if let Some(item)=menu.itemAtIndex(i) {
                if item.action()==Some(sel!(terminate:)) {
                    item.setAction(Some(sel!(performClose:)));
                    break;
                }
            }
        }
    }
}

/// Letter shortcuts follow the user's layout. Fall back to the physical key
/// for non-Latin layouts. Function keys use the shared input module's codes.
fn shortcut(logical: &Key, physical: PhysicalKey) -> Option<u8> {
    if let Key::Character(text) = logical {
        match text.as_str() {
            "+" | "=" => return Some(187),
            "-" => return Some(189),
            "/" => return Some(191),
            s if s.len() == 1 && s.as_bytes()[0].is_ascii_alphanumeric() =>
                return Some(s.as_bytes()[0].to_ascii_uppercase()),
            _ => {}
        }
    }
    use KeyCode::*;
    let PhysicalKey::Code(code) = physical else { return None };
    Some(match code {
        Escape => 27, Enter | NumpadEnter => 13, Space => 32, Backspace => 8,
        F1 => 112, F2 => 113, F5 => 116, F11 => 122,
        PageUp => 33, PageDown => 34, End => 35, Home => 36,
        ArrowLeft => 37, ArrowUp => 38, ArrowRight => 39, ArrowDown => 40,
        Equal | NumpadEqual | NumpadAdd => 187, Minus | NumpadSubtract => 189,
        Digit0 | Numpad0 => b'0', Digit1 | Numpad1 => b'1', Digit2 | Numpad2 => b'2', Digit3 | Numpad3=>b'3',
        KeyA => b'A', KeyB => b'B', KeyC => b'C', KeyD => b'D',
        KeyE => b'E', KeyF => b'F', KeyG => b'G', KeyH => b'H', KeyK => b'K',
        KeyJ => b'J', KeyL => b'L', KeyM => b'M', KeyN => b'N', KeyO => b'O', KeyP => b'P',
        KeyQ => b'Q', KeyR => b'R', KeyS => b'S', KeyT => b'T', KeyU => b'U',
        KeyI => b'I', KeyV => b'V', KeyX => b'X', KeyY => b'Y', KeyZ => b'Z',
        _ => return None,
    })
}

#[derive(Default)]
struct Pointer {
    drag: Option<Drag>,
    first: Option<(Instant, Pt, ClickTarget)>,
}

impl Pointer {
    fn button(&mut self, app: &mut App, button: MouseButton, state: ElementState) {
        let right = match button {
            MouseButton::Left => false,
            MouseButton::Right => true,
            _ => return,
        };
        let p = app.mouse;
        if state == ElementState::Pressed {
            if let Some((at, prev, target)) = self.first.take() {
                if !right && at.elapsed() <= Duration::from_millis(450)
                    && (p.0-prev.0).abs() + (p.1-prev.1).abs() <= 7.
                {
                    target.open(app);
                    self.drag = None;
                    return;
                }
            }
            if p.0 >= 0. && p.1 >= 0. {
                self.drag = Some(Drag::begin(app, p, right));
            }
        } else if self.drag.is_some_and(|d| d.right == right) {
            let press = self.drag.take().unwrap();
            if press.moved || p.0 < 0. || p.1 < 0. { return }
            if right {
                app.action(Action::Info);
            } else if let Some(target) = ClickTarget::click(app, p) {
                self.first = Some((Instant::now(), p, target));
            }
        }
    }

    fn wheel(&mut self, app: &mut App, delta: MouseScrollDelta, scale: f32) {
        self.first = None;
        let y = match delta {
            MouseScrollDelta::LineDelta(_, y) => y,
            MouseScrollDelta::PixelDelta(point) => point.y as f32 / (60. * scale),
        };
        if y.is_finite() && y != 0. { app.wheel(y); }
    }
}

struct Stage {
    window: Arc<Window>,
    size: PhysicalSize<u32>,
    gpu: Gpu,
    app: App,
    pointer: Pointer,
    modifiers: ModifiersState,
    ime_allowed: bool,
    composing: bool,
    paste: Option<(Instant, Receiver<String>)>,
    focused: bool,
    minimized: bool,
    hidden_since: Option<Instant>,
    power_check: Instant,
    last: Instant,
    due: Instant,
    governor: Governor,
    film: ClipWriter,
    start_measurement: Option<(Instant, f64)>,
    frames: u64,
    fullscreen: bool,
    cursor: CursorIcon,
    #[cfg(target_os = "linux")]
    dialog_closed: Option<Instant>,
    #[cfg(target_os = "linux")]
    stable_view: StableView,
}

// Moving the pointer over a stationary city shouldn't reduce its resolution.
// Check three points on the ground so pans, rotations and zooms all count.
#[cfg(target_os="linux")]
#[derive(Default)]
struct StableView {
    last: Option<crate::camera::Camera>,
    since: Option<Instant>,
}

#[cfg(target_os="linux")]
impl StableView {
    fn ready(&mut self,cam:crate::camera::Camera,active:bool,now:Instant)->bool {
        let last=self.last.replace(cam);
        let still=last.is_some_and(|old| {
            let d=320./old.zoom;
            [(old.x,old.y),(old.x+d,old.y),(old.x,old.y+d)].into_iter().all(|(x,y)|{
                let p=old.project(x,y,0.);
                let q=cam.project(x,y,0.);
                (p.0-q.0).abs()+(p.1-q.1).abs()<0.75
            })
        });
        if active || !still {self.since=None;return false}
        now.duration_since(*self.since.get_or_insert(now))>=Duration::from_millis(450)
    }
}

// On a slow software renderer playback must still follow the wall clock.
// Ignore long suspensions and keep the original limit on explorer motion.
fn frame_time(elapsed:f32, fps:u32, playback:bool)->f32 {
    elapsed.min(if playback {1.0} else if fps <= 5 {0.4} else {0.12})
}

impl Stage {
    fn new(events: &ActiveEventLoop, options: &Options) -> Result<Self, String> {
        let fullscreen = options.full || options.bench;
        let attrs = Window::default_attributes()
            .with_title("DiskSpire")
            .with_inner_size(LogicalSize::new(1280., 720.))
            .with_min_inner_size(LogicalSize::new(940., 580.))
            .with_fullscreen(fullscreen.then_some(Fullscreen::Borderless(None)));
        let window = Arc::new(events.create_window(attrs)
            .map_err(|e| format!("{} {e}",tr!(WindowError)))?);
        #[cfg(target_os = "macos")]
        route_quit_to_window();
        let mut app = App::new();
        // On this host the native dialog service owns its windows. A nonzero
        // value is still required by App's interactive-only confirmation gate.
        app.hwnd = 1;
        app.quality = options.quality;
        app.threads = options.threads;
        app.full = fullscreen;
        app.battery = saving_power();
        let initial = if options.bench {app.quality} else {app.quality.max(app.battery as usize)};
        let sz = window.inner_size();
        let gpu = pollster::block_on(Gpu::new(
            Some(window.clone()), sz.width.max(84), sz.height.max(48), options.measure, initial,
        ))?;
        options.open_scene(&mut app);
        let now = Instant::now();
        Ok(Self {
            focused: window.has_focus(), size:sz, window, gpu, app,
            pointer: Pointer::default(), modifiers: ModifiersState::empty(),
            ime_allowed: false, composing: false, paste: None,
            minimized: false, hidden_since: None, last: now, due: now, power_check: now,
            governor: Governor::default(), film: ClipWriter::default(),
            start_measurement: None, frames: 0, fullscreen, cursor: CursorIcon::Default,
            #[cfg(target_os = "linux")]
            dialog_closed: crate::shell::take_dialog_returned().then_some(now),
            #[cfg(target_os = "linux")]
            stable_view: StableView::default(),
        })
    }

    fn redraw(&mut self, bench: bool) -> Result<(), String> {
        let now = Instant::now();
        let PhysicalSize {width, height} = self.size;
        if self.minimized || width < 84 || height < 48 {
            self.last = now;
            self.due = now + Duration::from_millis(250);
            return Ok(());
        }
        let a = &mut self.app;
        if self.power_check.elapsed() >= Duration::from_secs(4) {
            a.battery = saving_power();
            self.power_check = now;
        }
        let fps = if bench {60} else {
            rate(self.focused, a.battery, a.busy() || a.exporting, a.lively(), a.quality == 2)
        };
        let quality = if bench {
            a.quality
        } else if self.hidden_since.is_some_and(|t| t.elapsed() > Duration::from_millis(1500)) {
            2
        } else {
            a.quality.max(self.governor.level).max(a.battery as usize)
        };
        // The watchdog in about_to_wait is not the previous frame deadline.
        self.due = deadline(now, now, fps);
        let elapsed = now.duration_since(self.last).as_secs_f32();
        self.last = now;
        a.advance(frame_time(elapsed,fps,a.monitor.is_some()));
        #[cfg(target_os="linux")]
        {
            let moving=bench || !self.focused || a.busy() || a.intro.is_some() || a.demo_loop
                || self.pointer.drag.is_some() || a.time-a.built<2.
                || a.fx.is_some_and(|t|a.time-t<crate::fx::LENGTH+1.)
                || a.monitor.as_ref().is_some_and(|s|s.playing()||s.preview_moving());
            self.gpu.refine_software_view(self.stable_view.ready(a.cam,moving,now));
        }
        self.gpu.set_quality(quality);
        self.gpu.resize(width, height);
        self.gpu.art.begin(Art::fit(width, height));
        a.paint(&mut self.gpu.art);
        let cursor = if self.pointer.drag.is_some_and(|d| d.moved) {
            CursorIcon::Move
        } else if a.hit(a.mouse) != Action::Nothing {
            CursorIcon::Pointer
        } else {
            CursorIcon::Default
        };
        if cursor != self.cursor {
            self.window.set_cursor(cursor);
            self.cursor = cursor;
        }
        // Request another frame even when surface acquisition fails. A
        // Wayland frame callback before acquisition can stall on a lost frame.
        let shown = self.gpu.render(&mut a.scene)?;
        self.frames += u64::from(shown);
        if fps == 60 && shown && !a.busy() && a.time > 3. && !bench {
            self.governor.watch(elapsed.min(0.25));
        } else {
            self.governor.pause();
        }
        if bench && a.time > 6. {
            if let Some((start, cpu_start)) = self.start_measurement {
                let seconds = (now - start).as_secs_f64();
                if seconds >= 10. {
                    let (cpu, peak) = usage();
                    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
                    let gpu = self.gpu.timings().map_or(String::new(), |v| format!(" | {v}"));
                    let report = format!(
                        "{} | {width}x{height} | {:.2} FPS | CPU {:.3}% | peak {:.1} MiB | {} objects{gpu}",
                        self.gpu.name, self.frames as f64 / seconds,
                        (cpu-cpu_start) * 100. / (seconds * cores as f64), peak, a.scene.count(),
                    );
                    std::fs::write("disk-check.txt", report).map_err(|e| e.to_string())?;
                    a.quit = true;
                }
            } else {
                self.start_measurement = Some((now, usage().0));
                self.frames = 0;
                self.gpu.timings();
            }
        }
        Ok(())
    }
}

fn usage() -> (f64, f64) {
    // SAFETY: getrusage fills the provided, aligned struct for this process.
    let mut value = std::mem::MaybeUninit::<libc::rusage>::uninit();
    let result = unsafe { libc::getrusage(libc::RUSAGE_SELF, value.as_mut_ptr()) };
    if result != 0 {return (0.,0.)}
    let value = unsafe {value.assume_init()};
    let seconds = |v:libc::timeval| v.tv_sec as f64 + v.tv_usec as f64 / 1e6;
    let unit = if cfg!(target_vendor="apple") {1.} else {1024.};
    (seconds(value.ru_utime)+seconds(value.ru_stime), value.ru_maxrss as f64 * unit / 1048576.)
}

struct Desktop {
    options: Options,
    stage: Option<Stage>,
    fault: Option<String>,
}

impl ApplicationHandler for Desktop {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.stage.is_none() {
            match Stage::new(events, &self.options) {
                Ok(stage) => self.stage = Some(stage),
                Err(message) => {
                    self.fault = Some(message);
                    events.exit();
                }
            }
        }
    }

    fn window_event(&mut self, events: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(s) = &mut self.stage else {return};
        if s.window.id() != id {return}
        #[cfg(target_os = "linux")]
        if s.dialog_closed.is_some_and(|t|t.elapsed()<Duration::from_millis(150))
            && matches!(event,WindowEvent::MouseInput{..}|WindowEvent::MouseWheel{..}
                |WindowEvent::KeyboardInput{..}|WindowEvent::DoubleTapGesture{..}) {
            return;
        }
        let a = &mut s.app;
        if matches!(event, WindowEvent::MouseInput {state:ElementState::Pressed, ..}
            | WindowEvent::KeyboardInput {event:winit::event::KeyEvent {state:ElementState::Pressed, ..}, ..}
            | WindowEvent::Ime(Ime::Commit(_))) {
            s.paste = None;
        }
        match event {
            WindowEvent::CloseRequested => {
                if !a.trashing() {a.action(Action::Close);}
            }
            WindowEvent::Destroyed => events.exit(),
            WindowEvent::Focused(focus) => {
                s.focused = focus;
                s.hidden_since = (!focus).then(Instant::now);
                if !focus {
                    s.pointer = Pointer::default();
                    a.mouse=(-10.,-10.);
                    s.modifiers = ModifiersState::empty();
                    s.composing = false;
                    s.paste = None;
                }
                s.due = Instant::now();
            }
            WindowEvent::Occluded(hidden) => {
                s.minimized = hidden;
                s.last = Instant::now();
                s.due = s.last;
            }
            WindowEvent::Resized(size) => {
                s.size=size;
                s.pointer=Pointer::default();
                a.mouse=(-10.,-10.);
                s.due = Instant::now();
                s.window.request_redraw();
            }
            WindowEvent::ScaleFactorChanged {..} => {
                s.size=s.window.inner_size();
                s.due = Instant::now();
            }
            WindowEvent::ModifiersChanged(mods) => s.modifiers = mods.state(),
            WindowEvent::Ime(ime) if a.search_active() => match ime {
                Ime::Preedit(text, _) => s.composing = !text.is_empty(),
                Ime::Commit(text) => {
                    s.composing = false;
                    a.search_text(&text);
                    s.due = Instant::now();
                }
                Ime::Enabled | Ime::Disabled => s.composing = false,
            },
            WindowEvent::KeyboardInput { event, is_synthetic: false, .. }
                if event.state == ElementState::Pressed =>
            {
                s.pointer.first = None;
                let code = shortcut(&event.logical_key,event.physical_key);
                #[cfg(target_os = "macos")]
                if s.modifiers.super_key() && !event.repeat
                    && matches!(code, Some(b'Q'|b'W'))
                {
                    if !a.trashing() { a.action(Action::Close); }
                    return;
                }
                let command = !s.modifiers.alt_key() && (s.modifiers.control_key()
                    || (cfg!(target_os="macos") && s.modifiers.super_key()));
                if command && code == Some(b'F') {
                    if !event.repeat { a.action(Action::Search); }
                } else if a.search_active() {
                    // IME candidates consume arrows, Enter and Escape themselves.
                    if s.composing { return }
                    match code {
                        Some(b'V') if command => if !event.repeat {
                            s.paste = request_paste().map(|receiver| (Instant::now(), receiver));
                        },
                        Some(27) => if !event.repeat { a.action(Action::Cancel); },
                        Some(13) => if !event.repeat { a.action(Action::Dive); },
                        Some(8) => a.search_backspace(),
                        Some(n @ 33..=40) => key(a,n),
                        Some(n @ (112|122)) => if !event.repeat { key(a,n); },
                        _ if !command && !s.modifiers.super_key() => {
                            // Layout text preserves Shift, AltGr and dead-key composition.
                            if let Some(text) = event.text.as_deref() { a.search_text(text); }
                        }
                        _ => {}
                    }
                } else if !s.modifiers.super_key() && !s.modifiers.alt_key() && !s.modifiers.control_key() {
                    if let Some(code) = code {
                        if !event.repeat || (33..=40).contains(&code) {key(a,code);}
                    }
                }
                s.due = Instant::now();
            }
            WindowEvent::CursorMoved { position, .. } => {
                let sz = s.size;
                let (_, height, scale) = Art::fit(sz.width.max(1),sz.height.max(1));
                let p = (position.x as f32 / scale, position.y as f32 / scale);
                a.mouse=p;
                a.stirred=a.time;
                if let Some(drag)=&mut s.pointer.drag {drag.update(a,p,865.+height-H);}
            }
            WindowEvent::CursorLeft {..} => {
                a.mouse=(-10.,-10.);
                s.pointer=Pointer::default();
            }
            WindowEvent::MouseInput {state, button, ..} => s.pointer.button(a,button,state),
            WindowEvent::MouseWheel { delta, .. } => {
                s.pointer.wheel(a,delta,s.window.scale_factor() as f32);
            }
            WindowEvent::PinchGesture {delta,..} if delta.is_finite() => {
                a.wheel(((1.+delta).max(0.05).ln()/1.14f64.ln()) as f32);
            }
            WindowEvent::RotationGesture {delta,..} if delta.is_finite() => {
                a.drag((0.,0.),(delta.to_radians()/0.0062,0.),true);
            }
            WindowEvent::DoubleTapGesture {..} => a.action(Action::Reset),
            WindowEvent::DroppedFile(path) if path.is_dir() && !a.busy() && a.monitor.is_none()
                && a.dialog==Dialog::None && a.cart.is_empty() && !a.pending_refresh =>
            {
                a.request(path);
            }
            WindowEvent::RedrawRequested => {
                if let Err(message)=s.redraw(self.options.bench) {
                    self.fault=Some(message);
                    events.exit();
                }
            }
            _ => {}
        }
        #[cfg(target_os = "linux")]
        if crate::shell::take_dialog_returned() {
            // A nested GTK loop may have queued clicks intended for its own
            // window. Clear drag/double-click state and exclude modal time.
            s.pointer=Pointer::default();
            s.modifiers=ModifiersState::empty();
            s.app.mouse=(-10.,-10.);
            s.last=Instant::now();
            s.due=s.last;
            s.dialog_closed=Some(s.last);
            s.window.request_redraw();
        }
    }

    fn about_to_wait(&mut self, events:&ActiveEventLoop) {
        let Some(s)=&mut self.stage else {return};
        let now=Instant::now();
        s.film.poll(&mut s.app);
        if s.app.quit {
            events.exit();
            return;
        }
        let searching = s.app.search_active();
        if searching != s.ime_allowed {
            s.window.set_ime_allowed(searching);
            s.ime_allowed = searching;
            s.composing = false;
        }
        if !searching || s.paste.as_ref().is_some_and(|(at,_)| at.elapsed() > Duration::from_secs(3)) {
            s.paste = None;
        } else if let Some((_, receiver)) = &s.paste {
            #[cfg(target_os = "linux")]
            poll_paste();
            match receiver.try_recv() {
                Ok(text) => {
                    s.app.search_text(&text);
                    s.paste = None;
                    s.due = now;
                }
                Err(TryRecvError::Disconnected) => s.paste = None,
                Err(TryRecvError::Empty) => {}
            }
        }
        if s.app.full!=s.fullscreen {
            s.fullscreen=s.app.full;
            s.window.set_fullscreen(s.fullscreen.then_some(Fullscreen::Borderless(None)));
            s.due=now;
        }
        // On X11 is_minimized involves a round trip to the window manager.
        // Never block pointer handling on that call in the foreground.
        if s.minimized || (!s.focused && now>=s.due && s.window.is_minimized()==Some(true)) {
            s.app.poll_watch();
            s.last=now;
            s.due=now+Duration::from_millis(250);
            s.governor.pause();
        } else if now>=s.due {
            // A compositor may withhold frame callbacks for a covered surface.
            // Keep the worker responsive without spinning while one is pending.
            s.window.request_redraw();
            s.app.poll_watch();
            s.due=now+Duration::from_millis(250);
        }
        events.set_control_flow(ControlFlow::WaitUntil(s.due));
    }

    fn exiting(&mut self,_:&ActiveEventLoop) {
        if let Some(s)=&mut self.stage {s.film.finish();}
    }
}

pub unsafe fn run(options: Options) -> Result<(),String> {
    let mut builder=EventLoop::builder();
    #[cfg(target_os="linux")]
    if crate::platform::wsl_x11() {
        use winit::platform::x11::EventLoopBuilderExtX11;
        builder.with_x11();
    }
    let events=builder.build().map_err(|e|e.to_string())?;
    let mut desktop=Desktop{options,stage:None,fault:None};
    events.run_app(&mut desktop).map_err(|e|e.to_string())?;
    desktop.fault.map_or(Ok(()),Err)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(target_os="linux")]
    #[test]
    fn sharp_view_waits_for_camera_and_yields_immediately_on_motion(){
        let mut view=StableView::default();
        let mut cam=crate::camera::Camera::default();
        let start=Instant::now();
        let at=|ms|start+Duration::from_millis(ms);
        assert!(!view.ready(cam,false,at(0)));
        assert!(!view.ready(cam,false,at(20)));
        assert!(!view.ready(cam,false,at(450)));
        assert!(view.ready(cam,false,at(480)));
        cam.angle+=0.1;
        assert!(!view.ready(cam,false,at(500)));
        assert!(!view.ready(cam,false,at(520)));
        assert!(view.ready(cam,false,at(990)));
        assert!(!view.ready(cam,true,at(1000)));
    }
    #[test]
    fn replay_speed_holds_at_five_fps() {
        let mut demo=crate::live::Session::npm_demo();
        for _ in 0..50 {demo.advance(frame_time(0.2,30,true),false);}
        let seconds=demo.fraction()*demo.recording().duration();
        assert!((seconds-10.).abs()<0.01,"{seconds}");
        demo.cycle_speed();
        demo.cycle_speed();
        assert_eq!(demo.speed(),2.);
        for _ in 0..25 {demo.advance(frame_time(0.2,30,true),false);}
        assert!((demo.elapsed()-20.).abs()<0.01);
        assert_eq!(frame_time(8.,30,true),1.);
        assert_eq!(frame_time(0.3,30,false),0.12);
    }
    #[test]
    fn shortcut_map_preserves_live_controls_and_local_layout() {
        let code=|s:&str,k|shortcut(&Key::Character(s.into()),PhysicalKey::Code(k));
        assert_eq!(code("b",KeyCode::KeyX),Some(b'B'));
        assert_eq!(code("т",KeyCode::KeyT),Some(b'T'));
        assert_eq!(code("+",KeyCode::Equal),Some(187));
        assert_eq!(code("/",KeyCode::Digit7),Some(191));
        assert_eq!(code("Л",KeyCode::KeyK),Some(b'K'));
        assert_eq!(shortcut(&Key::Unidentified(winit::keyboard::NativeKey::Unidentified),
            PhysicalKey::Code(KeyCode::F11)),Some(122));
    }
}
