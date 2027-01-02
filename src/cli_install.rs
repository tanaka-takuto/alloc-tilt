//! Only create startup files. Never source, append to or parse shell programs.
use anyhow::{Context, Result, ensure};
use rustix::fs::{self as unix, Access, AtFlags, OFlags, RenameFlags, XattrFlags};
use sha2::{Digest, Sha256};
use std::{
    env,
    fs::{self, File},
    io::{ErrorKind, Read, Write},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

const ATTRIBUTE: &str = "com.tanaka-takuto.alloc-tilt.cli-v1";
const EXECUTABLE: &str = "Alloc Tilt.app/Contents/MacOS/alloc-tilt";
const STARTUP: [&str; 4] = [".zshenv", ".zprofile", ".zshrc", ".zlogin"];
const LIMIT: u64 = 1024 * 1024;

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

fn read_profile(path: &Path, name: &'static str) -> Result<(Vec<u8>, Option<Owned>)> {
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
    let mut bytes = Vec::new();
    (&file).take(LIMIT + 1).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 == meta.len(),
        "読み込み中に変更されました"
    );
    let mut tag = [0; 32];
    let owned = if unix::fgetxattr(&file, ATTRIBUTE, &mut tag[..]).ok() == Some(tag.len())
        && stamp(&file, name, &bytes)? == tag
    {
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
    format!("# Alloc Tilt CLI\nif [[ -x '{quoted}/alloc-tilt' && :$PATH: != *:'{quoted}':* ]]; then\n  export PATH=\"$PATH\":'{quoted}'\nfi\n").into_bytes()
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
                        "~/{name} はリンクまたは読み取れない設定です。内容と権限を確認してください"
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

    pub fn apply(&self, remove: bool) -> Result<()> {
        self.change(&Environment::current()?, remove)
    }

    fn change(&self, env: &Environment, remove: bool) -> Result<()> {
        let home = File::open(&self.home)?;
        home.try_lock()?;
        ensure!(
            *self == env.inspect()?,
            "設定が変わりました。もう一度確認してください"
        );
        let dest = self.home.join(self.name);
        ensure!(
            if remove {
                self.managed()
            } else {
                self.problem.is_none()
            },
            "設定を変更できません"
        );
        if !remove && self.configured() {
            return Ok(());
        }
        let stage = tempfile::Builder::new()
            .prefix(".alloc-tilt-")
            .tempdir_in(&self.home)?;
        let next = stage.path().join("next");
        if !remove {
            let mut file = File::create_new(&next)?;
            let bytes = script(&self.directory);
            file.write_all(&bytes)?;
            unix::fsetxattr(
                &file,
                ATTRIBUTE,
                &stamp(&file, self.name, &bytes)?,
                XattrFlags::CREATE,
            )?;
            file.sync_all()?;
        }
        // Quarantine first, then verify the moved object. Never clean up an
        // unexpected file, even when a concurrent editor prevents restoration.
        if let Some(expected) = &self.owned {
            let stage = stage.keep();
            let old = stage.join("previous");
            let move_exclusive = |from: &Path, to: &Path| {
                unix::renameat_with(unix::CWD, from, unix::CWD, to, RenameFlags::NOREPLACE)
            };
            move_exclusive(&dest, &old)?;
            let result = (|| -> Result<()> {
                ensure!(
                    read_profile(&old, self.name)?.1.as_ref() == Some(expected),
                    "設定が差し替えられました"
                );
                if !remove {
                    move_exclusive(&next, &dest)?;
                }
                Ok(())
            })();
            if let Err(error) = result {
                move_exclusive(&old, &dest)
                    .with_context(|| format!("元の設定を {} に保管しました", old.display()))?;
                if !remove {
                    fs::remove_file(next)?;
                }
                fs::remove_dir(stage)?;
                return Err(error);
            }
            fs::remove_file(old)?;
            fs::remove_dir(stage)?;
        } else {
            unix::renameat_with(unix::CWD, &next, unix::CWD, &dest, RenameFlags::NOREPLACE)?;
        }
        let after = env.inspect()?;
        ensure!(
            if remove {
                !after.managed()
            } else {
                after.configured() && after.problem.is_none()
            },
            "変更後の状態を確認できません。再確認してください"
        );
        Ok(())
    }
}
