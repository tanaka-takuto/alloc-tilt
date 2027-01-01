use super::*;
use sha2::{Digest, Sha256};
use std::{fs, io::Write, os::unix::fs::DirBuilderExt, path::PathBuf};

record!(Snapshot {
    version: u32,
    revision: usize,
    previous: String,
    as_of: String,
    saved_at: i64,
    input: Input,
    report: Report
});
record!(Entry {
    snapshot: Snapshot,
    checksum: String
});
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

pub struct Store(PathBuf);
impl Store {
    pub fn open(demo: bool) -> Result<Self> {
        let home = PathBuf::from(std::env::var_os("HOME").context("HOME が未設定です")?);
        ensure!(home.is_absolute(), "HOME は絶対パスで指定してください");
        let home = home.canonicalize()?;
        let path = home
            .join("Library/Application Support/Alloc Tilt")
            .join(if demo { "demo" } else { "portfolio" });
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&path)?;
        ensure!(
            path.canonicalize()? == path,
            "保存先にシンボリックリンクがあります。通常とデモは別フォルダにしてください"
        );
        ensure!(
            !path.ancestors().any(|p| p.join(".git").exists()),
            "Git 管理下には保存できません"
        );
        Ok(Self(path))
    }
    pub fn load(&self) -> Result<Vec<Entry>> {
        let mut paths = vec![];
        for f in fs::read_dir(&self.0)? {
            let f = f?;
            if f.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            ensure!(
                f.file_type()?.is_file(),
                "履歴フォルダに不明な項目があります"
            );
            paths.push(f.path());
        }
        paths.sort();
        let mut history: Vec<Entry> = vec![];
        for (n, p) in paths.iter().enumerate() {
            let revision = n + 1;
            ensure!(
                p == &self.0.join(format!("{revision:012}.json")),
                "履歴 {revision} の欠落またはファイル名異常です"
            );
            let entry: Entry = serde_json::from_slice(&fs::read(p)?)
                .with_context(|| format!("履歴 {revision} を読み込めません"))?;
            let s = &entry.snapshot;
            ensure!(
                s.version == 1
                    && s.revision == revision
                    && s.previous == history.last().map_or("", |h| &h.checksum)
                    && digest(s)? == entry.checksum
                    && s.input.calculate(parse(&s.as_of)?)? == s.report,
                "履歴 {revision} の整合性を確認できません"
            );
            history.push(entry);
        }
        Ok(history)
    }
    pub fn save(&self, expected: Option<&Entry>, input: Input) -> Result<Entry> {
        let history = self.load()?;
        ensure!(
            history.last().map(|e| &e.checksum) == expected.map(|e| &e.checksum),
            "履歴が変更されました。再読み込みしてください"
        );
        input.check_update(history.last())?;
        let date = today();
        let report = input.calculate(date)?;
        let snapshot = Snapshot {
            version: 1,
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
        let mut tmp = tempfile::NamedTempFile::new_in(&self.0)?;
        tmp.write_all(&serde_json::to_vec_pretty(&entry)?)?;
        tmp.as_file().sync_all()?;
        tmp.persist_noclobber(self.0.join(format!("{:012}.json", entry.snapshot.revision)))
            .map_err(|e| e.error)
            .context("履歴を追加できません。再読み込みしてください")?;
        fs::File::open(&self.0)?.sync_all()?;
        Ok(entry)
    }
}

impl Input {
    pub fn check_update(&self, last: Option<&Entry>) -> Result<()> {
        let Some(last) = last else { return Ok(()) };
        let old = &last.snapshot.input;
        ensure!(
            self.data.date >= old.data.date,
            "保有日が前回より古くなっています"
        );
        for h in &self.data.holdings {
            if let Some(prev) = old.data.holdings.iter().find(|v| v.product == h.product) {
                ensure!(
                    h.date >= prev.date,
                    "基準価額の日付が前回より古くなっています"
                );
            }
        }
        for a in &self.plan.assets {
            if old
                .plan
                .assets
                .iter()
                .any(|b| b.name == a.name && b.index == a.index)
                && let Some(m) = self.data.markets.iter().find(|m| m.asset == a.name)
                && let Some(prev) = old.data.markets.iter().find(|m| m.asset == a.name)
            {
                ensure!(
                    m.date >= prev.date
                        && if m.ath == prev.ath {
                            m.ath_date == prev.ath_date
                        } else {
                            m.ath > prev.ath
                                && (m.ath_date > prev.date
                                    || m.ath_date == m.date && m.date == prev.date)
                        },
                    "指数の日付・最高値が前回と矛盾しています"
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
        let store = Store(home.path().to_owned());
        let original = store.save(None, sample()).unwrap();
        let p = home.path().join("000000000001.json");
        std::fs::rename(&p, home.path().join(".backup")).unwrap();
        let mut other = sample();
        other.plan.assets[1].steps.clear();
        store.save(None, other).unwrap();
        assert!(store.save(Some(&original), sample()).is_err());
        assert_eq!(store.load().unwrap().len(), 1);
    }
}
