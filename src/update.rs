// Called only from the GPUI main thread. No form data crosses this boundary.
#[cfg(sparkle)]
unsafe extern "C" {
    fn alloc_start_updates();
    fn alloc_check_updates() -> bool;
    fn alloc_protect_draft(dirty: bool);
}

pub fn start() {
    #[cfg(sparkle)]
    unsafe {
        alloc_start_updates()
    }
}

pub fn protect_draft(_dirty: bool) {
    #[cfg(sparkle)]
    unsafe {
        alloc_protect_draft(_dirty)
    }
}

pub fn check() -> anyhow::Result<()> {
    #[cfg(sparkle)]
    anyhow::ensure!(
        unsafe { alloc_check_updates() },
        "確認中です。しばらくしてから再度お試しください。"
    );
    #[cfg(not(sparkle))]
    anyhow::bail!("開発版では更新できません。GitHub Releases を確認してください。");
    #[cfg(sparkle)]
    Ok(())
}
