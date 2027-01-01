# Alloc Tilt

自分で決めた投資戦略に沿って、何をいくら売買するかを判断するための macOS アプリです。[使命と価値観（MVV）](docs/mvv.md)と[要件](docs/requirements.md)に開発方針をまとめています。

現在は Rust と GPUI で初期画面を実装した段階です。起動すると「Alloc Tilt」と表示し、ウィンドウを閉じると終了します。資産データの読み込みや保存、売買額の計算は未実装です。

## 初回セットアップ

Xcode をインストールして初回起動を済ませ、Git と [rustup](https://rustup.rs/) を用意してください。リポジトリのルートで実行します。

```sh
script/setup.sh
script/check.sh
cargo run --locked
```

Rust は `rust-toolchain.toml` の 1.100.1、依存クレートは `Cargo.lock` に固定しています。初回はダウンロードが必要です。GPUI のシェーダーは実行時にコンパイルします。

セットアップはこのリポジトリの `core.hooksPath` を `.githook` に設定します。既存の hook がある環境では、実行前に `git config --show-origin --get core.hooksPath` で設定を確認してください。

## 変更を確認する

- `cargo fmt --all` で整形し、`script/check.sh` で fmt、Clippy、テスト、ビルドを順に確認します。
- macOS のデスクトップで `cargo run --locked -- --smoke-test` を実行すると、2フレーム目に `GPUI reached the second frame` と出力して自動終了します。表示内容は通常起動で確認してください。
- コミット前にステージ済みの差分の空白とファイル名を確認し、一時コピーで fmt と Clippy を実行します。未ステージの変更は含みません。
- 件名は `chore: 開発環境を整える` の形式で書きます。関連 Issue があれば `fix(#123): 表示を修正する` のように記載できます。種類は build、chore、ci、docs、feat、fix、perf、refactor、revert、style、test です。
- push 前に送信する履歴のファイル名を検査し、各参照の先端でテストします。新しいブランチやタグでは全履歴を検査します。
- GitHub Actions は push と PR でチェックアウトしたツリーのファイル名と `script/check.sh` の内容を macOS で検査します。GUI 起動は手元で確認してください。

## 個人データを守る

実際の資産データはリポジトリの外に保管し、テストには架空のデータを使ってください。Issue、PR、ログ、画像にも実データを載せないでください。

Git の除外設定と hook は、拡張子が .json で始まるファイル（大文字小文字の違い、JSONL、バックアップを含む）、ルートの data/ と private/、.env と .env.* を対象にします。強制追加した場合も hook が拒否します。誤ってステージした場合は `git rm --cached -- 対象ファイル` で作業ファイルを残してステージから外せます。

検査はパスに基づきます。別名で保存したデータやコードに貼った値は検出できません。送信後に動く CI では漏えいを防げないため、push 前に履歴も確認してください。
