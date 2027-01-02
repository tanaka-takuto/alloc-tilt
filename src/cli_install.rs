//! Only create startup files. Never source, append to or parse shell programs.
#[path = "private_output.rs"]
mod permissions;
use anyhow::{Context, Result, ensure};
use rustix::fs::{self as unix, Access, AtFlags, OFlags, RenameFlags, XattrFlags};
use sha2::{Digest, Sha256};
use std::{
    env,
    fs::{self, File},
    io::{ErrorKind, Read, Write},
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
};

const ATTRIBUTE: &str = "com.tanaka-takuto.alloc-tilt.cli-v1";
const EXECUTABLE: &str = "Alloc Tilt.app/Contents/MacOS/alloc-tilt";
const STARTUP: [&str; 4] = [".zshenv", ".zprofile", ".zshrc", ".zlogin"];
const LIMIT: u64 = 1024 * 1024;

fn private_output(file: &File) -> Result<()> {
    permissions::private_output(file).map_err(|_|anyhow::anyhow!(
        "ホーム内の CLI 設定を保護できません。アクセス権と拡張アクセス権（ACL）を確認してください"
    ))
}

// Only for the descriptor we just created with O_EXCL. Never change the
// permissions of existing settings, the home directory, or a reopened path.
fn check_new_file(file: &File) -> Result<()> {
    let Err(problem) = private_output(file) else {
        return Ok(());
    };
    file.set_permissions(fs::Permissions::from_mode(0o000))?;
    #[cfg(target_os = "macos")]
    {
        use std::{ffi::c_void, os::fd::AsRawFd};
        unsafe extern "C" {
            fn acl_init(count: i32) -> *mut c_void;
            fn acl_set_fd_np(fd: i32, acl: *mut c_void, kind: i32) -> i32;
            fn acl_free(acl: *mut c_void) -> i32;
        }
        const ACL_TYPE_EXTENDED: i32 = 0x100;
        // SAFETY: acl_init allocates an empty ACL. Keep it and the owned
        // descriptor alive through acl_set_fd_np and release it exactly once.
        let empty = unsafe { acl_init(0) };
        if empty.is_null() {
            return Err(std::io::Error::last_os_error()).context("新規設定の ACL を保護できません");
        }
        let result = unsafe { acl_set_fd_np(file.as_raw_fd(), empty, ACL_TYPE_EXTENDED) };
        let error = std::io::Error::last_os_error();
        unsafe {
            acl_free(empty);
        }
        if result != 0 {
            return Err(error).context("新規設定の ACL を保護できません");
        }
    }
    Err(problem)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Owned {
    name: &'static str,
    contents: Vec<u8>,
    stamp: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    home: PathBuf,
    pub name: &'static str,
    pub directory: String,
    owned: Option<Owned>,
    pub problem: Option<String>,
}

fn exists(path: &Path) -> Result<bool> {
    match path.symlink_metadata() {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}

// Bind the ownership tag to this file, its role and its exact, unedited bytes.
// A copied file (even with extended attributes) is not ours.
fn stamp(file: &File, name: &str, bytes: &[u8]) -> Result<Vec<u8>> {
    let meta = file.metadata()?;
    Ok(Sha256::new()
        .chain_update(meta.dev().to_le_bytes())
        .chain_update(meta.ino().to_le_bytes())
        .chain_update(name)
        .chain_update(bytes)
        .finalize()
        .to_vec())
}

fn open_profile(path: &Path) -> Result<File> {
    let file = File::from(unix::open(
        path,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        unix::Mode::empty(),
    )?);
    let meta = file.metadata()?;
    ensure!(
        meta.is_file() && meta.nlink() == 1 && meta.len() <= LIMIT,
        "通常の設定ファイルではありません"
    );
    Ok(file)
}

fn read_profile(path: &Path, name: &'static str) -> Result<(Vec<u8>, Option<Owned>)> {
    let file = open_profile(path)?;
    let meta = file.metadata()?;
    let mut bytes = Vec::new();
    (&file).take(LIMIT + 1).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 == meta.len(),
        "読み込み中に変更されました"
    );
    let mut tag = [0; 32];
    let owned = if meta.mode() & 0o777 == 0o600
        && unix::fgetxattr(&file, ATTRIBUTE, &mut tag[..]).ok() == Some(tag.len())
        && stamp(&file, name, &bytes)? == tag
    {
        private_output(&file)?;
        Some(Owned {
            name,
            contents: bytes.clone(),
            stamp: tag.to_vec(),
        })
    } else {
        None
    };
    Ok((bytes, owned))
}

fn script(directory: &str) -> Vec<u8> {
    let quoted = directory.replace('\'', "'\\''");
    // :A resolves symlinks. Sparkle itself is a link within its framework.
    format!(
        r#"# Alloc Tilt CLI
() {{
  local bin='{quoted}'
  local exe="$bin/alloc-tilt" plist="${{bin:h}}/Info.plist"
  local framework="${{bin:h}}/Frameworks/Sparkle.framework"
  local lib="$framework/Sparkle"
  if [[ -f $exe && -x $exe && ${{exe:A}} == "$exe" &&
        -f $plist && -r $plist && ${{plist:A}} == "$plist" &&
        -f $lib && -r $lib && ${{lib:A}} == "$framework/"* &&
        -n $PATH && ":${{PATH}}:" != *:"$bin":* ]]; then
    export PATH="$PATH:$bin"
  fi
}}
"#
    )
    .into_bytes()
}

struct Environment {
    home: PathBuf,
    exe: PathBuf,
    applications: PathBuf,
    paths: Vec<PathBuf>,
    custom_zdotdir: bool,
}

impl Environment {
    fn current() -> Result<Self> {
        let home = env::home_dir().context("ホームフォルダが見つかりません")?;
        Ok(Self {
            custom_zdotdir: env::var_os("ZDOTDIR").is_some_and(|p| Path::new(&p) != home),
            paths: env::split_paths(&env::var_os("PATH").unwrap_or_default())
                .chain([home.join("bin"), home.join(".local/bin")])
                .chain(
                    [
                        "/usr/local/bin",
                        "/usr/bin",
                        "/bin",
                        "/usr/sbin",
                        "/sbin",
                        "/opt/homebrew/bin",
                    ]
                    .map(PathBuf::from),
                )
                .collect(),
            home,
            exe: env::current_exe()?,
            applications: "/Applications".into(),
        })
    }

    fn validate(&self) -> Result<()> {
        ensure!(
            !self.custom_zdotdir,
            "ZDOTDIR がホーム以外に設定されています"
        );
        let exe = &self.exe;
        ensure!(
            (*exe == self.applications.join(EXECUTABLE)
                || *exe == self.home.join("Applications").join(EXECUTABLE))
                && exe.canonicalize()? == *exe
                && exe.is_file()
                && unix::accessat(unix::CWD, exe, Access::EXEC_OK, AtFlags::empty()).is_ok(),
            "Alloc Tilt.app を /Applications または ~/Applications に移して開き直してください"
        );
        for path in &self.paths {
            let other = path.join("alloc-tilt");
            if other != *exe && exists(&other)? {
                anyhow::bail!(
                    "同名のコマンドがあります。{} を確認してください",
                    other.display()
                );
            }
        }
        let contents = exe
            .parent()
            .and_then(Path::parent)
            .context("アプリの配置を確認してください")?;
        let plist = contents.join("Info.plist");
        let framework = contents.join("Frameworks/Sparkle.framework");
        let lib = framework.join("Sparkle");
        ensure!(
            plist.is_file()
                && plist.canonicalize()? == plist
                && lib.is_file()
                && lib.canonicalize()?.starts_with(&framework)
                && unix::accessat(unix::CWD, &lib, Access::READ_OK, AtFlags::empty()).is_ok()
                && unix::accessat(unix::CWD, &plist, Access::READ_OK, AtFlags::empty()).is_ok(),
            "配布版の構成が不完全です。アプリを入れ直してください"
        );
        Ok(())
    }

    fn inspect(&self) -> Result<Plan> {
        ensure!(
            self.home.is_absolute() && self.home.canonicalize()? == self.home && self.home.is_dir(),
            "ホームフォルダの場所を確認してください"
        );
        let mut owned = None;
        let mut available = None;
        let mut problem = self.validate().err().map(|e| e.to_string());
        for name in STARTUP {
            let path = self.home.join(name);
            if exists(&self.home.join(format!("{name}.zwc")))? {
                problem = Some(format!("~/{name}.zwc があるため起動設定を確認できません"));
            }
            if !exists(&path)? {
                if matches!(name, ".zshrc" | ".zlogin") && available.is_none() {
                    available = Some(name);
                }
                continue;
            }
            match read_profile(&path, name) {
                Ok((_, Some(record))) if matches!(name, ".zshrc" | ".zlogin") => {
                    ensure!(owned.replace(record).is_none(), "CLI の設定が複数あります");
                }
                Ok((bytes, _)) => {
                    let text = String::from_utf8_lossy(&bytes).to_ascii_lowercase();
                    if [
                        "alloc-tilt",
                        "alloc tilt",
                        "zdotdir",
                        "no_rcs",
                        "norcs",
                        "unsetopt rcs",
                    ]
                    .iter()
                    .any(|s| text.contains(s))
                    {
                        problem = Some(format!(
                            "~/{name} に競合する可能性のある設定があります。内容を確認してください"
                        ));
                    }
                }
                Err(_) => {
                    problem = Some(format!(
                        "~/{name} の安全を確認できません。リンク、読み取り権限、拡張アクセス権（ACL）を確認してください"
                    ))
                }
            }
        }
        let name = owned.as_ref().map(|r| r.name).or(available);
        if name.is_none() && problem.is_none() {
            problem = Some("~/.zshrc と ~/.zlogin は使用中です。既存の設定は変更できません".into());
        }
        let directory = self
            .exe
            .parent()
            .context("アプリの場所が不明です")?
            .to_str()
            .context("パスを表示できません")?
            .to_owned();
        if directory.contains(':') || directory.chars().any(char::is_control) {
            problem = Some("PATH に追加できない文字が含まれています".into());
        }
        Ok(Plan {
            home: self.home.clone(),
            name: name.unwrap_or(".zshrc"),
            directory,
            owned,
            problem,
        })
    }
}

pub fn inspect() -> Result<Plan> {
    Environment::current()?.inspect()
}

impl Plan {
    pub fn managed(&self) -> bool {
        self.owned.is_some()
    }
    pub fn configured(&self) -> bool {
        self.owned
            .as_ref()
            .is_some_and(|o| o.contents == script(&self.directory))
    }

    pub fn apply(&self, remove: bool) -> Result<Option<PathBuf>> {
        self.change(remove, |_, _| {})
    }

    pub(super) fn change(
        &self,
        remove: bool,
        on_publish: impl Fn(&Path, bool),
    ) -> Result<Option<PathBuf>> {
        let env = Environment::current()?;
        let home = File::open(&self.home)?;
        home.try_lock()?;
        ensure!(
            *self == env.inspect()?,
            "設定が変わりました。もう一度確認してください"
        );
        ensure!(
            if remove {
                self.managed()
            } else {
                self.problem.is_none()
            },
            "設定を変更できません"
        );
        if !remove && self.configured() {
            return Ok(None);
        }
        if !remove {
            // Probe in the same parent as the startup file. A file-only ACL
            // may not be inherited in the same way inside a subdirectory.
            let probe = tempfile::tempfile_in(&self.home)?;
            private_output(&probe)?;
            unix::fsetxattr(&probe, ATTRIBUTE, &[0; 32], XattrFlags::CREATE)
                .context("ホームで拡張属性を保存できません")?;
        }

        // Never recursively clean a staging directory. It may contain a file
        // moved by another editor, including writes through a still-open fd.
        let stage = tempfile::Builder::new()
            .prefix(".alloc-tilt-")
            .permissions(fs::Permissions::from_mode(0o700))
            .tempdir_in(&self.home)?
            .keep();
        let result = self
            .publish(&home, &stage, remove, on_publish)
            .with_context(|| {
                format!(
                    "変更を完了できません。~/{} と作業先を確認してください。{}",
                    self.name,
                    stage.display()
                )
            })?;
        if result.is_none() {
            fs::remove_dir(&stage)?;
        }
        let after = env.inspect()?;
        ensure!(
            if remove {
                !exists(&self.home.join(self.name))? && !after.managed()
            } else {
                after.configured() && after.problem.is_none()
            },
            "変更後の状態を確認できません。~/{} を確認してください。{}",
            self.name,
            result.as_ref().map_or_else(String::new, |p| format!(
                "元の設定の退避先は {} です",
                p.display()
            ))
        );
        Ok(result)
    }

    fn publish(
        &self,
        home: &File,
        stage: &Path,
        remove: bool,
        on_publish: impl Fn(&Path, bool),
    ) -> Result<Option<PathBuf>> {
        let dest = self.home.join(self.name);
        let old = stage.join("previous");
        let move_exclusive = |from: &Path, to: &Path| {
            unix::renameat_with(unix::CWD, from, unix::CWD, to, RenameFlags::NOREPLACE)
        };
        private_output(&File::open(stage)?)?;
        if self.managed() {
            move_exclusive(&dest, &old)?;
        }
        let create = || -> Result<Option<File>> {
            if self.managed() {
                ensure!(
                    read_profile(&old, self.name)?.1 == self.owned,
                    "元の設定が差し替えられました"
                );
            }
            if remove {
                return Ok(None);
            }
            on_publish(&dest, false);
            // Pin ownership at creation. O_EXCL also rejects dangling links.
            // A new shell must never read a partially written startup file.
            let fd = unix::openat(
                home,
                self.name,
                OFlags::CREATE
                    | OFlags::EXCL
                    | OFlags::NOFOLLOW
                    | OFlags::CLOEXEC
                    | OFlags::WRONLY
                    | OFlags::APPEND,
                unix::Mode::empty(),
            )
            .context("設定ファイルを新規作成できません")?;
            Ok(Some(fd.into()))
        };
        let mut file = match create() {
            Ok(None) => return Ok(Some(old)),
            Ok(Some(file)) => file,
            Err(error) => {
                if self.managed() {
                    move_exclusive(&old, &dest)
                        .with_context(|| format!("元の設定を {} に保管しました", old.display()))?;
                }
                return Err(error);
            }
        };
        // After creation, only touch the original descriptor. A concurrent
        // editor's save (including a copy with our xattr) must stay in place.
        // The parent's inheritance rules can change after the probe.
        check_new_file(&file)?;
        let contents = script(&self.directory);
        let stamp = stamp(&file, self.name, &contents)?;
        file.write_all(&contents)?;
        // Darwin requires owner write permission for fsetxattr. Keep the
        // script unreadable until both data and ownership have been synced.
        file.set_permissions(fs::Permissions::from_mode(0o200))?;
        unix::fsetxattr(&file, ATTRIBUTE, &stamp, XattrFlags::CREATE)?;
        file.sync_all()?;
        check_new_file(&file)?;
        file.set_permissions(fs::Permissions::from_mode(0o600))?;
        on_publish(&dest, true);
        let expected = Owned {
            name: self.name,
            contents,
            stamp,
        };
        ensure!(
            read_profile(&dest, self.name)?.1 == Some(expected),
            "作成後に設定が変更されました。現在のファイルを残しました"
        );
        Ok(self.managed().then_some(old))
    }
}
