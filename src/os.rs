//! What Unix and Windows do differently: private files, and handing the
//! process over to `claude`.

pub use imp::*;

#[cfg(unix)]
mod imp {
    use std::fs::{DirBuilder, OpenOptions};
    use std::io;
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
    use std::os::unix::process::CommandExt;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    pub fn private_dir() -> DirBuilder {
        let mut dir = DirBuilder::new();
        dir.mode(0o700);
        dir
    }

    pub fn private_file() -> OpenOptions {
        let mut file = OpenOptions::new();
        file.mode(0o600);
        file
    }

    /// This program itself, not a link to it.
    pub fn own_path() -> io::Result<PathBuf> {
        std::env::current_exe()?.canonicalize()
    }

    pub fn make_executable(path: &Path) -> io::Result<()> {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
    }

    pub fn is_executable(path: &Path) -> bool {
        path.metadata()
            .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    }

    pub fn others_can_read(path: &Path) -> bool {
        path.metadata()
            .is_ok_and(|m| m.permissions().mode() & 0o077 != 0)
    }

    /// Ctrl-C in the terminal is for claude alone.
    pub fn detach_from_terminal(cmd: &mut Command) {
        cmd.process_group(0);
    }

    /// Becomes `cmd` under the same process ID, so that signals and job control
    /// reach it directly. Returns only on failure.
    pub fn hand_over(cmd: &mut Command) -> io::Error {
        cmd.exec()
    }
}

#[cfg(windows)]
mod imp {
    use std::fs::{DirBuilder, OpenOptions};
    use std::io;
    use std::os::windows::io::AsRawHandle;
    use std::os::windows::process::CommandExt;
    use std::path::{Path, PathBuf};
    use std::process::{Child, Command};
    use windows_sys::Win32::System::Console::{
        CTRL_BREAK_EVENT, CTRL_C_EVENT, SetConsoleCtrlHandler,
    };
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JobObjectExtendedLimitInformation, SetInformationJobObject,
    };
    use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

    /// The user's folder is closed to other users already.
    pub fn private_dir() -> DirBuilder {
        DirBuilder::new()
    }

    pub fn private_file() -> OpenOptions {
        OpenOptions::new()
    }

    /// As it is: `canonicalize` would show the user a path with `\\?\` in front.
    pub fn own_path() -> io::Result<PathBuf> {
        std::env::current_exe()
    }

    pub fn make_executable(_: &Path) -> io::Result<()> {
        Ok(())
    }

    pub fn is_executable(path: &Path) -> bool {
        path.is_file()
    }

    pub fn others_can_read(_: &Path) -> bool {
        false
    }

    /// Without this console, it gets no Ctrl-C from it either.
    pub fn detach_from_terminal(cmd: &mut Command) {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    /// Windows cannot turn one program into another. This one stays behind
    /// `cmd`, on the same console and handles, and ends with its exit code.
    /// Returns only on failure.
    pub fn hand_over(cmd: &mut Command) -> io::Error {
        // Unlike an ignored Ctrl-C, a handler is not inherited by claude.
        unsafe { SetConsoleCtrlHandler(Some(leave_to_claude), 1) };
        let status = cmd.spawn().and_then(|mut claude| {
            end_together(&claude);
            claude.wait()
        });
        match status {
            Ok(status) => std::process::exit(status.code().unwrap_or(1)),
            Err(e) => e,
        }
    }

    unsafe extern "system" fn leave_to_claude(event: u32) -> i32 {
        i32::from([CTRL_C_EVENT, CTRL_BREAK_EVENT].contains(&event))
    }

    /// Ends claude when this process is killed. What claude starts is not
    /// included, as some of it is meant to outlive a session.
    fn end_together(claude: &Child) {
        unsafe {
            // Never closed here: the system does it when this process ends.
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags =
                JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK;
            SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                size_of_val(&limits) as u32,
            );
            AssignProcessToJobObject(job, claude.as_raw_handle());
        }
    }
}
