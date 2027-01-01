# Alloc Tilt

自分で決めた投資戦略に沿って、何をいくら売買するかを判断するための macOS アプリです。[使命と価値観（MVV）](docs/mvv.md)と[要件](docs/requirements.md)に開発方針をまとめています。

**まずは架空データで試せます。** セットアップ後に `cargo run --locked -- --demo` で起動し、「架空の設定を試す」→「計算して確認」→「履歴に保存」と進みます。例では総額100万円、海の株式の下落率22%、動的配分60%、買い増し10万円になります。履歴の日付を選ぶと当時の根拠を確認できます。再び `--demo` で起動すると最後の記録を表示します。

## 自分の戦略を設定する

1. 通常起動で「設定を始める」を選びます。現金と各資産の基本配分を合計100%にし、原資に「現金」か登録する資産名を指定します。
2. 資産ごとに指数、現在値、最高値、日付、取得元、基本配分、配分上限を入力します。上乗せが不要ならルールは空欄にします。段階の書き方は[計算仕様](docs/requirements.md)を参照してください。
3. 商品ごとに所属資産名、基準口数、数量、基準価額とその日付・取得元を入力します。未保有の商品は数量を0にできます。
4. 「計算して確認」で現在・基本・動的配分、差額と根拠を確認し、必要なら「入力に戻る」で直します。「履歴に保存」を押すまで編集は一時的です。売買額は目安です。最終判断と注文はご自身で行ってください。
5. 次回は「データ・戦略を編集」で更新します。外部AIが取り込んだ結果は「再読み込み」で確認します。


## 初回セットアップ

Xcode をインストールして初回起動を済ませ、Git と [rustup](https://rustup.rs/) を用意してください。リポジトリのルートで実行します。

```sh
script/setup.sh
script/check.sh
cargo run --locked
```

Rust は `rust-toolchain.toml` の 1.100.1、依存クレートは `Cargo.lock` に固定しています。初回はダウンロードが必要です。GPUI のシェーダーは実行時にコンパイルします。

セットアップはこのリポジトリの `core.hooksPath` を `.githook` に設定します。既存の hook がある環境では、実行前に `git config --show-origin --get core.hooksPath` で設定を確認してください。
Finder から使うには `script/app.sh` でローカル用の `target/Alloc Tilt.app` を作成します。更新時はアプリを閉じて再実行してください。入力欄には [GPUI のサンプル](docs/gpui-LICENSE-APACHE)を改変して使用しています。

## 外部AIから更新する

アプリは外部サービスへ接続しません。利用者が指定した取得先から、外部AIが確認できた値だけを入力します。認証情報や口座番号は入力しないでください。CLI の出力には保有データが含まれます。共有ログやリポジトリに残さず、許可された範囲でのみ扱ってください。

次の例は独立した一時フォルダで架空データを使い、同じ値で2件目を追加します。

```sh
cargo build --locked
(
  export HOME="$(mktemp -d)"
  bin=target/debug/alloc-tilt
  "$bin" sample | "$bin" calculate
  "$bin" --demo init
  "$bin" --demo template > "$HOME/update.json"
  "$bin" --demo validate < "$HOME/update.json"
  "$bin" --demo import < "$HOME/update.json"
  "$bin" --demo show
  "$bin" --demo history
  "$bin" --demo replay 1
)
```

通常利用では GUI で戦略を保存してから、通常の HOME で `--demo` を外し、次の順に実行します。

- `show` で `entry.snapshot.input.plan` の指数・尺度・商品・基準口数を確認します。`stale` が真ならデータ更新が必要です。
- `template` の出力のうち `data` だけを更新します。現金と保有数量は共通の `date` と `source`、`holdings` の基準価額は各 `nav` と `date`・`source`、`markets` の指数は各 `price` と `date`・`source`、最高値は `ath`・`ath_date`・`ath_source` に記載します。商品名と資産名はテンプレートの表記を保ってください。商品や指数の各レコードは項目名付きの JSON オブジェクトで渡します。値だけを並べた配列は受け付けません。
- `validate` に標準入力で渡して試算し、確認した同じ JSON を `import` に渡して追記します。競合時は再取得して変更点を確認します。自動再送はしません。出力切断時に標準エラーの `saved` が真なら保存は完了しています。結果が不明な場合も、再実行前に `history` と `show` を確認してください。成功時は標準出力に JSON、失敗時は標準エラーに JSON を返して非ゼロで終了します。
- `show` の `entry.snapshot.report.rows` から資産ごとの `trade`（円、正なら買い、負なら売り、0なら不要、現金は増減）と `matched`、配分上限、原資不足の有無を説明します。`history` は一覧、`replay N` は再計算で照合した記録です。`calculate` は `sample` と同じ構造の入力を保存せず計算します。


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
