//! Make Windows kill every service when ServerApp's process ends, however it ends.
//!
//! Normal quits already stop services cleanly (see `RunEvent::Exit` in lib.rs). But if the app is
//! killed in Task Manager, crashes, or is replaced by an installer, nothing in our code runs, and
//! MariaDB, Caddy and the rest would keep running with no window to stop them. A job object marked
//! "kill on close" fixes that: Windows closes our handle to it when the process dies and terminates
//! everything inside, including grandchildren such as Ollama's runners and php-cgi workers.
//!
//! Only the services go in the job, not the app itself, because `app.restart()` starts the new app
//! as a child of the old one and it must not be killed with it.

use std::process::Child;

#[cfg(windows)]
mod imp {
    use std::{os::windows::io::AsRawHandle, process::Child, sync::OnceLock};
    use windows_sys::Win32::{
        Foundation::HANDLE,
        System::JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        },
    };

    /// The job handle as an integer so it can live in a static. It is never closed on purpose:
    /// Windows closing it at process exit is what triggers the kill.
    static JOB: OnceLock<Option<isize>> = OnceLock::new();

    fn job() -> Option<HANDLE> {
        let handle = *JOB.get_or_init(|| unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if job.is_null() {
                return None;
            }
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let ok = SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const _,
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            );
            (ok != 0).then_some(job as isize)
        });
        handle.map(|h| h as HANDLE)
    }

    /// Best effort: if the job cannot be made, services still stop on a normal quit.
    pub fn add(child: &Child) -> bool {
        let Some(job) = job() else { return false };
        unsafe { AssignProcessToJobObject(job, child.as_raw_handle() as HANDLE) != 0 }
    }
}

/// Put a freshly spawned service in the kill-on-close job. Returns whether it worked.
#[cfg(windows)]
pub fn add(child: &Child) -> bool {
    imp::add(child)
}

#[cfg(not(windows))]
pub fn add(_child: &Child) -> bool {
    false
}

#[cfg(all(test, windows))]
mod tests {
    use std::{
        process::{Command, Stdio},
        thread,
        time::Duration,
    };

    fn alive(pid: u32) -> bool {
        let out = Command::new("tasklist").args(["/FI", &format!("PID eq {pid}"), "/NH"]).output().unwrap();
        String::from_utf8_lossy(&out.stdout).contains(&pid.to_string())
    }

    /// Runs only as the helper process of `service_dies_when_app_exits_abruptly`.
    #[test]
    fn parent_helper() {
        if std::env::var("SERVERAPP_JOB_HELPER").is_err() {
            return;
        }
        let child = Command::new("ping").args(["-n", "120", "127.0.0.1"]).stdout(Stdio::null()).spawn().unwrap();
        assert!(super::add(&child), "child could not be added to the job");
        println!("CHILD_PID={}", child.id());
        // Exit without any cleanup, like a crash or Task Manager kill.
        std::process::exit(0);
    }

    #[test]
    fn service_dies_when_app_exits_abruptly() {
        let out = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "job::tests::parent_helper", "--nocapture", "--test-threads=1"])
            .env("SERVERAPP_JOB_HELPER", "1")
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        // The test harness prints "test name ... " first, so the pid is not at the start of a line.
        let pid: u32 = text
            .split("CHILD_PID=")
            .nth(1)
            .map(|rest| rest.chars().take_while(char::is_ascii_digit).collect::<String>())
            .and_then(|digits| digits.parse().ok())
            .unwrap_or_else(|| panic!("helper printed no pid: {text}{}", String::from_utf8_lossy(&out.stderr)));
        // The helper has exited by now; Windows should have killed its child with it.
        for _ in 0..40 {
            if !alive(pid) {
                return;
            }
            thread::sleep(Duration::from_millis(100));
        }
        let _ = Command::new("taskkill").args(["/PID", &pid.to_string(), "/F"]).output();
        panic!("the service process {pid} survived its parent");
    }
}
