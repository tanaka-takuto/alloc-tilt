use super::*;
use rustix::fs::{
    AtFlags, Dir, Mode, OFlags, RenameFlags, mkdirat, openat, renameat_with, unlinkat,
};
use sha2::{Digest, Sha256};
use std::{fs::File, io::Write, os::unix::fs::MetadataExt, path::PathBuf};
const READ: OFlags = OFlags::RDONLY
    .union(OFlags::CLOEXEC)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::NONBLOCK);

record!(Snapshot {
    version: u32,
    revision: usize,
    previous: String,
    as_of: String,
    saved_at: i64,
    input: Input,
    report: Option<Report>
});
record!(Entry {
    snapshot: Snapshot,
    checksum: String
});
impl Snapshot {
    fn matches_calculation(&self) -> Result<bool> {
        let day = parse(&self.as_of)?;
        let plan = &self.input.plan;
        let current = plan.version();
        if self.version == 8 && current == 9 {
            // Two development builds wrote format 8. The first used the
            // historical root only for capped fixed allocations. The second
            // used the exact tie rule for all fractional powers.
            if plan.original_version() == 4
                && plan.needs_bounds()
                && self.input.evaluate_version(day, &[], 8)? == self.report
            {
                return Ok(true);
            }
            return Ok(self.input.evaluate_version(day, &[], 9)? == self.report);
        }
        Ok(
            (self.version == current || self.version == plan.original_version())
                && self.input.evaluate_version(day, &[], self.version)? == self.report,
        )
    }
    pub fn stale(&self, day: Date) -> bool {
        // A saved proposal can be blocked by whole-yen limits even when
        // all of its dates are still current.
        self.report.is_some() && self.input.unavailable_with_bounds(day, false).is_some()
    }
    // Replay always returns the original report.
    pub fn exceeds_yen_cap(&self) -> bool {
        self.version == 4
            && self.report.as_ref().is_some_and(|report| {
                report
                    .rows
                    .iter()
                    .zip(&self.input.plan.assets)
                    .any(|(row, asset)| row.target > asset.ceiling(report.total))
            })
    }
    pub fn current_report(&self, day: Date) -> Result<std::borrow::Cow<'_, Report>, String> {
        if let Some(reason) = self.input.unavailable(day) {
            return Err(reason);
        }
        let report = self
            .report
            .as_ref()
            .ok_or("保存時に売買額を算出できませんでした")?;
        if self.exceeds_yen_cap() || self.uses_old_roots() {
            return self
                .input
                .calculate(day)
                .map(std::borrow::Cow::Owned)
                .map_err(|e| e.to_string());
        }
        Ok(std::borrow::Cow::Borrowed(report))
    }
    pub fn uses_old_roots(&self) -> bool {
        matches!(self.version, 4..=6 | 8) && self.input.plan.has_fractional_power()
    }
}
record!(Update {
    demo: bool,
    checksum: String,
    revision: usize,
    data: Data
});

fn digest(s: &Snapshot) -> Result<String> {
    Ok(format!(
        "{:02x?}",
        Sha256::digest(serde_json::to_vec(s)?).as_slice()
    ))
}

#[path = "private_output.rs"]
mod permissions;
use permissions::{private_output, reject_acl};

// Resolve every child relative to the opened directory, even if its path moves.
struct Directory(PathBuf, File);
struct ReadSet(Vec<(String, std::fs::Metadata)>);
impl ReadSet {
    fn verify(&self, store: &Directory) -> Result<()> {
        for (name, old) in &self.0 {
            let current =
                File::from(openat(&store.1, name.as_str(), READ, Mode::empty())?).metadata()?;
            ensure!(
                current.is_file()
                    && current.nlink() == 1
                    && current.ino() == old.ino()
                    && current.dev() == old.dev()
                    && current.ctime() == old.ctime()
                    && current.ctime_nsec() == old.ctime_nsec(),
                "履歴が差し替えられました。再読み込みしてください"
            );
        }
        ensure!(
            store
                .names()?
                .iter()
                .eq(self.0.iter().map(|(name, _)| name)),
            "履歴の件数または名前が変わりました。再読み込みしてください"
        );
        store.check_location()
    }
}
impl Directory {
    fn base(create: bool) -> Result<Self> {
        let home = PathBuf::from(std::env::var_os("HOME").context("HOME が未設定です")?);
        ensure!(home.is_absolute(), "HOME は絶対パスで指定してください");
        let home = home.canonicalize()?;
        let mut path = home;
        let mut dir = File::open(&path)?;
        for name in ["Library", "Application Support", "Alloc Tilt"] {
            path.push(name);
            if create
                && let Err(e) = mkdirat(&dir, name, Mode::RWXU)
                && e != rustix::io::Errno::EXIST
            {
                return Err(e.into());
            }
            dir = openat(&dir, name, READ | OFlags::DIRECTORY, Mode::empty())
                .context("履歴フォルダが開けません。シンボリックリンクは使用できません")?
                .into();
        }
        let store = Self(path, dir);
        store.check_location()?;
        Ok(store)
    }
    fn check_location(&self) -> Result<()> {
        let meta = self.0.symlink_metadata()?;
        let opened = self.1.metadata()?;
        ensure!(
            self.0.canonicalize()? == self.0
                && meta.ino() == opened.ino()
                && meta.dev() == opened.dev(),
            "履歴の保存先が変更されました。再読み込みしてください"
        );
        ensure!(
            self.0.ancestors().all(|p| matches!(p.join(".git").symlink_metadata(),Err(e) if e.kind()==std::io::ErrorKind::NotFound)),
            "Git 管理下には保存できません"
        );
        Ok(())
    }
    pub fn load(&self) -> Result<Vec<Entry>> {
        Ok(self.read_history()?.0)
    }
    fn names(&self) -> Result<Vec<String>> {
        let mut paths = vec![];
        let mut confirmed = vec![];
        self.check_location()?;
        for item in Dir::read_from(&self.1)? {
            let item = item?;
            let name = item.file_name().to_str()?;
            if let Some(file) = name.strip_prefix(".confirmed-values-") {
                confirmed.push(format!("values-{file}"));
            }
            if !name.starts_with('.') {
                paths.push(name.to_owned())
            }
        }
        paths.sort();
        ensure!(
            confirmed
                .iter()
                .all(|name| paths.binary_search(name).is_ok()),
            "保存済みの過去分が欠落しています。履歴フォルダ全体を復元してください"
        );
        Ok(paths)
    }
    fn read_history(&self) -> Result<(Vec<Entry>, ReadSet)> {
        let (entries, _, read) = self.records()?;
        Ok((entries, read))
    }
    fn records(&self) -> Result<(Vec<Entry>, Vec<Batch>, ReadSet)> {
        let mut batches = Vec::new();
        let mut previous = String::new();
        let mut dates = HashSet::new();
        let mut read = ReadSet(vec![]);
        let paths = self.names()?;
        let mut history: Vec<Entry> = vec![];
        for (n, p) in paths.iter().enumerate() {
            if p.starts_with("values-") {
                let file = File::from(openat(&self.1, p.as_str(), READ, Mode::empty())?);
                let meta = file.metadata()?;
                ensure!(
                    meta.is_file() && meta.nlink() == 1,
                    "評価額の履歴ファイルが不正です"
                );
                let batch: Batch = serde_json::from_reader(std::io::BufReader::new(file))
                    .context("評価額の履歴を読み込めません")?;
                let digest = batch.digest()?;
                ensure!(
                    p == &format!("values-{:012}-{digest}.json", batches.len() + 1)
                        && batch.version == 1
                        && batch.previous == previous
                        && !batch.days.is_empty(),
                    "評価額の履歴が欠落または変更されています"
                );
                let saved = (OffsetDateTime::from_unix_timestamp(batch.saved_at)?
                    .checked_add(time::Duration::hours(9))
                    .context("記録日時が不正です")?)
                .date();
                for day in &batch.days {
                    day.validate()?;
                    ensure!(
                        parse(&day.date)? < saved && dates.insert(day.date.clone()),
                        "評価日が不正または重複しています"
                    );
                }
                previous = digest;
                batches.push(batch);
                read.0.push((p.clone(), meta));
                continue;
            }
            let revision = n + 1;
            ensure!(
                p == &format!("{revision:012}.json"),
                "履歴 {revision} の欠落またはファイル名異常です"
            );
            let file = File::from(openat(&self.1, p.as_str(), READ, Mode::empty())?);
            let meta = file.metadata()?;
            ensure!(
                meta.is_file() && meta.nlink() == 1,
                "履歴に通常ファイル以外の項目があります"
            );
            let entry: Entry = serde_json::from_reader(std::io::BufReader::new(file))
                .with_context(|| format!("履歴 {revision} を読み込めません"))?;
            let s = &entry.snapshot;
            ensure!(
                s.revision == revision
                    && s.previous == history.last().map_or("", |h| &h.checksum)
                    && digest(s)? == entry.checksum
                    && s.matches_calculation()?,
                "履歴 {revision} の整合性を確認できません"
            );
            if s.input.plan.strategy == Strategy::Weighted {
                s.input.check_history_at(&history, &s.as_of)
                    .with_context(|| format!("履歴 #{revision} は以前の記録と矛盾しています。原本を保管し、保存時の履歴を確認してください"))?;
            }
            // Numbered snapshots sort before values-*. Multiple revisions of
            // one holding day are valid, but a backfill must not reuse it.
            if !s.input.data.missing() {
                dates.insert(s.input.data.date.clone());
            }
            read.0.push((p.clone(), meta));
            history.push(entry);
        }
        read.verify(self)?;
        Ok((history, batches, read))
    }
    #[cfg(test)]
    fn save(&self, expected: Option<&Entry>, input: Input) -> Result<Entry> {
        self.save_checked(expected, input, self.records()?, || Ok(()))
    }
    fn save_checked(
        &self,
        expected: Option<&Entry>,
        input: Input,
        (history, batches, read): (Vec<Entry>, Vec<Batch>, ReadSet),
        verify_location: impl FnOnce() -> Result<()>,
    ) -> Result<Entry> {
        input.check_backfill_date(&batches)?;
        ensure!(
            history.last().map(|e| &e.checksum) == expected.map(|e| &e.checksum),
            "履歴が変更されました。再読み込みしてください"
        );
        let date = today();
        input.check_history_at(&history, &date.to_string())?;
        let report = input.evaluate(date)?;
        let snapshot = Snapshot {
            version: input.plan.version(),
            revision: history.len() + 1,
            previous: history
                .last()
                .map_or_else(String::new, |h| h.checksum.clone()),
            as_of: date.to_string(),
            saved_at: OffsetDateTime::now_utc().unix_timestamp(),
            input,
            report,
        };
        let entry = Entry {
            checksum: digest(&snapshot)?,
            snapshot,
        };
        self.append(
            &read,
            &format!("{:012}.json", entry.snapshot.revision),
            &serde_json::to_vec_pretty(&entry)?,
            verify_location,
        )?;
        let records = self
            .load()
            .context("追記後の確認に失敗しました。再実行前に履歴を確認してください")?;
        ensure!(
            records.get(entry.snapshot.revision - 1) == Some(&entry),
            "追記内容が一致しません。再実行前に履歴を確認してください"
        );
        Ok(entry)
    }
    fn append(
        &self,
        read: &ReadSet,
        target: &str,
        bytes: &[u8],
        verify_location: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        self.check_location()?;
        let name = format!(
            ".tmp-{}-{}",
            std::process::id(),
            OffsetDateTime::now_utc().unix_timestamp_nanos()
        );
        let mut tmp = File::from(openat(
            &self.1,
            name.as_str(),
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
        )?);

        let result = (|| -> Result<()> {
            reject_acl(&self.1)?;
            private_output(&tmp)?;
            tmp.write_all(bytes)?;
            tmp.sync_all()?;
            read.verify(self)?;
            self.verify_temp(&tmp, &name, bytes)?;
            verify_location()?;
            renameat_with(
                &self.1,
                name.as_str(),
                &self.1,
                target,
                RenameFlags::NOREPLACE,
            )
            .context("履歴を追加できません。再読み込みしてください")?;
            Ok(())
        })();
        if result.is_err() && self.same_file(&tmp, &name).unwrap_or(false) {
            let _ = unlinkat(&self.1, name.as_str(), AtFlags::empty());
        }
        result?;
        self.1
            .sync_all()
            .context("追記後の同期に失敗しました。再実行前に履歴を確認してください")?;
        Ok(())
    }
    fn same_file(&self, tmp: &File, name: &str) -> Result<bool> {
        let current = File::from(openat(&self.1, name, READ, Mode::empty())?).metadata()?;
        let original = tmp.metadata()?;
        Ok(current.is_file()
            && current.nlink() == 1
            && original.dev() == current.dev()
            && original.ino() == current.ino())
    }
    fn verify_temp(&self, tmp: &File, name: &str, bytes: &[u8]) -> Result<()> {
        use std::io::Read;
        let file = File::from(openat(&self.1, name, READ, Mode::empty())?);
        let original = tmp.metadata()?;
        let meta = file.metadata()?;
        ensure!(
            meta.is_file() && meta.dev() == original.dev() && meta.ino() == original.ino(),
            "保存中の一時ファイルが差し替えられました"
        );
        let mut actual = Vec::new();
        file.take(bytes.len() as u64 + 1).read_to_end(&mut actual)?;
        ensure!(
            actual == bytes && self.same_file(tmp, name)?,
            "保存中の一時ファイルが変更されました"
        );
        Ok(())
    }
}

impl Input {
    pub fn check_backfill_date(&self, batches: &[Batch]) -> Result<()> {
        ensure!(
            self.data.missing()
                || !batches
                    .iter()
                    .flat_map(|b| &b.days)
                    .any(|d| d.date == self.data.date),
            "{} の評価額は過去分として保存済みです。保有確認日を確認してください",
            self.data.date
        );
        Ok(())
    }
    pub fn check_update(&self, last: Option<&Entry>) -> Result<()> {
        self.check_history(last.map_or(&[], std::slice::from_ref))
    }
    pub fn check_history(&self, history: &[Entry]) -> Result<()> {
        self.check_history_at(history, &today().to_string())
    }
    fn check_history_at(&self, history: &[Entry], now: &str) -> Result<()> {
        let last = history.last();
        let Some(last) = last else { return Ok(()) };
        let old = &last.snapshot.input;
        if old.data.missing() {
            return Ok(());
        }
        ensure!(
            !self.data.missing(),
            "保有資産が登録済みです。計算して一緒に保存してください"
        );
        ensure!(
            self.data.date >= old.data.date,
            "保有日が前回より古くなっています"
        );
        if self.plan.strategy == Strategy::Weighted {
            // Missing quotes don't reset the observed price or historical high.
            let quotes: std::collections::HashMap<_, _> = self
                .data
                .positions
                .iter()
                .filter_map(|p| {
                    p.quote
                        .as_ref()
                        .map(|q| (name_key(&p.product), (&p.product, q)))
                })
                .collect();
            let mut checked_peaks = HashSet::new();
            let mut latest_prices = std::collections::HashMap::new();
            let mut observed_days = HashSet::new();
            for entry in history.iter().rev() {
                let prior = &entry.snapshot.input;
                let mut compare = |name: &str,
                                   date: &str,
                                   nav: u64,
                                   old_peak: Option<&Peak>|
                 -> Result<()> {
                    let Some(&(product, h)) = quotes.get(&name_key(name)) else {
                        return Ok(());
                    };
                    ensure!(
                        h.date.as_str() >= date,
                        "{product} の価格日が記録 #{}（{date}）より古くなっています",
                        entry.snapshot.revision
                    );
                    let (latest, latest_nav, revision) = latest_prices
                        .entry(product)
                        .or_insert_with(|| (date.to_owned(), nav, entry.snapshot.revision));
                    if let Some(peak) = &h.peak {
                        let same_day_update = peak.date == h.date && h.date == now;
                        if date == peak.date && observed_days.insert(product) {
                            ensure!(
                                peak.nav == nav || same_day_update,
                                "{product} の最高値が記録 #{} の同日の価格（{date}・{nav}円）と矛盾しています",
                                entry.snapshot.revision
                            );
                        }

                        ensure!(
                            peak.nav >= nav && (peak.nav != nav || peak.date.as_str() <= date),
                            "{product} の最高値・日付が記録 #{} の価格（{date}・{nav}円）と矛盾しています",
                            entry.snapshot.revision
                        );
                        if let Some(prior) = old_peak
                            && checked_peaks.insert(product)
                        {
                            // A later revision on the same day can record a new
                            // price without a peak. Only that exact price can fill the gap.
                            let fills_latest = peak.date == *latest && peak.nav == *latest_nav;
                            if peak.nav > prior.nav {
                                ensure!(
                                    peak.date.as_str() > latest.as_str()
                                        || same_day_update
                                        || fills_latest,
                                    "{product} の新しい最高値は記録 #{revision} の価格（{latest}・{latest_nav}円）より後の日付を指定してください"
                                );
                            }
                            ensure!(
                                if peak.nav == prior.nav {
                                    peak.date == prior.date
                                } else {
                                    peak.nav > prior.nav
                                        && (peak.date.as_str() > date
                                            || fills_latest
                                            || same_day_update)
                                },
                                "{product} の最高値・日付が記録 #{} の最高値（{}・{}円）と矛盾しています",
                                entry.snapshot.revision,
                                prior.date,
                                prior.nav
                            );
                        }
                    }
                    Ok(())
                };
                for p in &prior.data.positions {
                    if let Some(q) = &p.quote {
                        compare(&p.product, &q.date, q.nav, q.peak.as_ref())?
                    }
                }
                for h in &prior.data.holdings {
                    compare(&h.product, &h.date, h.nav, None)?
                }
            }
            return Ok(());
        }
        let holdings: std::collections::HashMap<_, _> = old
            .data
            .holdings
            .iter()
            .map(|h| (name_key(&h.product), h))
            .collect();
        for h in &self.data.holdings {
            if let Some(prev) = holdings.get(&name_key(&h.product)) {
                ensure!(
                    h.date >= prev.date,
                    "基準価額の日付が前回より古くなっています"
                );
            }
        }
        for (number, a) in self.plan.assets.iter().enumerate() {
            let key = name_key(&a.name);
            let index = name_key(&a.index);
            if old
                .plan
                .assets
                .iter()
                .any(|b| name_key(&b.name) == key && name_key(&b.index) == index)
                && let Some(m) = self.data.markets.iter().find(|m| m.asset == a.name)
                && let Some(prev) = old.data.markets.iter().find(|m| name_key(&m.asset) == key)
            {
                ensure!(
                    m.date >= prev.date
                        && if m.ath == prev.ath {
                            m.ath_date == prev.ath_date
                        } else {
                            m.ath > prev.ath
                                && (m.ath_date > prev.date
                                    || m.ath_date == m.date && m.date == prev.date && m.date == now)
                        },
                    "資産 {number} の現在値の日付・最高値・最高値の日付が前回と矛盾しています"
                );
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn same_revision_replaced() {
        let home = tempfile::tempdir().unwrap();
        let store = Directory(
            home.path().canonicalize().unwrap(),
            File::open(home.path()).unwrap(),
        );
        let original = store.save(None, sample()).unwrap();
        let p = home.path().join("000000000001.json");
        std::fs::rename(&p, home.path().join(".backup")).unwrap();
        let mut other = sample();
        other.plan.assets[1].index.push_str("変更");
        store.save(None, other).unwrap();
        assert!(store.save(Some(&original), sample()).is_err());
        assert_eq!(store.load().unwrap().len(), 1);
    }
}

#[cfg(test)]
mod replacement {
    use super::*;
    #[test]
    fn reject_changed_files_and_directory() {
        let home = tempfile::tempdir().unwrap();
        let path = home.path().canonicalize().unwrap().join("portfolio");
        std::fs::create_dir(&path).unwrap();
        let store = Directory(path.clone(), File::open(&path).unwrap());
        let first = store.save(None, sample()).unwrap();
        let (_, read) = store.read_history().unwrap();
        let p = path.join("000000000001.json");
        let backup = path.join(".backup");
        std::fs::rename(&p, &backup).unwrap();
        std::fs::copy(&backup, &p).unwrap();
        assert!(read.verify(&store).is_err());
        std::fs::rename(&path, home.path().join("old")).unwrap();
        std::fs::create_dir(&path).unwrap();
        assert!(store.load().is_err());
        assert!(store.save(Some(&first), sample()).is_err());
        assert_eq!(std::fs::read_dir(path).unwrap().count(), 0);
    }
    #[test]
    fn same_normalized_identity_keeps_history_checks() {
        let home = tempfile::tempdir().unwrap();
        let store = Directory(
            home.path().canonicalize().unwrap(),
            File::open(home.path()).unwrap(),
        );
        let mut input = sample();
        let rename = |i: &mut Input, n: &str| {
            i.plan.assets[1].name = n.into();
            i.plan.assets[1].index = n.into();
            i.data.markets[0].asset = n.into();
            i.plan.products[0].asset = n.into();
            i.data.holdings[0].product = n.into();
            i.plan.products[0].name = n.into();
        };
        rename(&mut input, "ガ");
        let first = store.save(None, input.clone()).unwrap();
        rename(&mut input, "カ\u{3099}");
        input.calculate(today()).unwrap();
        input.check_update(Some(&first)).unwrap();
        input.data.markets[0].ath = 8000;
        assert!(input.check_update(Some(&first)).is_err());
        input.data.markets[0].ath = 10000;
        input.data.holdings[0].date = (today() - time::Duration::days(1)).to_string();
        assert!(input.check_update(Some(&first)).is_err());
    }
    #[test]
    fn no_retroactive_high_on_prior_quote_day() {
        let home = tempfile::tempdir().unwrap();
        let store = Directory(
            home.path().canonicalize().unwrap(),
            File::open(home.path()).unwrap(),
        );
        let mut input = sample();
        input.data.markets[0].date = (today() - time::Duration::days(1)).to_string();
        let first = store.save(None, input.clone()).unwrap();
        let m = &mut input.data.markets[0];
        m.ath = 11000;
        m.price = 11000;
        m.ath_date = m.date.clone();
        assert!(store.save(Some(&first), input).is_err());
    }
}

#[cfg(test)]
mod publication {
    use super::*;
    #[test]
    fn reject_extra_entry_or_replaced_temporary_file() {
        let home = tempfile::tempdir().unwrap();
        let path = home.path().canonicalize().unwrap();
        let store = Directory(path.clone(), File::open(&path).unwrap());
        let (_, read) = store.read_history().unwrap();
        let name = ".tmp-test";
        let file = File::create(path.join(name)).unwrap();
        store.verify_temp(&file, name, b"").unwrap();
        std::fs::write(path.join(name), "changed").unwrap();
        assert!(store.verify_temp(&file, name, b"").is_err());
        std::fs::rename(path.join(name), path.join(".other")).unwrap();
        File::create(path.join(name)).unwrap();
        assert!(store.verify_temp(&file, name, b"").is_err());
        File::create(path.join("backup.json")).unwrap();
        assert!(read.verify(&store).is_err());
    }
}

#[cfg(test)]
#[test]
fn historical_root_rounding_is_confined_to_replay() {
    for version in [8, 4, 5, 6] {
        let home = tempfile::tempdir().unwrap();
        let store = Directory(
            home.path().canonicalize().unwrap(),
            File::open(home.path()).unwrap(),
        );
        let mut input = weighted_sample();
        input.data.cash = 0;
        for (a, base) in input.plan.assets.iter_mut().zip([0, 3000, 7000]) {
            a.base_bp = base;
        }
        input.plan.assets[1].sensitivity = Sensitivity::Half;
        if version == 8 {
            input.plan.assets[1].cap_bp = 9000;
        } else if version == 5 {
            input.plan.assets[1].minimum_yen = 1;
        } else if version == 6 {
            input.plan.schedule = Some(Schedule {
                first_yen: 0,
                points: vec![],
            });
        }
        for (p, (value, nav, peak)) in input.data.positions.iter_mut().zip([(1, 9, 49), (2, 1, 1)])
        {
            p.value = value;
            let q = p.quote.as_mut().unwrap();
            q.nav = nav;
            q.peak.as_mut().unwrap().nav = peak;
        }
        let day = today();
        let snapshot = Snapshot {
            version,
            revision: 1,
            previous: String::new(),
            as_of: day.to_string(),
            saved_at: OffsetDateTime::now_utc().unix_timestamp(),
            report: input.evaluate_version(day, &[], version).unwrap(),
            input: input.clone(),
        };
        assert_eq!(snapshot.report.as_ref().unwrap().rows[1].target, 1);
        let original = Entry {
            checksum: digest(&snapshot).unwrap(),
            snapshot,
        };
        std::fs::write(
            home.path().join("000000000001.json"),
            serde_json::to_vec(&original).unwrap(),
        )
        .unwrap();
        let next = store.save(Some(&original), input).unwrap();
        assert_eq!(next.snapshot.version, 9);
        assert_eq!(next.snapshot.report.as_ref().unwrap().rows[1].target, 2);
        let mut interim = next.snapshot.clone();
        interim.version = 8;
        assert!(interim.matches_calculation().unwrap());
        interim.report.as_mut().unwrap().rows[1].target = 0;
        assert!(!interim.matches_calculation().unwrap());
        let mut wrong = original.snapshot.clone();
        wrong.version = 9;
        assert!(!wrong.matches_calculation().unwrap());
        assert_eq!(
            *original.snapshot.current_report(day).unwrap(),
            *next.snapshot.report.as_ref().unwrap()
        );
        assert_eq!(store.load().unwrap(), [original, next]);
    }
}

#[test]
fn capped_v4_replays_original_yen_but_recommends_whole_yen_limits() {
    let home = tempfile::tempdir().unwrap();
    let store = Directory(
        home.path().canonicalize().unwrap(),
        File::open(home.path()).unwrap(),
    );
    let mut input = weighted_sample();
    input.data.cash = 1;
    for p in &mut input.data.positions {
        p.value = 3;
        let quote = p.quote.as_mut().unwrap();
        quote.peak.as_mut().unwrap().nav = quote.nav;
    }
    input.plan.assets[1].cap_bp = 5000;
    let day = today();
    let snapshot = Snapshot {
        version: 4,
        revision: 1,
        previous: String::new(),
        as_of: day.to_string(),
        saved_at: OffsetDateTime::now_utc().unix_timestamp(),
        report: input.evaluate_version(day, &[], 4).unwrap(),
        input: input.clone(),
    };
    assert_eq!(snapshot.report.as_ref().unwrap().rows[1].target, 4);
    let original = Entry {
        checksum: digest(&snapshot).unwrap(),
        snapshot,
    };
    let path = home.path().join("000000000001.json");
    let bytes = serde_json::to_vec(&original).unwrap();
    std::fs::write(&path, &bytes).unwrap();
    let loaded = store.load().unwrap();
    assert_eq!(loaded[0], original);
    assert_eq!(
        loaded[0].snapshot.current_report(day).unwrap().rows[1].target,
        3
    );
    let next = store.save(Some(&original), input).unwrap();
    assert_eq!(next.snapshot.version, 8);
    assert_eq!(next.snapshot.report.as_ref().unwrap().rows[1].target, 3);
    assert_eq!(store.load().unwrap(), [original, next]);
    assert_eq!(std::fs::read(path).unwrap(), bytes);
}

#[test]
fn legacy_and_inverse_replay_in_one_history() {
    let home = tempfile::tempdir().unwrap();
    let store = Directory(
        home.path().canonicalize().unwrap(),
        File::open(home.path()).unwrap(),
    );
    let first = store.save(None, legacy_sample()).unwrap();
    assert_eq!(first.snapshot.version, 1);
    let json = serde_json::to_string(&first).unwrap();
    for key in ["strategy", "target_pct_1e5", "cap_applied"] {
        assert!(!json.contains(key))
    }
    let second = store.save(Some(&first), sample()).unwrap();
    assert_eq!(second.snapshot.version, 2);
    let mut custom = sample();
    custom.plan.assets[1].sensitivity = Sensitivity::Half;
    let third = store.save(Some(&second), custom).unwrap();
    assert_eq!(third.snapshot.version, 3);
    assert_eq!(store.load().unwrap(), [first, second, third]);
}

mod location;
pub use location::Store;

#[test]
fn allocation_then_prices_preserve_old_records() {
    let temp = tempfile::tempdir().unwrap();
    let store = Directory(
        temp.path().canonicalize().unwrap(),
        File::open(temp.path()).unwrap(),
    );
    let mut plan = weighted_sample();
    plan.data = Data::absent();
    plan.plan.products.clear();
    let first = store.save(None, plan.clone()).unwrap();
    assert!(first.snapshot.report.is_none());
    let mut past = first.clone();
    past.snapshot.as_of = "2020-03-01".into();
    let csv = "日付,現金\n2020/3/1,100";
    assert!(preview_csv(csv, &[past], &[]).unwrap().errors.is_empty());
    assert_eq!(store.load().unwrap(), std::slice::from_ref(&first));
    let second = store.save(Some(&first), weighted_sample()).unwrap();
    assert!(store.save(Some(&second), plan).is_err());
    let mut reduced = weighted_sample();
    reduced.data.positions[0]
        .quote
        .as_mut()
        .unwrap()
        .peak
        .as_mut()
        .unwrap()
        .nav -= 1;
    assert!(store.save(Some(&second), reduced).is_err());
    let mut limited = weighted_sample();
    limited.plan.assets[0].minimum_yen = 300000;
    let third = store.save(Some(&second), limited.clone()).unwrap();
    assert_eq!(third.snapshot.version, 5);
    limited.plan.assets[0].minimum_yen = 1000001;
    let fourth = store.save(Some(&third), limited).unwrap();
    assert!(fourth.snapshot.report.is_none());
    assert_eq!(store.load().unwrap(), [first, second, third, fourth]);
}

#[test]
fn malformed_decisions_block_append() {
    let tmp = tempfile::tempdir().unwrap();
    let store = Directory(
        tmp.path().canonicalize().unwrap(),
        File::open(tmp.path()).unwrap(),
    );
    let mut i = weighted_sample();
    for asset in &mut i.plan.assets {
        asset.tolerance_bp = Some(FULL);
    }
    let entry = store.save(None, i.clone()).unwrap();
    let path = tmp.path().join("000000000001.json");
    for field in [
        "/snapshot/report/rebalance",
        "/snapshot/report/rows/1/tolerance/reason",
    ] {
        let mut data = serde_json::json!(entry);
        *data.pointer_mut(field).unwrap() = serde_json::json!({"within":null});
        std::fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
        assert!(store.load().is_err());
        assert!(store.save(Some(&entry), i.clone()).is_err());
        assert_eq!(store.names().unwrap().len(), 1);
    }
}

#[test]
fn schedule_history_replays_with_and_without_balances() {
    let tmp = tempfile::tempdir().unwrap();
    let store = Directory(
        tmp.path().canonicalize().unwrap(),
        File::open(tmp.path()).unwrap(),
    );
    let mut i = weighted_sample();
    let mut strategy = i.clone();
    strategy.plan.products.clear();
    strategy.data = Data::absent();
    let old = store.save(None, strategy.clone()).unwrap();
    assert!(!serde_json::to_string(&old).unwrap().contains("schedule"));
    strategy.plan.schedule = Some(Schedule {
        first_yen: 0,
        points: vec![AllocationPoint {
            total_yen: 2000000,
            allocations: i
                .plan
                .assets
                .iter()
                .zip([4000, 6000, 0])
                .map(|(a, base_bp)| Allocation {
                    asset: a.name.clone(),
                    base_bp,
                })
                .collect(),
        }],
    });
    i.plan.schedule = strategy.plan.schedule.clone();
    let saved = store.save(Some(&old), strategy).unwrap();
    assert_eq!(saved.snapshot.version, 6);
    let current = store.save(Some(&saved), i).unwrap();
    assert_eq!(
        current.snapshot.report.as_ref().unwrap().rows[0].base_bp,
        3000
    );
    let mut plan = current.snapshot.input.clone();
    plan.plan.assets[0].tolerance_bp = Some(200);
    let next = store.save(Some(&current), plan).unwrap();
    assert_eq!(next.snapshot.version, 7);
    assert!(next.snapshot.report.as_ref().unwrap().rebalance.is_some());
    assert!(
        !serde_json::to_string(&current)
            .unwrap()
            .contains("tolerance")
    );
    assert_eq!(store.load().unwrap(), [old, saved, current, next]);
}

#[test]
fn missing_quotes_never_erase_price_constraints() {
    let tmp = tempfile::tempdir().unwrap();
    let store = Directory(
        tmp.path().canonicalize().unwrap(),
        File::open(tmp.path()).unwrap(),
    );
    let first = store.save(None, weighted_sample()).unwrap();
    let mut no_peak = weighted_sample();
    no_peak.data.positions[0].quote.as_mut().unwrap().peak = None;
    let second = store.save(Some(&first), no_peak).unwrap();
    assert!(second.snapshot.report.is_none());
    let mut missing = weighted_sample();
    missing.data.positions[0].quote = None;
    let third = store.save(Some(&second), missing).unwrap();
    let mut lower = weighted_sample();
    lower.data.positions[0]
        .quote
        .as_mut()
        .unwrap()
        .peak
        .as_mut()
        .unwrap()
        .nav = 11000;
    let current = store.load().unwrap();
    assert!(lower.check_history(&current).is_err());
    assert!(store.save(Some(&third), lower).is_err());
    let mut older = weighted_sample();
    older.data.positions[0].quote.as_mut().unwrap().date =
        (today() - time::Duration::days(1)).to_string();
    assert!(store.save(Some(&third), older).is_err());
    store.save(Some(&third), weighted_sample()).unwrap();
    assert_eq!(store.load().unwrap().len(), 4);
}

#[test]
fn first_peak_cannot_undercut_observed_nav() {
    let tmp = tempfile::tempdir().unwrap();
    let store = Directory(
        tmp.path().canonicalize().unwrap(),
        File::open(tmp.path()).unwrap(),
    );
    let mut prior = weighted_sample();
    let quote = prior.data.positions[0].quote.as_mut().unwrap();
    quote.date = (today() - time::Duration::days(1)).to_string();
    quote.nav = 17000;
    quote.peak = None;
    let first = store.save(None, prior).unwrap();
    assert!(store.save(Some(&first), weighted_sample()).is_err());
    let mut valid = weighted_sample();
    valid.data.positions[0]
        .quote
        .as_mut()
        .unwrap()
        .peak
        .as_mut()
        .unwrap()
        .nav = 17000;
    store.save(Some(&first), valid).unwrap();
}

#[test]
fn omitted_peak_does_not_move_last_price_day_back() {
    let dir = tempfile::tempdir().unwrap();
    let store = Directory(
        dir.path().canonicalize().unwrap(),
        File::open(dir.path()).unwrap(),
    );
    let mut input = weighted_sample();
    let ago = |days| (today() - time::Duration::days(days)).to_string();
    input.data.positions[0].quote.as_mut().unwrap().date = ago(4);
    let first = store.save(None, input.clone()).unwrap();
    let mut gap = input.clone();
    let q = gap.data.positions[0].quote.as_mut().unwrap();
    q.date = ago(2);
    q.peak = None;
    let second = store.save(Some(&first), gap).unwrap();
    let q = input.data.positions[0].quote.as_mut().unwrap();
    q.date = ago(0);
    let peak = q.peak.as_mut().unwrap();
    peak.nav = 14000;
    peak.date = ago(2);
    assert!(store.save(Some(&second), input.clone()).is_err());
    input.data.positions[0]
        .quote
        .as_mut()
        .unwrap()
        .peak
        .as_mut()
        .unwrap()
        .date = ago(3);
    assert!(store.save(Some(&second), input.clone()).is_err());
    input.data.positions[0]
        .quote
        .as_mut()
        .unwrap()
        .peak
        .as_mut()
        .unwrap()
        .date = ago(1);
    let third = store.save(Some(&second), input.clone()).unwrap();
    let q = input.data.positions[0].quote.as_mut().unwrap();
    q.nav = 15000;
    let peak = q.peak.as_mut().unwrap();
    peak.nav = 15000;
    peak.date = ago(0);
    store.save(Some(&third), input).unwrap();

    let mut history = store.load().unwrap();
    // A previous build could persist an internally consistent report with
    // a peak dated before the most recent known price. Keep the files intact.
    let mut broken = history[2].clone();
    broken.snapshot.input.data.positions[0]
        .quote
        .as_mut()
        .unwrap()
        .peak
        .as_mut()
        .unwrap()
        .date = ago(3);
    broken.snapshot.report = broken.snapshot.input.evaluate(today()).unwrap();
    broken.checksum = digest(&broken.snapshot).unwrap();
    let path = store.0.join("000000000003.json");
    let bytes = serde_json::to_vec(&broken).unwrap();
    std::fs::write(&path, &bytes).unwrap();
    assert!(store.load().unwrap_err().to_string().contains("履歴 #3"));
    assert_eq!(std::fs::read(path).unwrap(), bytes);
    history.truncate(2);
    let quote = history[1].snapshot.input.data.positions[0]
        .quote
        .as_mut()
        .unwrap();
    quote.date = ago(4);
    quote.nav = 17000;
    let mut next = weighted_sample();
    let peak = next.data.positions[0]
        .quote
        .as_mut()
        .unwrap()
        .peak
        .as_mut()
        .unwrap();
    peak.date = ago(4);
    peak.nav = 17000;
    next.check_history(&history).unwrap();
    next.data.positions[0]
        .quote
        .as_mut()
        .unwrap()
        .peak
        .as_mut()
        .unwrap()
        .nav = 18000;
    assert!(next.check_history(&history).is_err());
}
