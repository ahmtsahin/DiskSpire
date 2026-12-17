//! Per-user Windows Task Scheduler registration. The task only receives the
//! executable and its one mode switch. Watched folders stay in user settings.
use std::{path::Path, ptr::null_mut, time::SystemTime};
use windows::{
    core::{BSTR, Error, Interface, Result as WinResult, VARIANT},
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, VARIANT_TRUE, VARIANT_FALSE},
        System::{Com::{CLSCTX_INPROC_SERVER, CoCreateInstance}, TaskScheduler::*},
    },
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, FILETIME, LocalFree, SYSTEMTIME},
    Security::{Authorization::ConvertSidToStringSidW, GetTokenInformation, LookupAccountNameW,
        TokenUser, PSID, TOKEN_QUERY, TOKEN_USER},
    System::{Threading::{GetCurrentProcess, OpenProcessToken}, Time::FileTimeToSystemTime},
};

const ARG: &str = "--scheduled-scan";
const SOURCE: &str = "DiskSpire.History.v1";

// SAFETY: the caller keeps a Windows-provided SID buffer alive for this call.
unsafe fn sid_string(sid: PSID) -> WinResult<String> {
    let mut text = null_mut();
    if ConvertSidToStringSidW(sid, &mut text) == 0 { return Err(Error::from_win32()) }
    let result = windows::core::PWSTR(text).to_string();
    LocalFree(text.cast());
    Ok(result?)
}

fn user_sid() -> WinResult<String> {
    // TOKEN_USER and the largest Windows SID fit in this pointer-aligned buffer.
    let mut buffer = [0usize; 32];
    let mut length = 0;
    let mut token = null_mut();
    unsafe {
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return Err(Error::from_win32());
        }
        let ok = GetTokenInformation(token, TokenUser, buffer.as_mut_ptr().cast(),
            std::mem::size_of_val(&buffer) as u32, &mut length);
        let failure = (ok == 0).then(Error::from_win32);
        CloseHandle(token);
        if let Some(error) = failure { return Err(error) }
        sid_string((*buffer.as_ptr().cast::<TOKEN_USER>()).User.Sid)
    }
}

// Task Scheduler may return DOMAIN\User even when the XML used a SID.
fn same_user(user: BSTR, expected: &str) -> bool {
    if user == expected { return true }
    if user.is_empty() || user.as_wide().contains(&0) { return false }
    let mut sid = [0u64; 9]; // SECURITY_MAX_SID_SIZE = 68 bytes
    let mut sid_bytes = std::mem::size_of_val(&sid) as u32;
    let mut domain = [0u16; 256];
    let mut chars = domain.len() as u32;
    let mut kind = 0;
    unsafe {
        let ptr = sid.as_mut_ptr().cast();
        if LookupAccountNameW(std::ptr::null(), user.as_wide().as_ptr(), ptr, &mut sid_bytes,
            domain.as_mut_ptr(), &mut chars, &mut kind) == 0 { return false }
        sid_string(ptr).is_ok_and(|s| s == expected)
    }
}

fn first_run() -> WinResult<String> {
    // Use UTC, including at a daylight-saving transition. Give the app time
    // to commit the opt-in before the first opportunity to run.
    let secs = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs();
    let ticks = (secs + 60 + 11_644_473_600) * 10_000_000;
    let ft = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let mut t: SYSTEMTIME = unsafe { std::mem::zeroed() };
    if unsafe { FileTimeToSystemTime(&ft, &mut t) } == 0 { return Err(Error::from_win32()) }
    Ok(format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        t.wYear,t.wMonth,t.wDay,t.wHour,t.wMinute,t.wSecond))
}

fn definition(exe: &Path, sid: &str, minutes: u32, start: &str) -> Result<String, String> {
    let exe = exe.to_str().filter(|s| exe.is_absolute() && !s.chars().any(char::is_control))
        .ok_or_else(|| tr!(BadPath).to_string())?;
    // The scheduler expands environment variables in a command path. A
    // literal %VAR% in a directory name could otherwise select another EXE.
    if exe.matches('%').count() >= 2 || !(15..=1440).contains(&minutes) {
        return Err(tr!(BadPath).into());
    }
    let command = exe.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    // Omitting Repetition/Duration repeats indefinitely. Exec.Command is the
    // raw path (no surrounding quotes), never a shell or a command line.
    Ok(format!(r#"<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Author>DiskSpire</Author>
    <Source>{SOURCE}/{sid}</Source>
    <Description>DiskSpire folder history</Description>
  </RegistrationInfo>
  <Triggers>
    <TimeTrigger>
      <StartBoundary>{start}</StartBoundary>
      <Repetition><Interval>PT{minutes}M</Interval></Repetition>
    </TimeTrigger>
  </Triggers>
  <Principals>
    <Principal id="DiskSpireUser">
      <UserId>{sid}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>LeastPrivilege</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>true</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>true</StopIfGoingOnBatteries>
    <StartWhenAvailable>true</StartWhenAvailable>
    <IdleSettings>
      <StopOnIdleEnd>true</StopOnIdleEnd>
      <RestartOnIdle>true</RestartOnIdle>
    </IdleSettings>
    <AllowStartOnDemand>false</AllowStartOnDemand>
    <Enabled>true</Enabled>
    <RunOnlyIfIdle>true</RunOnlyIfIdle>
    <WakeToRun>false</WakeToRun>
    <Priority>9</Priority>
  </Settings>
  <Actions Context="DiskSpireUser">
    <Exec><Command>{command}</Command><Arguments>{ARG}</Arguments></Exec>
  </Actions>
</Task>"#))
}

// Task Scheduler is free to normalize PT60M to PT1H and PT1440M to P1D.
fn interval_matches(value: &str, minutes: u32) -> bool {
    let h = minutes / 60;
    let m = minutes % 60;
    value == format!("PT{minutes}M")
        || m == 0 && value == format!("PT{h}H")
        || value == format!("PT{h}H{m}M")
        || minutes == 1440 && value == "P1D"
}

fn get<T: Default>(read: impl FnOnce(*mut T) -> WinResult<()>) -> WinResult<T> {
    let mut value = T::default();
    read(&mut value)?;
    Ok(value)
}

fn service() -> WinResult<ITaskService> {
    let empty = VARIANT::default();
    unsafe {
        let service: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?;
        service.Connect(&empty, &empty, &empty, &empty)?;
        Ok(service)
    }
}

struct Registration {
    folder: ITaskFolder,
    name: BSTR,
    sid: String,
    task: Option<IRegisteredTask>,
}

impl Registration {
    fn query() -> WinResult<Self> {
        let sid = user_sid()?;
        let name = BSTR::from(format!("DiskSpire-History-{sid}"));
        let folder = unsafe { service()?.GetFolder(&BSTR::from("\\"))? };
        let task = match unsafe { folder.GetTask(&name) } {
            Ok(task) => Some(task),
            Err(e) if e.code() == ERROR_FILE_NOT_FOUND.to_hresult()
                || e.code() == ERROR_PATH_NOT_FOUND.to_hresult() => None,
            Err(e) => return Err(e),
        };
        Ok(Self { folder, name, sid, task })
    }
}

// A name collision is not permission to update or delete another task.
// Retain ownership across an EXE move so the old registration is removable.
fn owned_action(def: &ITaskDefinition, sid: &str) -> WinResult<Option<IExecAction>> {
    unsafe {
        let info = def.RegistrationInfo()?;
        let actions = def.Actions()?;
        let principal = def.Principal()?;
        if get(|p| info.Source(p))? != format!("{SOURCE}/{sid}")
            || !same_user(get(|p| principal.UserId(p))?, sid)
            || get(|p| principal.LogonType(p))? != TASK_LOGON_INTERACTIVE_TOKEN
            || get(|p| principal.RunLevel(p))? != TASK_RUNLEVEL_LUA
            || get(|p| actions.Count(p))? != 1 {
            return Ok(None);
        }
        let item = actions.get_Item(1)?;
        if get(|p| item.Type(p))? != TASK_ACTION_EXEC { return Ok(None) }
        let exec: IExecAction = item.cast()?;
        Ok((get(|p| exec.Arguments(p))? == ARG).then_some(exec))
    }
}

fn current(def: &ITaskDefinition, sid: &str, exe: &Path, minutes: u32) -> WinResult<bool> {
    let Some(exec) = owned_action(def, sid)? else {return Ok(false)};
    unsafe {
        let triggers = def.Triggers()?;
        if get(|p| exec.Path(p))? != exe.to_str().unwrap_or("")
            || get(|p| triggers.Count(p))? != 1 {return Ok(false)}
        let trigger = triggers.get_Item(1)?;
        let repetition = trigger.Repetition()?;
        let settings = def.Settings()?;
        let idle = settings.IdleSettings()?;
        Ok(get(|p| trigger.Type(p))? == TASK_TRIGGER_TIME
            && get(|p| trigger.Enabled(p))? == VARIANT_TRUE
            && interval_matches(&get(|p| repetition.Interval(p))?.to_string(), minutes)
            && get(|p| repetition.Duration(p))?.is_empty()
            && get(|p| trigger.EndBoundary(p))?.is_empty()
            && get(|p| settings.MultipleInstances(p))? == TASK_INSTANCES_IGNORE_NEW
            && get(|p| settings.DisallowStartIfOnBatteries(p))? == VARIANT_TRUE
            && get(|p| settings.StopIfGoingOnBatteries(p))? == VARIANT_TRUE
            && get(|p| settings.RunOnlyIfIdle(p))? == VARIANT_TRUE
            && get(|p| settings.WakeToRun(p))? == VARIANT_FALSE
            && get(|p| settings.Priority(p))? == 9
            && get(|p| settings.AllowDemandStart(p))? == VARIANT_FALSE
            && get(|p| settings.StartWhenAvailable(p))? == VARIANT_TRUE
            && get(|p| idle.StopOnIdleEnd(p))? == VARIANT_TRUE
            && get(|p| idle.RestartOnIdle(p))? == VARIANT_TRUE)
    }
}

pub(super) fn matches(interval_minutes: u32) -> Result<bool, String> {
    let _com = crate::shell::Com::init();
    let reg = Registration::query().map_err(|e|e.to_string())?;
    let Some(task) = reg.task else {return Ok(false)};
    let exe = std::env::current_exe().map_err(|e|e.to_string())?;
    if unsafe { task.Enabled() }.map_err(|e|e.to_string())? != VARIANT_TRUE {return Ok(false)}
    let def = unsafe { task.Definition() }.map_err(|e|e.to_string())?;
    current(&def, &reg.sid, &exe, interval_minutes).map_err(|e|e.to_string())
}

pub(super) fn set(interval_minutes: Option<u32>) -> Result<(), String> {
    let _com = crate::shell::Com::init();
    let reg = Registration::query().map_err(|e|e.to_string())?;
    let flags = if let Some(task) = reg.task {
        let def = unsafe { task.Definition() }.map_err(|e|e.to_string())?;
        if owned_action(&def,&reg.sid).map_err(|e|e.to_string())?.is_none() {
            return Err(tr!(Failed).into());
        }
        TASK_UPDATE
    } else {
        TASK_CREATE
    };
    if let Some(minutes) = interval_minutes {
        let exe = std::env::current_exe().map_err(|e|e.to_string())?;
        let boundary = first_run().map_err(|e|e.to_string())?;
        let xml = definition(&exe, &reg.sid, minutes, &boundary)?;
        let empty = VARIANT::default();
        let user = VARIANT::from(reg.sid.as_str());
        unsafe {
            reg.folder.RegisterTask(&reg.name, &BSTR::from(xml), flags.0,
                &user, &empty, TASK_LOGON_INTERACTIVE_TOKEN, &empty)
        }.map_err(|e|e.to_string())?;
    } else if flags == TASK_UPDATE {
        unsafe { reg.folder.DeleteTask(&reg.name, 0) }.map_err(|e|e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const SID: &str = "S-1-5-21-1-2-3-1001";
    const EXE: &str = r"D:\Test & Ölçüm\DiskSpire.exe";
    const WHEN: &str = "2030-01-02T03:04:05Z";

    #[test]
    fn registration_uses_one_idle_non_admin_action_without_a_shell() {
        for minutes in [15, 60, 83, 360, 1440] {
            let xml = definition(Path::new(EXE), SID, minutes, WHEN).unwrap();
            for tag in [
                r"<Command>D:\Test &amp; Ölçüm\DiskSpire.exe</Command>",
                "<Arguments>--scheduled-scan</Arguments>",
                "<LogonType>InteractiveToken</LogonType>", "<RunLevel>LeastPrivilege</RunLevel>",
                "<MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>",
                "<RunOnlyIfIdle>true</RunOnlyIfIdle>", "<StopOnIdleEnd>true</StopOnIdleEnd>",
                "<DisallowStartIfOnBatteries>true</DisallowStartIfOnBatteries>",
                "<StopIfGoingOnBatteries>true</StopIfGoingOnBatteries>",
                "<WakeToRun>false</WakeToRun>", "<StartWhenAvailable>true</StartWhenAvailable>",
            ] {assert!(xml.contains(tag), "{tag}");}
            assert_eq!(xml.matches("<Exec>").count(), 1);
            assert_eq!(xml.matches("<TimeTrigger>").count(), 1);
            assert!(!xml.contains("<Duration>"));
            assert!(xml.contains(&format!("<Interval>PT{minutes}M</Interval>")));
            assert!(xml.contains(&format!("<UserId>{SID}</UserId>")));
            assert!(xml.contains(&format!("<Source>{SOURCE}/{SID}</Source>")));
        }
    }

    #[test]
    fn invalid_targets_and_mismatched_cadences() {
        for path in [r"relative.exe", r"C:\%TEMP%\DiskSpire.exe"] {
            assert!(definition(Path::new(path), SID, 60, WHEN).is_err());
        }
        for i in [0,14,1441] {assert!(definition(Path::new(EXE), SID, i, WHEN).is_err());}
        assert!(interval_matches("PT1H",60) && interval_matches("PT6H",360));
        assert!(interval_matches("PT1H23M",83) && interval_matches("P1D",1440));
        assert!(!interval_matches("PT15M",60));
    }

    #[test]
    fn in_memory_task_definition_round_trip() {
        // NewTask parses definitions locally. Do not even connect to the
        // scheduler service, so this test runs under a restricted account.
        let _com = crate::shell::Com::init();
        let svc: ITaskService = unsafe {
            CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)
        }.unwrap();
        let sid = user_sid().unwrap();
        let task = unsafe { svc.NewTask(0) }.unwrap();
        let exe = Path::new(EXE);
        for minutes in [15, 60, 83, 360, 1440] {
            let xml = definition(exe, &sid, minutes, WHEN).unwrap();
            unsafe { task.SetXmlText(&BSTR::from(xml)) }.unwrap();
            assert!(current(&task,&sid,exe,minutes).unwrap(), "interval {minutes}");
        }
        assert!(!current(&task,&sid,exe,60).unwrap());
        assert!(!current(&task,&sid,Path::new(r"D:\Moved\DiskSpire.exe"),1440).unwrap());
        assert!(owned_action(&task,SID).unwrap().is_none());
        eprintln!("Windows Task Scheduler COM verified all five in-memory definitions, no tasks registered");
    }
}
