use super::*;
use std::path::Path;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Location {
    demo: bool,
    generation: usize,
    path: PathBuf,
    count: usize,
    head: Option<String>,
    created: i128,
}

// Keep the application directory locked only for one CLI command or GUI operation.
// A GUI never retains this handle while the user edits or selects a folder.
pub struct Store {
    base: Directory,
    active: Directory,
    demo: bool,
    generation: usize,
    location: Option<Location>,
}
const MARKER: &str = ".alloc-tilt";
fn mode(demo: bool) -> &'static str {
    if demo { "demo" } else { "portfolio" }
}

impl Directory {
    fn existing(path: PathBuf) -> Result<Self> {
        ensure!(
            path.is_absolute() && path.canonicalize()? == path,
            "絶対パスを指定してください。リンクは使えません"
        );
        let dir = Self(
            path.clone(),
            openat(
                rustix::fs::CWD,
                &path,
                READ | OFlags::DIRECTORY,
                Mode::empty(),
            )?
            .into(),
        );
        dir.check_location()?;
        Ok(dir)
    }
    fn read_setting(&self, name: &str) -> Result<Vec<u8>> {
        use std::io::Read;
        let f = File::from(openat(&self.1, name, READ, Mode::empty())?);
        let meta = f.metadata()?;
        ensure!(
            meta.is_file() && meta.nlink() == 1 && meta.len() < 65536,
            "保存先の設定が不正です"
        );
        let mut bytes = vec![];
        (&f).take(65536).read_to_end(&mut bytes)?;
        self.verify_temp(&f, name, &bytes)?;
        Ok(bytes)
    }
    fn publish(&self, name: &str, bytes: &[u8]) -> Result<()> {
        self.check_location()?;
        let tmp = format!(
            ".tmp-{}-{}",
            std::process::id(),
            OffsetDateTime::now_utc().unix_timestamp_nanos()
        );
        let mut f = File::from(openat(
            &self.1,
            tmp.as_str(),
            OFlags::CREATE | OFlags::EXCL | OFlags::WRONLY | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
        )?);
        private_output(&f)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        self.verify_temp(&f, &tmp, bytes)?;
        self.check_location()?;
        renameat_with(&self.1, tmp.as_str(), &self.1, name, RenameFlags::NOREPLACE)?;
        self.1.sync_all()?;
        Ok(())
    }
}
impl Store {
    pub fn open(demo: bool) -> Result<Self> {
        Self::at(Directory::base()?, demo)
    }
    fn settings(base: &Directory, demo: bool) -> Result<Vec<String>> {
        base.check_location()?;
        let name = mode(demo);
        let prefix = format!("{name}-location-");
        let mut files: Vec<_> = base
            .names()?
            .into_iter()
            .filter(|p| p.starts_with(&prefix))
            .collect();
        files.sort();
        for (n, file) in files.iter().enumerate() {
            ensure!(
                *file == format!("{prefix}{:012}", n + 1),
                "保存先の設定が欠落しています"
            );
        }
        // Receipts prevent silently resuming an older copy after a settings file is lost.
        let receipt = format!("{name}-receipt-");
        for file in base
            .names()?
            .into_iter()
            .filter(|f| f.starts_with(&receipt))
        {
            let index = file[receipt.len()..]
                .parse::<usize>()
                .context("保存先の世代が不正です")?;
            ensure!(
                index > 0 && index <= files.len() && file == format!("{receipt}{index:012}"),
                "保存先の設定が欠落しています"
            );
        }
        Ok(files)
    }
    fn at(base: Directory, demo: bool) -> Result<Self> {
        base.1.lock()?;
        let name = mode(demo);
        let files = Self::settings(&base, demo)?;
        let generation = files.len();
        let (active, location) = if let Some(file) = files.last() {
            let bytes = base.read_setting(file)?;
            let loc: Location =
                serde_json::from_slice(&bytes).context("保存先の設定が壊れています")?;
            ensure!(
                loc.demo == demo
                    && loc.generation == generation
                    && loc.path.ends_with(Self::folder(demo)),
                "保存先の種類が一致しません"
            );
            let dir = Directory::existing(loc.path.clone())
                .context("指定した保存先を開けません。接続と権限を確認してください")?;
            ensure!(
                dir.read_setting(MARKER)? == bytes,
                "保存先の識別情報が一致しません"
            );
            (dir, Some(loc))
        } else {
            if let Err(e) = mkdirat(&base.1, name, Mode::RWXU)
                && e != rustix::io::Errno::EXIST
            {
                return Err(e.into());
            }
            (
                Directory::existing(base.0.join(name))
                    .context("履歴フォルダが開けません。シンボリックリンクは使用できません")?,
                None,
            )
        };
        let store = Self {
            base,
            active,
            demo,
            generation,
            location,
        };
        store.verify_location()?;
        if generation > 0 {
            let receipt = format!("{name}-receipt-{generation:012}");
            if !store.base.names()?.contains(&receipt) {
                // Interrupted after publishing location. Do not permit a single
                // append until both the copy and the recovery receipt are durable.
                store.load()?;
                store
                    .base
                    .publish(&receipt, b"committed")
                    .context("切替の完了を記録できません。設定の権限を確認してください")?;
            }
            ensure!(
                store.base.read_setting(&receipt)? == b"committed",
                "保存先の完了記録が破損しています"
            );
        }
        Ok(store)
    }
    pub fn folder(demo: bool) -> &'static str {
        if demo {
            "Alloc Tilt Demo"
        } else {
            "Alloc Tilt Portfolio"
        }
    }
    pub fn path(&self) -> &Path {
        &self.active.0
    }
    fn verify_location(&self) -> Result<()> {
        let files = Self::settings(&self.base, self.demo)?;
        ensure!(
            files.len() == self.generation,
            "保存先が変わりました。再読み込みしてください"
        );
        self.active.check_location()?;
        if let Some(loc) = &self.location {
            let bytes = serde_json::to_vec(loc)?;
            ensure!(
                self.base.read_setting(&files[self.generation - 1])? == bytes
                    && self.active.read_setting(MARKER)? == bytes,
                "保存先が変更されました"
            );
        } else {
            ensure!(
                matches!(self.path().join(MARKER).symlink_metadata(),Err(e) if e.kind()==std::io::ErrorKind::NotFound),
                "別の保存先が混在しています"
            );
        }
        Ok(())
    }
    pub fn load(&self) -> Result<Vec<Entry>> {
        self.verify_location()?;
        let entries = self.active.load()?;
        if let Some(loc) = &self.location {
            ensure!(
                entries.len() >= loc.count
                    && loc.count.checked_sub(1).map(|n| &entries[n].checksum) == loc.head.as_ref(),
                "移行時の履歴が欠落または変更されています"
            );
        }
        Ok(entries)
    }
    pub fn save(&self, expected: Option<&Entry>, input: Input) -> Result<Entry> {
        self.load()?;
        if self.location.is_some() {
            private_output(&self.active.1)?;
        }
        self.active.save(expected, input)
    }
    pub fn relocate(self, parent: &Path, expected: &[Entry]) -> Result<PathBuf> {
        let parent = Directory::existing(parent.to_owned())?;
        ensure!(!parent.0.starts_with(&self.base.0) && parent.0.ancestors().all(|p|matches!(p.join(MARKER).symlink_metadata(),Err(e) if e.kind()==std::io::ErrorKind::NotFound)),"既存の保存先の外を選んでください");
        let entries = self.load()?;
        ensure!(
            entries == expected,
            "履歴が変わりました。再読み込みしてください"
        );
        let child = Self::folder(self.demo);
        mkdirat(&parent.1, child, Mode::RWXU)
            .context("専用フォルダを新規作成できません。既存名と権限を確認してください")?;
        parent.check_location()?;
        let dest = Directory::existing(parent.0.join(child))?;
        private_output(&dest.1)?;
        let generation = self.generation + 1;
        let bytes = serde_json::to_vec(&Location {
            demo: self.demo,
            generation,
            path: dest.0.clone(),
            count: entries.len(),
            head: entries.last().map(|e| e.checksum.clone()),
            created: OffsetDateTime::now_utc().unix_timestamp_nanos(),
        })?;
        dest.publish(MARKER, &bytes)?;
        for e in &entries {
            dest.publish(
                &format!("{:012}.json", e.snapshot.revision),
                &serde_json::to_vec_pretty(e)?,
            )?;
        }
        parent.1.sync_all()?;
        ensure!(
            dest.load()? == entries
                && dest.read_setting(MARKER)? == bytes
                && self.load()? == entries,
            "移行内容が一致しません"
        );
        self.base
            .publish(
                &format!("{}-location-{generation:012}", mode(self.demo)),
                &bytes,
            )
            .context("切替結果を確認できません。再読み込みしてください")?;
        self.base
            .publish(
                &format!("{}-receipt-{generation:012}", mode(self.demo)),
                b"committed",
            )
            .context("切替後の確認が必要です。再読み込みしてください")?;
        ensure!(
            dest.load()? == entries && dest.read_setting(MARKER)? == bytes,
            "切替後の照合に失敗しました。再読み込みしてください"
        );
        Ok(dest.0)
    }
}

#[test]
fn switch_and_reopen() {
    let temp = tempfile::tempdir().unwrap();
    let parent = temp.path().canonicalize().unwrap();
    let base = parent.join("base");
    std::fs::create_dir(&base).unwrap();
    let open = |demo| Store::at(Directory::existing(base.clone()).unwrap(), demo);
    let s = open(true).unwrap();
    let e = s.save(None, sample()).unwrap();
    assert!(s.relocate(&parent, &[]).is_err());
    let s = open(true).unwrap();
    let old = s.path().to_owned();
    let path = s.relocate(&parent, std::slice::from_ref(&e)).unwrap();
    assert!(open(false).unwrap().load().unwrap().is_empty());
    let receipt = base.join("demo-receipt-000000000001");
    std::fs::rename(&receipt, base.join("interrupted")).unwrap();
    let s = open(true).unwrap();
    assert_eq!(std::fs::read(&receipt).unwrap(), b"committed");
    assert_eq!(s.path(), path);
    assert!(s.relocate(&parent, std::slice::from_ref(&e)).is_err());
    let s = open(true).unwrap();
    s.save(Some(&e), sample()).unwrap();
    drop(s);
    assert_eq!(open(true).unwrap().load().unwrap().len(), 2);
    assert_eq!(Directory::existing(old).unwrap().load().unwrap(), [e]);
    let config = base.join("demo-location-000000000001");
    let contents = std::fs::read(&config).unwrap();
    std::fs::rename(&config, base.join("missing")).unwrap();
    assert!(open(true).is_err());
    std::fs::write(&config, "bad").unwrap();
    assert!(open(true).is_err());
    std::fs::write(&config, contents).unwrap();
    assert_eq!(open(true).unwrap().load().unwrap().len(), 2);
    std::fs::write(path.join(MARKER), "bad").unwrap();
    assert!(open(true).is_err());
}

#[test]
fn refuse_collisions_links_git_and_corrupt_source() {
    use std::os::unix::fs::symlink;
    let temp = tempfile::tempdir().unwrap();
    let parent = temp.path().canonicalize().unwrap();
    let base = parent.join("base");
    std::fs::create_dir(&base).unwrap();
    let open = || Store::at(Directory::existing(base.clone()).unwrap(), false).unwrap();
    let old = open().path().to_owned();
    let e = open().save(None, sample()).unwrap();
    let switch = |p: &Path| open().relocate(p, std::slice::from_ref(&e));
    let child = parent.join(Store::folder(false));
    std::fs::write(&child, b"keep").unwrap();
    assert!(switch(&parent).is_err());
    assert_eq!(std::fs::read(&child).unwrap(), b"keep");
    assert!(switch(&old).is_err());
    let other = parent.join("other");
    std::fs::create_dir(&other).unwrap();
    symlink(&other, parent.join("alias")).unwrap();
    assert!(switch(&parent.join("alias")).is_err());
    std::fs::create_dir(other.join(".git")).unwrap();
    assert!(switch(&other).is_err());
    let empty = parent.join("empty");
    std::fs::create_dir(&empty).unwrap();
    std::fs::write(old.join("000000000001.json"), b"bad").unwrap();
    assert!(switch(&empty).is_err());
    assert!(std::fs::read_dir(&empty).unwrap().next().is_none());
    assert_eq!(open().path(), old);
}

#[cfg(all(test, target_os = "macos"))]
#[test]
fn acl_inheritance_blocks_copy_and_append() {
    use std::process::Command;
    let temp = tempfile::tempdir().unwrap();
    let parent = temp.path().canonicalize().unwrap();
    let base = parent.join("base");
    let shared = parent.join("shared");
    std::fs::create_dir(&base).unwrap();
    std::fs::create_dir(&shared).unwrap();
    let share = |path: &Path| {
        assert!(Command::new("/bin/chmod").args(["+a","group:everyone allow list,search,read,readattr,readextattr,readsecurity,file_inherit,directory_inherit"]).arg(path).status().unwrap().success())
    };
    let open = || Store::at(Directory::existing(base.clone()).unwrap(), true).unwrap();
    let first = open().save(None, sample()).unwrap();
    share(&shared);
    assert!(
        open()
            .relocate(&shared, std::slice::from_ref(&first))
            .is_err()
    );
    assert!(
        std::fs::read_dir(shared.join(Store::folder(true)))
            .unwrap()
            .next()
            .is_none()
    );
    let dest = open()
        .relocate(&parent.join(""), std::slice::from_ref(&first))
        .unwrap();
    share(&dest);
    assert!(open().save(Some(&first), sample()).is_err());
    assert!(!dest.join("000000000002.json").exists());
}
