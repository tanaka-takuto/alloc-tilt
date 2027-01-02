# macOS 版を配布する

Apple Silicon、macOS 15 以降が対象です。配布はリポジトリを公開し、更新鍵を設定してから始めます。GitHub の非公開リポジトリを読む認証情報はアプリに含めません。

## 初回だけ行う準備

1. GitHub の Settings → Environments で `release` を作ります。Deployment branches and tags は Selected branches and tags を選び、**Branch の main だけ**を追加します。タグやワイルドカードは追加しません。自動配布に Required reviewers の追加は不要です。すでに承認や待機が設定されている環境は、その設定に従います。
   main のルールセットでは PR 経由の Squash マージ、最新ブランチでの GitHub Actions の `macos` と `pr-title` の成功を必須にし、削除と強制 push を禁止します。バイパスを許可しないでください。タグ `v*` は Actions からの作成を許可し、更新・削除を禁止します。マージされたコードが署名に使われるため、PR ではワークフロー、スクリプト、依存関係の変更も確認します。
2. 信頼できる Mac で次のコマンドを実行します。固定した [Sparkle 2.11.2](https://github.com/sparkle-project/Sparkle/releases/tag/2.11.2) の SHA-256 を検査してから、専用の Ed25519 鍵をキーチェーンで生成します。公開鍵を環境の **変数** `SPARKLE_PUBLIC_KEY` に登録します。

   ```bash
   source script/release/fetch.sh
   "$SPARKLE_DIR/bin/generate_keys" --account alloc-tilt
   ```

3. 秘密鍵は安全にバックアップします。キーチェーンの専用項目から、Base64 の値を環境の **シークレット** `SPARKLE_PRIVATE_KEY` に登録します。32 バイトのシードに対応します。コマンド引数、ログ、リポジトリ、Issue には貼り付けません。鍵を紛失した場合は更新を停止し、利用者に信頼できる経路で新しいアプリを再配布します。署名不一致の期限切れや鍵の自動切り替えは許可していません。

## 初回マージ後に配布が止まった場合

配布対象の PR がマージされ、main の macos ジョブが成功すると、署名ジョブの前に [環境](https://docs.github.com/en/rest/deployments/environments)と[デプロイ対象](https://docs.github.com/en/rest/deployments/branch-policies)を読み取り専用で検査します。main の保護が不足、環境が未作成、対象が main 以外を含む、または API を読めないときは plan ジョブで停止します。ワークフローが無保護の環境を新規作成することを避けるためです。

公開鍵や秘密鍵がなければ release ジョブが失敗します。鍵が一致しなければ署名段階で停止します。いずれの場合もタグと Release は作成されません。リポジトリや組織の変数・シークレットに同名の鍵を登録しないでください。環境の設定が欠けたときにそれらが代わりに使われるおそれがあります。

設定を完了したら Actions → CI から **main にマージされた SHA** の実行を開き、Re-run all jobs を選びます。PR の実行や feature ブランチの実行では配布されません。初回はタグを手動作成せず、同じ Cargo 版で再試行します。環境の承認待ちになったら対象のコミットを確認してください。

## 安定版を公開する

作業ブランチから main に PR を出し、タイトルを「種類: 変更内容」の形にします。例は `feat: 保存先を選べるようにする`、`fix(ui): 表示を直す` です。タイトルの編集時も再検査します。未分類はエラーです。

| 前回の安定版以降の PR タイトル | バージョン |
| --- | --- |
| 種類やスコープの直後に ! がある（例 `fix!: 履歴形式を変更する`） | major |
| feat | minor |
| fix、perf、refactor、revert、build、style、chore | patch |
| docs、test、ci のみ | 配布なし |

main の CI が成功すると、同じ SHA が main へのマージ済み PR と一致する場合だけ自動配布を計画します。直接 push 単独では配布しません。初回の配布には Cargo の版を使い、以降は前回配布から対象 SHA までの PR の最大の変更種別で版を決めます。配布計画時のタイトルを使うため、マージ後はタイトルを変更しないでください。

タグは CI が通ったコミットを指します。配布ジョブ内だけで Cargo.toml と Cargo.lock を決定した版にそろえて再テストし、設定の表示、アプリのバージョンと Sparkle の更新情報に使います。main やタグのソースに版の変更を書き戻しません。タグから再現するときは専用のクリーンな作業ツリーで `TAG=v1.2.3 node script/release/plan.mjs stamp` のように対象版を適用してください。

タグの push では署名しません。配布は[同じ待ち行列](https://docs.github.com/en/actions/how-tos/write-workflows/choose-when-workflows-run/control-workflow-concurrency)で計画から公開まで直列に処理します。[GITHUB_TOKEN によるタグ作成](https://docs.github.com/en/actions/how-tos/write-workflows/choose-when-workflows-run/trigger-a-workflow)で後続の push 処理が起動しないため、タグ作成と公開を同じ実行内で完了します。

失敗時は同じ SHA の実行を全ジョブ再実行してください。公開済みの版は再配布せず、同じ SHA の同じ版の自動生成した下書きのみ再開します。別の未配布タグがあると停止します。先にそのタグを作った main の CI を復旧してから、新しい SHA の実行をやり直します。古い実行が後から完了しても、新版を巻き戻しません。

Release のタイトルにはタグ名（例 `v0.3.0`）を使います。旧形式の下書きから再開した場合も、公開時にタイトルをタグ名にそろえます。

新しい下書きの作成時に、[GitHub の Generate release notes API](https://docs.github.com/en/rest/releases/releases#generate-release-notes-content-for-a-release) で変更一覧を生成します。初回は比較元を指定せず、以降は版の判定に使った前回の安定版タグを指定します。本文は生成した変更一覧から始め、末尾にコミット SHA の HTML コメントを付けます。配布対象と初回起動時の注意点は [README](../README.md) に記載しています。再試行時は末尾のコメントを照合し、下書きの本文をそのまま使います。

`node --test script/release/plan.test.mjs` で版の判定、タグの衝突、本文の生成、下書きからの再開をテストします。公開操作は代役の gh で検査し、GitHub 上にタグや Release は作りません。

ワークフローは版の一致、Rust の検査、使い捨て鍵による署名テストを経てアプリを作ります。コードをアドホック署名し、内包するフレームワークも検証します。ZIP と更新情報を別々に署名・検証してから、GitHub Releases に `Alloc-Tilt-arm64.zip` と `appcast.xml` を公開します。鍵の不足や不一致で公開は止まります。アップロード失敗時は下書きの状態と両ファイルを確認してください。最新版の更新情報は `releases/latest/download/appcast.xml` から取得するため、手動でプレリリースや旧版を Latest に指定しないでください。

[更新署名](https://sparkle-project.org/documentation/)はインストール済みのアプリが信頼する鍵と照合します。初回の配布元の本人確認には使えません。[Apple の起動時の確認](https://support.apple.com/ja-jp/102445)は有効なままです。現状は Developer ID 署名・公証を行いません。将来対応する場合は Apple Developer Program への加入、Developer ID Application 証明書と秘密鍵、公証用の認証情報を用意し、内側の実行ファイルから Hardened Runtime 付きで署名して公証とチケットの添付を済ませ、配布物を再検証してから更新用の署名を行います。

## 更新を手元で検証する

Xcode、Node.js、jq とログイン中の Mac が必要です。リポジトリのルートで実行します。

```bash
source script/release/fetch.sh
script/release/test.sh --launch
```

架空の Cocoa アプリが同じ更新処理と一時鍵を使い、ループバックから更新します。下書きの保護、「後で」、改変時の拒否と旧版の維持、1.0.0 から 1.1.0 への入れ替えと再起動を確認します。拒否テストでは署名エラーが出るのが正常です。`--launch` を省くと CI と同様にアプリの起動を省略します。本物の配布経路、初回の Gatekeeper、GPUI の操作は別途、空のテスト用アカウントで確認してください。

リリース前には設定の表示、オフラインでの起動、下書き保存後の再確認、ダウンロード失敗後の再試行、実際の旧版から更新後の履歴読み込みを確認します。更新はアプリ本体だけが対象です。履歴の互換性を維持し、履歴や保存先をアプリ内に置かないでください。
