//! Child processes: hidden, attributed to a module, and guaranteed to die with the app.
use std::{
    collections::HashMap,
    os::windows::{io::AsRawHandle, process::CommandExt},
    path::Path,
    process::{Child, Command, Output, Stdio},
    sync::{Arc, Mutex, OnceLock},
};
use windows::Win32::{
    Foundation::HANDLE,
    System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    },
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const BELOW_NORMAL: u32 = 0x0000_4000;

fn children() -> &'static Mutex<HashMap<u32, &'static str>> {
    static C: OnceLock<Mutex<HashMap<u32, &'static str>>> = OnceLock::new();
    C.get_or_init(Default::default)
}

/// PID → owning module, for telemetry.
pub fn running() -> HashMap<u32, &'static str> {
    children().lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Raw handle value of a job object that kills its members when this process ends, even on a crash.
fn job() -> Option<isize> {
    static JOB: OnceLock<Option<isize>> = OnceLock::new();
    *JOB.get_or_init(|| unsafe {
        let job = CreateJobObjectW(None, None).ok()?;
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            &info as *const _ as *const _,
            std::mem::size_of_val(&info) as u32,
        )
        .ok()?;
        Some(job.0 as isize)
    })
}

/// A tracked child. Dropping it kills the process if it is still running.
pub struct Tracked(pub Child);

impl Drop for Tracked {
    fn drop(&mut self) {
        if matches!(self.0.try_wait(), Ok(None)) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
        children().lock().unwrap_or_else(|e| e.into_inner()).remove(&self.0.id());
    }
}

pub fn command(exe: &Path) -> Command {
    let mut c = Command::new(exe);
    c.stdin(Stdio::null()).creation_flags(CREATE_NO_WINDOW);
    c
}

/// Same, at lower priority so background media work never competes with a game.
pub fn background_command(exe: &Path) -> Command {
    let mut c = command(exe);
    c.creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL);
    c
}

pub fn spawn(cmd: &mut Command, module: &'static str) -> std::io::Result<Tracked> {
    let child = cmd.spawn()?;
    if let Some(job) = job() {
        unsafe {
            let _ = AssignProcessToJobObject(HANDLE(job as *mut _), HANDLE(child.as_raw_handle()));
        }
    }
    children().lock().unwrap_or_else(|e| e.into_inner()).insert(child.id(), module);
    Ok(Tracked(child))
}

/// Let Windows take back memory the program has not used lately. Anything it still needs returns on the next access.
/// Worth doing once for a long-running program that needed far more to start than it does to run.
pub fn release_unused_memory(child: &Child) {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::{Foundation::HANDLE, System::Threading::SetProcessWorkingSetSize};
    // Failing only means the memory stays where it is.
    let _ = unsafe { SetProcessWorkingSetSize(HANDLE(child.as_raw_handle()), usize::MAX, usize::MAX) };
}

/// Run to completion and collect output.
pub fn output(cmd: &mut Command, module: &'static str) -> std::io::Result<Output> {
    collect(spawn(cmd.stdout(Stdio::piped()).stderr(Stdio::piped()), module)?)
}

/// Same, with `input` written to the program's standard input.
pub fn output_from(cmd: &mut Command, module: &'static str, input: Vec<Arc<Vec<u8>>>) -> std::io::Result<Output> {
    use std::io::Write;
    let mut t = spawn(cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()), module)?;
    let mut stdin = t.0.stdin.take().expect("piped");
    // A write fails only if the program gave up, and then its exit status tells why.
    let writer = std::thread::spawn(move || input.iter().try_for_each(|part| stdin.write_all(part)));
    let out = collect(t);
    let _ = writer.join();
    out
}

fn collect(mut t: Tracked) -> std::io::Result<Output> {
    use std::io::Read;
    let mut err = t.0.stderr.take().expect("piped");
    let reader = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = err.read_to_end(&mut b);
        b
    });
    let mut stdout = Vec::new();
    t.0.stdout.take().expect("piped").read_to_end(&mut stdout)?;
    let status = t.0.wait()?;
    Ok(Output { status, stdout, stderr: reader.join().unwrap_or_default() })
}
