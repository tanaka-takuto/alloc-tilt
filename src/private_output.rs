use anyhow::{Context, Result, ensure};
use std::{fs::File, os::unix::fs::MetadataExt};

// Darwin can grant access through an inherited ACL despite mode 0600.
// Inspect the opened object before writing any private bytes.
#[cfg(target_os = "macos")]
pub(super) fn reject_acl(file: &File) -> Result<()> {
    use std::{ffi::c_void, os::fd::AsRawFd};
    unsafe extern "C" {
        fn acl_get_fd_np(fd: i32, kind: i32) -> *mut c_void;
        fn acl_free(acl: *mut c_void) -> i32;
    }
    const ACL_TYPE_EXTENDED: i32 = 0x100;
    // SAFETY: file owns the descriptor throughout the call. Darwin returns an
    // independent allocation or NULL with errno (ENOENT means no extended ACL).
    let acl = unsafe { acl_get_fd_np(file.as_raw_fd(), ACL_TYPE_EXTENDED) };
    if acl.is_null() {
        let error = std::io::Error::last_os_error();
        if error.kind() == std::io::ErrorKind::NotFound {
            return Ok(());
        }
        return Err(error).context("共有アクセス権を確認できません");
    }
    // SAFETY: the non-null allocation is released exactly once.
    unsafe {
        acl_free(acl);
    }
    anyhow::bail!("拡張アクセス権（ACL）が設定されています。共有していないフォルダを選んでください")
}
#[cfg(not(target_os = "macos"))]
pub(super) fn reject_acl(_: &File) -> Result<()> {
    Ok(())
}

/// Check mode and inherited ACLs before writing history or shell settings.
pub(super) fn private_output(file: &File) -> Result<()> {
    ensure!(
        file.metadata()?.mode() & 0o077 == 0,
        "所有者以外にアクセス権のある保存先は使えません"
    );
    reject_acl(file)
}
