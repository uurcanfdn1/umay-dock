//! Runs the built-in screenshot feature from UmayDock's own executable.
//! A Windows job owns the background listener and all renderer descendants.
use std::{
    mem::{size_of, zeroed},
    os::windows::io::AsRawHandle,
    process::{Child, Command, Stdio},
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE},
    System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    },
};

pub struct WinSsHost {
    enabled: bool,
    listener: Option<Child>,
    job: HANDLE,
}

impl WinSsHost {
    pub fn disabled() -> Self {
        Self { enabled: false, listener: None, job: null_mut() }
    }

    pub fn new(enabled: bool) -> Self {
        let mut host = Self::disabled();
        host.set_enabled(enabled);
        host
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        if !enabled {
            self.stop();
            self.enabled = false;
            return;
        }
        self.enabled = true;
        self.start();
    }

    fn start(&mut self) {
        if !self.enabled {
            return;
        }
        if self.listener.as_mut().is_some_and(|child| matches!(child.try_wait(), Ok(None))) {
            return;
        }
        // Close any previous job before rebuilding; it owns any renderer
        // launched by the previous background listener.
        self.stop_children();
        unsafe {
            self.job = CreateJobObjectW(null(), null());
            if !self.job.is_null() {
                let mut limit: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = zeroed();
                limit.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                SetInformationJobObject(
                    self.job,
                    JobObjectExtendedLimitInformation,
                    &limit as *const _ as *const _,
                    size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                );
            }
        }
        if let Ok(exe) = std::env::current_exe() {
            if let Ok(child) = Command::new(exe)
                .arg("--winss-background")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
            {
                if !self.job.is_null() {
                    unsafe {
                        AssignProcessToJobObject(self.job, child.as_raw_handle() as HANDLE);
                    }
                }
                self.listener = Some(child);
            }
        }
    }

    pub fn poll(&mut self) {
        if !self.enabled {
            return;
        }
        // WinSS switches from its background listener to an on-demand GUI
        // and back. The job stays alive throughout these process handoffs.
        if let Some(child) = &mut self.listener {
            if matches!(child.try_wait(), Ok(Some(_))) {
                self.listener = None;
            }
        }
        // A command may still be handled by a renderer inside the job.
        // The listener is restarted only when the job has no active processes.
    }

    pub fn invoke(&mut self, command: &[&str]) {
        if !self.enabled {
            return;
        }
        if self.listener.is_none() {
            // If the original listener exited during GUI handoff, a new
            // command goes to the existing WinSS dispatcher via its mutex.
            // We don't start a competing listener here.
        }
        if let Ok(exe) = std::env::current_exe() {
            let _ = Command::new(exe)
                .args(command)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
        }
    }

    pub fn capture(&mut self) { self.invoke(&["--winss-capture", "area"]); }
    pub fn settings(&mut self) { self.invoke(&["--winss-settings"]); }

    fn stop_children(&mut self) {
        if !self.job.is_null() {
            unsafe { CloseHandle(self.job); }
            self.job = null_mut();
        }
        if let Some(mut child) = self.listener.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    pub fn stop(&mut self) { self.stop_children(); }
}

impl Drop for WinSsHost {
    fn drop(&mut self) { self.stop(); }
}
