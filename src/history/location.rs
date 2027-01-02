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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    valuations: Option<(usize, String)>,
    created: i128,
}

// Keep the application directory locked only for one CLI command or GUI operation.
// A GUI never retains this handle while the user edits or selects a folder.
pub struct Store {
    base: Directory,
    active: Directory,
    generation: usize,
    location: Option<Location>,
}
const MARKER: &str = ".alloc-tilt";
const INITIALIZED: &str = ".portfolio-initialized";
const PORTFOLIO: &str = "portfolio";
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
    // Keep a standalone portfolio next to the source records, including when
    // the user chose external storage. Never copy the active location pointer.
    pub(super) fn backup_before_undated_peak(
        &self,
        entries: &[Entry],
        batches: &[Batch],
        read: &ReadSet,
    ) -> Result<()> {
        use std::io::Read;
        let suffix = format!(
            "{:012}-{}",
            entries.len() + 1,
            OffsetDateTime::now_utc().unix_timestamp_nanos()
        );
        let staging = format!(".pending-{suffix}");
        let name = format!(".before-undated-peak-{suffix}");
        read.verify(self)?;
        mkdirat(&self.1, staging.as_str(), Mode::RWXU)?;
        let mut dest = Directory::existing(self.0.join(&staging))?;
        private_output(&dest.1)?;
        for (file, meta) in &read.0 {
            let source = File::from(openat(&self.1, file.as_str(), READ, Mode::empty())?);
            ensure!(source.metadata()?.is_file(), "履歴が差し替えられました");
            let mut bytes = Vec::new();
            (&source)
                .take(meta.len().saturating_add(1))
                .read_to_end(&mut bytes)?;
            self.verify_temp(&source, file, &bytes)?;
            dest.publish(file, &bytes)?;
            if file.starts_with("values-") {
                dest.publish(&format!(".confirmed-{file}"), b"confirmed")?;
            }
        }
        let (copied, values, check) = dest.records()?;
        ensure!(
            copied == entries && values == batches,
            "保存前の履歴が一致しません"
        );
        read.verify(self)?;
        dest.1.sync_all()?;
        renameat_with(
            &self.1,
            staging.as_str(),
            &self.1,
            name.as_str(),
            RenameFlags::NOREPLACE,
        )?;
        self.1.sync_all()?;
        dest.0 = self.0.join(name);
        check.verify(&dest)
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
    pub fn open() -> Result<Self> {
        Self::at(Directory::base(true)?)
    }
    /// Refresh a saved snapshot without initializing a missing store.
    pub fn open_existing() -> Result<Self> {
        Self::open_at(Directory::base(false)?, false)
    }
    fn settings(base: &Directory) -> Result<Vec<String>> {
        base.check_location()?;
        let name = PORTFOLIO;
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
    fn at(base: Directory) -> Result<Self> {
        Self::open_at(base, true)
    }
    fn open_at(base: Directory, create: bool) -> Result<Self> {
        base.1.lock()?;
        let name = PORTFOLIO;
        let files = Self::settings(&base)?;
        let generation = files.len();
        let (active, location) = if let Some(file) = files.last() {
            let bytes = base.read_setting(file)?;
            let loc: Location =
                serde_json::from_slice(&bytes).context("保存先の設定が壊れています")?;
            ensure!(
                !loc.demo && loc.generation == generation && loc.path.ends_with(Self::folder()),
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
            let initialized = match base.0.join(INITIALIZED).symlink_metadata() {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
                _ => {
                    ensure!(
                        base.read_setting(INITIALIZED)? == b"initialized",
                        "保存先の初期化記録が壊れています"
                    );
                    true
                }
            };
            if create
                && !initialized
                && let Err(e) = mkdirat(&base.1, name, Mode::RWXU)
                && e != rustix::io::Errno::EXIST
            {
                return Err(e.into());
            }
            let active=Directory::existing(base.0.join(name))
                    .context("履歴フォルダが開けません。保存先を復元してください。シンボリックリンクは使用できません")?;
            if create && !initialized {
                base.publish(INITIALIZED, b"initialized")?;
            }
            (active, None)
        };
        let store = Self {
            base,
            active,
            generation,
            location,
        };
        store.verify_location()?;
        if generation > 0 {
            let receipt = format!("{name}-receipt-{generation:012}");
            let guard = store
                .base
                .read_setting(&receipt)
                .context("保存先の確認記録がありません。設定を復元してください")?;
            ensure!(
                guard == b"committed" || guard == store.active.read_setting(MARKER)?,
                "保存先の確認記録が一致しません"
            );
        }
        Ok(store)
    }
    pub fn folder() -> &'static str {
        "Alloc Tilt Portfolio"
    }
    pub fn path(&self) -> &Path {
        &self.active.0
    }
    fn verify_location(&self) -> Result<()> {
        let files = Self::settings(&self.base)?;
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
        Ok(self.records()?.0)
    }
    pub fn records(&self) -> Result<(Vec<Entry>, Vec<Batch>)> {
        let (entries, batches, _) = self.checked_records()?;
        Ok((entries, batches))
    }
    fn checked_records(&self) -> Result<(Vec<Entry>, Vec<Batch>, ReadSet)> {
        self.verify_location()?;
        let (entries, batches, read) = self.active.records()?;
        if let Some(loc) = &self.location {
            ensure!(
                entries.len() >= loc.count
                    && loc.count.checked_sub(1).map(|n| &entries[n].checksum) == loc.head.as_ref(),
                "移行時の履歴が欠落または変更されています"
            );
            if let Some((count, head)) = &loc.valuations {
                ensure!(
                    batches
                        .get(count.saturating_sub(1))
                        .map(Batch::digest)
                        .transpose()?
                        .as_ref()
                        == Some(head),
                    "移行時の評価額が欠落または変更されています"
                );
            }
        }
        Ok((entries, batches, read))
    }
    fn preview(&self, csv: &str, entries: &[Entry], batches: &[Batch]) -> Result<Backfill> {
        let mut plan = preview_csv(csv, entries, batches)?;
        if plan.errors.is_empty() {
            let binding = (
                self.path(),
                self.generation,
                self.active.1.metadata()?.dev(),
                self.active.1.metadata()?.ino(),
                entries.last().map(|e| &e.checksum),
                batches.last().map(Batch::digest).transpose()?,
                csv,
                &plan.days,
            );
            plan.confirmation = Some(fingerprint(&binding)?);
        }
        Ok(plan)
    }
    pub fn preview_backfill(&self, csv: &str) -> Result<Backfill> {
        let (entries, batches) = self.records()?;
        self.preview(csv, &entries, &batches)
    }
    pub fn backfill(&self, csv: &str, confirmation: &str) -> Result<usize> {
        let (entries, batches, read) = self.checked_records()?;
        let plan = self.preview(csv, &entries, &batches)?;
        ensure!(
            plan.confirmation.as_deref() == Some(confirmation),
            "入力・履歴・保存先を再確認してください"
        );
        let count = plan.days.len();
        let batch = Batch {
            version: 1,
            previous: batches
                .last()
                .map(Batch::digest)
                .transpose()?
                .unwrap_or_default(),
            saved_at: OffsetDateTime::now_utc().unix_timestamp(),
            days: plan.days,
        };
        let name = format!("values-{:012}-{}.json", batches.len() + 1, batch.digest()?);
        if self.location.is_some() {
            private_output(&self.active.1)?;
        }
        self.verify_location()?;
        self.active
            .append(&read, &name, &serde_json::to_vec_pretty(&batch)?)?;
        ensure!(
            self.records()
                .context("追記後の確認に失敗しました。再実行前に履歴を確認してください")?
                .1
                .last()
                == Some(&batch),
            "追記内容が一致しません。再実行前に履歴を確認してください"
        );
        // The batch is already durable. A crash before the receipt leaves the
        // entire batch readable; never retry the append on a receipt failure.
        self.active.publish(&format!(".confirmed-{name}"),b"confirmed")
            .context("追加は完了しましたが欠落検知用の確認記録を作れませんでした。再実行せず履歴を確認してください")?;
        Ok(count)
    }
    pub fn save(&self, expected: Option<&Entry>, input: Input) -> Result<Entry> {
        self.load()?;
        if self.location.is_some() {
            private_output(&self.active.1)?;
        }
        self.active.save(expected, input)
    }
    pub fn relocate(self, parent: &Path, expected: &[Entry]) -> Result<PathBuf> {
        self.relocate_checked(parent, expected, &[])
    }
    pub fn relocate_checked(
        self,
        parent: &Path,
        expected: &[Entry],
        expected_batches: &[Batch],
    ) -> Result<PathBuf> {
        let parent = Directory::existing(parent.to_owned())?;
        ensure!(!parent.0.starts_with(&self.base.0) && parent.0.ancestors().all(|p|matches!(p.join(MARKER).symlink_metadata(),Err(e) if e.kind()==std::io::ErrorKind::NotFound)),"既存の保存先の外を選んでください");
        let (entries, batches) = self.records()?;
        ensure!(
            entries == expected && batches == expected_batches,
            "履歴が変わったため、保存先の切り替えを中止しました"
        );
        let child = Self::folder();
        mkdirat(&parent.1, child, Mode::RWXU)
            .context("専用フォルダを新規作成できません。既存名と権限を確認してください")?;
        parent.check_location()?;
        let dest = Directory::existing(parent.0.join(child))?;
        private_output(&dest.1)?;
        let generation = self.generation + 1;
        let bytes = serde_json::to_vec(&Location {
            demo: false,
            generation,
            path: dest.0.clone(),
            count: entries.len(),
            head: entries.last().map(|e| e.checksum.clone()),
            valuations: batches
                .last()
                .map(Batch::digest)
                .transpose()?
                .map(|h| (batches.len(), h)),
            created: OffsetDateTime::now_utc().unix_timestamp_nanos(),
        })?;
        dest.publish(MARKER, &bytes)?;
        for e in &entries {
            dest.publish(
                &format!("{:012}.json", e.snapshot.revision),
                &serde_json::to_vec_pretty(e)?,
            )?;
        }
        for (i, batch) in batches.iter().enumerate() {
            dest.publish(
                &format!("values-{:012}-{}.json", i + 1, batch.digest()?),
                &serde_json::to_vec_pretty(batch)?,
            )?;
        }
        parent.1.sync_all()?;
        ensure!(
            dest.load()? == entries
                && dest.records()?.1 == batches
                && dest.read_setting(MARKER)? == bytes
                && self.records()? == (entries.clone(), batches.clone()),
            "移行内容が一致しません"
        );
        // Sync the guard first. A missing location must never select the old
        // directory, even if the process stopped before the first reopen.
        self.base
            .publish(&format!("{PORTFOLIO}-receipt-{generation:012}"), &bytes)
            .context("切替の確認記録を作成できません")?;
        self.base
            .publish(&format!("{PORTFOLIO}-location-{generation:012}"), &bytes)
            .context("切替が完了していません。設定を復元してください")?;
        ensure!(
            dest.load()? == entries
                && dest.records()?.1 == batches
                && dest.read_setting(MARKER)? == bytes,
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
    let open = || Store::at(Directory::existing(base.clone()).unwrap());
    let s = open().unwrap();
    let e = s.save(None, sample()).unwrap();
    assert!(s.relocate(&parent, &[]).is_err());
    let s = open().unwrap();
    let old = s.path().to_owned();
    let path = s.relocate(&parent, std::slice::from_ref(&e)).unwrap();

    let receipt = base.join("portfolio-receipt-000000000001");
    std::fs::rename(&receipt, base.join("interrupted")).unwrap();
    assert!(open().is_err());
    std::fs::rename(base.join("interrupted"), &receipt).unwrap();
    let s = open().unwrap();
    assert_eq!(s.path(), path);
    assert!(s.relocate(&parent, std::slice::from_ref(&e)).is_err());
    let s = open().unwrap();
    s.save(Some(&e), sample()).unwrap();
    drop(s);
    assert_eq!(open().unwrap().load().unwrap().len(), 2);
    assert_eq!(Directory::existing(old).unwrap().load().unwrap(), [e]);
    let config = base.join("portfolio-location-000000000001");
    let contents = std::fs::read(&config).unwrap();
    std::fs::rename(&config, base.join("missing")).unwrap();
    assert!(open().is_err());
    std::fs::write(&config, "bad").unwrap();
    assert!(open().is_err());
    std::fs::write(&config, contents).unwrap();
    assert_eq!(open().unwrap().load().unwrap().len(), 2);
    std::fs::write(path.join(MARKER), "bad").unwrap();
    assert!(open().is_err());
}

#[test]
fn refuse_collisions_links_git_and_corrupt_source() {
    use std::os::unix::fs::symlink;
    let temp = tempfile::tempdir().unwrap();
    let parent = temp.path().canonicalize().unwrap();
    let base = parent.join("base");
    std::fs::create_dir(&base).unwrap();
    let open = || Store::at(Directory::existing(base.clone()).unwrap()).unwrap();
    let old = open().path().to_owned();
    let e = open().save(None, sample()).unwrap();
    let switch = |p: &Path| open().relocate(p, std::slice::from_ref(&e));
    let child = parent.join(Store::folder());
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
    let open = || Store::at(Directory::existing(base.clone()).unwrap()).unwrap();
    let first = open().save(None, sample()).unwrap();
    share(&shared);
    assert!(
        open()
            .relocate(&shared, std::slice::from_ref(&first))
            .is_err()
    );
    assert!(
        std::fs::read_dir(shared.join(Store::folder()))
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

#[test]
fn refresh_never_creates_a_missing_portfolio() {
    let temp = tempfile::tempdir().unwrap();
    let base = temp.path().canonicalize().unwrap();
    let dir = || Directory::existing(base.clone()).unwrap();
    let refresh = || Store::open_at(dir(), false);
    assert!(refresh().is_err());
    assert_eq!(std::fs::read_dir(&base).unwrap().count(), 0);
    let entry = Store::at(dir()).unwrap().save(None, sample()).unwrap();
    let path = base.join(PORTFOLIO);
    let backup = base.join("backup");
    std::fs::rename(&path, &backup).unwrap();
    assert!(refresh().is_err());
    assert!(Store::at(dir()).is_err());
    assert!(!path.exists());
    std::fs::rename(&backup, &path).unwrap();
    assert_eq!(refresh().unwrap().load().unwrap(), [entry]);
}

#[test]
fn first_undated_peak_preserves_standalone_history() {
    let temp = tempfile::tempdir().unwrap();
    let base = temp.path().canonicalize().unwrap();
    let store = Store::at(Directory::existing(base.clone()).unwrap()).unwrap();
    let mut input = weighted_sample();
    let peak = input.data.positions[0]
        .quote
        .as_mut()
        .unwrap()
        .peak
        .take()
        .unwrap();
    let first = store.save(None, input.clone()).unwrap();
    let csv = "日付,株\n2000/1/1,10";
    let token = store.preview_backfill(csv).unwrap().confirmation.unwrap();
    store.backfill(csv, &token).unwrap();
    let before = store.records().unwrap();
    let source = store.path().join("000000000001.json");
    let bytes = std::fs::read(&source).unwrap();
    let backups = || {
        std::fs::read_dir(store.path())
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| {
                p.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with(".before-undated-peak-")
            })
            .collect::<Vec<_>>()
    };
    assert!(backups().is_empty());
    input.data.positions[0].quote.as_mut().unwrap().peak = Some(Peak {
        date: String::new(),
        ..peak
    });
    assert!(store.save(None, input.clone()).is_err());
    assert!(backups().is_empty());
    let second = store.save(Some(&first), input.clone()).unwrap();
    store.save(Some(&second), input).unwrap();
    assert_eq!(backups().len(), 1);
    assert_eq!(std::fs::read(&source).unwrap(), bytes);
    let restored = base.join("restored");
    std::fs::create_dir(&restored).unwrap();
    std::fs::rename(&backups()[0], restored.join(PORTFOLIO)).unwrap();
    let copy = Store::at(Directory::existing(restored).unwrap()).unwrap();
    assert_eq!(copy.records().unwrap(), before);
    assert_eq!(
        std::fs::read(copy.path().join("000000000001.json")).unwrap(),
        bytes
    );
    let file = copy
        .active
        .names()
        .unwrap()
        .into_iter()
        .find(|n| n.starts_with("values-"))
        .unwrap();
    std::fs::remove_file(copy.path().join(file)).unwrap();
    assert!(copy.records().is_err());
    assert_eq!(store.load().unwrap().len(), 3);
}

#[test]
fn mixed_history_and_relocation() {
    let temp = tempfile::tempdir().unwrap();
    let parent = temp.path().canonicalize().unwrap();
    let base = parent.join("base");
    std::fs::create_dir(&base).unwrap();
    let open = || Store::at(Directory::existing(base.clone()).unwrap()).unwrap();
    let store = open();
    let csv = "日付,株\n2000/1/1,10\n2001/1/1,20";
    let token = || store.preview_backfill(csv).unwrap().confirmation.unwrap();
    let stale = token();
    let e = store.save(None, sample()).unwrap();
    assert!(store.backfill(csv, &stale).is_err());
    store.backfill(csv, &token()).unwrap();
    assert_eq!(store.load().unwrap(), std::slice::from_ref(&e));
    let mut conflict = sample();
    conflict.data.date = "2000-01-01".into();
    assert!(
        conflict
            .check_backfill_date(&store.records().unwrap().1)
            .is_err()
    );
    assert!(
        store
            .save(Some(&e), conflict)
            .unwrap_err()
            .to_string()
            .contains("過去分")
    );
    let e2 = store.save(Some(&e), sample()).unwrap();
    let records = store.records().unwrap();
    let file = std::fs::read_dir(store.path())
        .unwrap()
        .flatten()
        .find(|f| f.file_name().to_string_lossy().starts_with("values-"))
        .unwrap()
        .path();
    let backup = parent.join("temporary");
    std::fs::rename(&file, &backup).unwrap();
    assert!(store.records().is_err());
    std::fs::rename(&backup, &file).unwrap();
    assert_eq!(records.0, [e, e2]);
    drop(store);
    assert!(open().relocate_checked(&parent, &records.0, &[]).is_err());
    assert!(!parent.join(Store::folder()).exists());
    let path = open()
        .relocate_checked(&parent, &records.0, &records.1)
        .unwrap();
    assert_eq!(open().records().unwrap(), records);
    let file = std::fs::read_dir(path)
        .unwrap()
        .flatten()
        .find(|f| f.file_name().to_string_lossy().starts_with("values-"))
        .unwrap();
    let backup = std::fs::read(file.path()).unwrap();
    std::fs::write(file.path(), b"{}").unwrap();
    assert!(open().load().is_err());
    std::fs::write(file.path(), backup).unwrap();
    assert_eq!(open().records().unwrap(), records);
    std::fs::rename(file.path(), parent.join("backup")).unwrap();
    assert!(open().load().is_err());
}
