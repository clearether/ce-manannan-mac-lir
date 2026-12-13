<img src="Resources/AppIcon.png" width="88" alt="白と青緑の帆を持つ船">

# ce-manannan

仕事とプライベートでブラウザを使い分けるための、小さな macOS 用リンク選択アプリです。メールやチャットからリンクを開くと、接続先とブラウザの候補が表示されます。Chrome などでは既存のプロファイルも選べます。メニューバーの帆船アイコンから、表示する候補を絞り込めます。

プロジェクト名は [Manannán mac Lir](https://en.wikipedia.org/wiki/Manann%C3%A1n_mac_Lir) に由来します。アイコンは、海の神の船をモチーフに、二つの行き先を色の違う帆で表しました。

## 対応範囲

| ブラウザ | 選べる単位 |
| --- | --- |
| Google Chrome、Microsoft Edge、Brave Browser、Vivaldi、Chromium | 標準の保存先にあるプロファイルごと |
| Safari、Firefox、Arc、Dia | ブラウザごと |

アプリは標準名のまま `/Applications`、`~/Applications`、`/System/Applications` に置いてください。候補を探すときと開く直前に、アプリ名とバンドル ID の組み合わせを確認します。ID が一致しないアプリにはリンクを渡しません。

プロファイルを読み取れなかった場合は「プロファイル指定なし」と表示します。そのブラウザで個別にオフにしたプロファイルがある場合は、意図しないプロファイルに開くのを防ぐため、一覧を取得できるまでブラウザ自体を候補から外します。仕事と個人の使い分けが必要なリンクでは、目的のプロファイル名を確認してから開いてください。

対象は macOS が既定のブラウザへ渡す HTTP・HTTPS リンクです。ブラウザ内部のページ遷移や独自の内蔵ブラウザで開くリンクは対象外です。同じプロファイルのどのウィンドウにタブを作成するかはブラウザが決めます。

## ビルド

対象は macOS 14 以降です。Apple の Command Line Tools、Rust stable、初回の依存取得用のネットワークが必要です。Rust が未導入の場合、`Scripts/setup.sh` は [rustup 公式](https://rust-lang.org/tools/install/) からツールチェーンを導入します。既存の rustup があれば stable と rustfmt、Clippy を整えます。

```sh
Scripts/setup.sh
export PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH"
cargo test --locked
Scripts/package_app.sh
```

`build/ce-manannan.app` が生成されます。ローカル用のアドホック署名です。Metal コンパイラがある Mac ではパッケージ時にシェーダーを事前コンパイルします。ほかの環境では GPUI の `runtime_shaders` を有効にして起動時にコンパイルします。

<details>
<summary>取得済みの依存だけでオフラインビルドする場合</summary>

GPUI 0.3.0 の Apple 向けビルド処理が `cargo metadata` を再実行し、未使用の `gpui_bench_metrics` などを要求することがあります。事前に `cargo fetch --locked` が完了していれば、以下の手順でキャッシュを利用できます。作業用の依存コピーは Git 対象外の `build/offline/` に作成されます。

```sh
(
  set -e
  mkdir -p build/offline
  cargo vendor --locked --offline "$PWD/build/offline/vendor" > build/offline/config.toml
  export CARGO_HOME="$PWD/build/offline" CARGO_NET_OFFLINE=true
  cargo test --locked
  Scripts/package_app.sh
)
```

</details>

## 使い方

### 候補を設定する

1. `build/ce-manannan.app` をダブルクリックします。起動後はメニューバーの帆船アイコン →「設定…」からも開けます。
2. 「リンクを開く候補」でブラウザごとにオン・オフを切り替えます。Chrome などでは一段下にプロファイルごとのスイッチがあります。例えば、Chrome の仕事用と個人用だけをオンにして Safari をオフにすると、選択画面はその2件になります。
3. 変更はその場で保存され、開いている選択画面にも反映されます。ブラウザ全体をオフにしても、個別の設定は保持します。新しく検出した候補は初期状態でオンです。
4. 設定画面を閉じてもアプリはメニューバーに残ります。終了するときは帆船アイコン →「ce-manannan を終了」を選びます。ログイン時の自動起動は登録しません。

設定は行のクリック、または ↑ ↓ や Tab で行を選んで Space で切り替えられます。ブラウザを追加したときやプロファイル名を変更したときは、メニューから「設定…」を開き直すと、リンクを保留したまま両画面の候補を更新できます。

### リンクを開く

既定のブラウザを変更する前に、プロジェクトのディレクトリから次のコマンドで試せます。Esc でリンクを開かずにキャンセルできます。

```sh
open -a "$PWD/build/ce-manannan.app" 'https://example.com/'
```

すべての候補をオフにしているときは「設定を開く」が表示されます。設定で候補をオンにしてから元の選択画面に戻ると、保留中のリンクを開けます。候補が1件でも明示的に選ぶまで開きません。

普段使う場合はアプリを終了し、「アプリケーション」フォルダに移動して一度起動します。[システム設定の「デスクトップと Dock」](https://support.apple.com/ja-jp/102362) で、デフォルトの Web ブラウザに ce-manannan を選択します。元に戻す場合は同じ場所で普段のブラウザを選びます。

| 選択画面の操作 | 動作 |
| --- | --- |
| クリック、数字の 1〜9 | 該当する候補で開く |
| 接続先にカーソルを重ねる | 省略されているホスト名を含め、接続先全体を確認 |
| ↑ ↓、Tab、Shift＋Tab | 選択を移動 |
| Return | 選択中の候補で開く |
| Esc | 現在のリンクをキャンセル |
| ⌘, | 設定を開く |
| ⌘W、閉じるボタン | 選択画面を閉じ、待機中のリンクもキャンセル |
| ⌘Q | アプリを終了 |

## プライバシーと公開

`~/Library/Application Support/ce-manannan/disabled.json` にオフにした項目の識別子だけを保存します。識別子にはブラウザ名と、必要な場合に `Default` や `Profile 1` を使います。プロファイルの表示名、メールアドレスは保存しません。プロファイルを削除して同じディレクトリが再利用されたときは、設定を確認してください。設定ファイルを読み取れない場合は候補の表示、転送、設定の上書きを止めます。ファイルの内容とアクセス権を確認して「設定…」を開き直してください。

アプリは URL や選択履歴をファイルに保存しません。画面にはスキーム、ホスト、必要な場合はポート番号を表示します。長い接続先は中央を省略し、末尾を残します。URL のクエリやフラグメントは表示せず、選択後に元の URL 全体を渡します。起動時に URL がプロセス引数に含まれる点と、ブラウザ側で履歴が残る点にはご注意ください。

- [調査・要件・設計と確認項目](docs/design.md)
- [依存ライブラリと公開時の確認事項](docs/dependencies.md)
- [アイコンの制作記録](docs/icon.md)
