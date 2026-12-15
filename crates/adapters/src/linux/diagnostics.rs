use crate::ac::files::Directory;
use cm_domain::content::Problem;
use std::ffi::CString;
use std::fs::OpenOptions;
use std::io::Write;
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

pub fn save(path: &Path, report: &[u8]) -> Result<(), Problem> {
    let parent = Directory::root(path.parent().ok_or(Problem::UnsafePath)?)?;
    let name = path.file_name().ok_or(Problem::UnsafePath)?;
    let target = parent.path().join(name);
    let mut file = OpenOptions::new()
        .write(true)
        .custom_flags(libc::O_TMPFILE)
        .mode(0o600)
        .open(parent.path())
        .map_err(|_| Problem::Inaccessible)?;
    file.write_all(report)
        .and_then(|_| file.sync_all())
        .map_err(|_| Problem::Inaccessible)?;
    let source = CString::new(format!("/proc/self/fd/{}", file.as_raw_fd()))
        .map_err(|_| Problem::UnsafePath)?;
    let target = CString::new(target.as_os_str().as_bytes()).map_err(|_| Problem::UnsafePath)?;
    let result = unsafe {
        libc::linkat(
            libc::AT_FDCWD,
            source.as_ptr(),
            libc::AT_FDCWD,
            target.as_ptr(),
            libc::AT_SYMLINK_FOLLOW,
        )
    };
    if result != 0 {
        return Err(Problem::Inaccessible);
    }
    Ok(())
}
