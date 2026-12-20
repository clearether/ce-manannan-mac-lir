# 調査、要件定義、設計

## 目的と調査結果

外部アプリのリンクを仕事用と個人用のどちらに渡すか、その場で決められるようにする。[Switchbar](https://webcatalog.io/ja/switchbar) と [Velja](https://sindresorhus.com/velja) が提供する手動選択を参考にした。選択候補はメニューバーから設定し、リンクごとに利用者が開く先を選ぶ。自動振り分け、リンクの展開・書き換え、同期、アカウント機能は設けない。

[GPUI](https://gpui.rs/docs/) の macOS 実装は [Launch Services の URL イベント](https://github.com/zed-industries/gpui/blob/main/crates/gpui_platform_macos/src/platform.rs) を [Application::on_open_urls](https://docs.rs/gpui/latest/gpui/struct.Application.html#method.on_open_urls) に渡す。Rust と GPUI で一つのアプリにまとめる。Swift との連携用プロセスは不要。描画は Metal を利用する。[シェーダーのコンパイル方法](https://github.com/zed-industries/gpui/blob/main/crates/gpui_platform_apple/build.rs) はビルド環境に合わせる。

## 要件と処理

1. `Resources/Info.plist` の [CFBundleURLTypes](https://developer.apple.com/documentation/bundleresources/information-property-list/cfbundleurltypes) に http と https、`CFBundleDocumentTypes` に HTML と XHTML を宣言する。初回の通常起動では設定を開き、利用者が既定ブラウザの変更を選べる。URL を受信したときは選択画面を優先する。
2. `src/main.rs` で起動前にイベント受信を登録する。画面ができる前の通知はチャネルで受ける。`src/picker.rs` の待ち行列は、複数リンクを受信順に一件ずつ扱う。処理中に新しい URL が来ても、現在の候補が存在する限り同じ選択を保つ。
3. `src/browser.rs` が URL を検査する。認証情報付き、ホストなし、HTTP(S) 以外は受け付けない。表示には正規化済みのオリジンを使い、転送には受信した文字列を使う。長いオリジンは中央を省略し、ホスト末尾とポートを残す。ツールチップとアクセシビリティ用ラベルには省略前のオリジンを使う。
4. ブラウザを標準のアプリ配置先で探索する。Chromium 系は [ユーザーデータの保存先](https://chromium.googlesource.com/chromium/src/+/HEAD/docs/user_data_dir.md) の `Local State` にある [profile.info_cache](https://chromium.googlesource.com/chromium/src/+/bddfeda54e0f2d1d3cb4a3b1bed1ec3d28e1c1b2/chrome/common/pref_names.cc) を読む。対象は実在する通常ディレクトリの Default と Profile 数字。名前のほかに保存先の識別子を併記する。非表示、一時用、シンボリックリンクは候補から除外する。
5. 選択後にブラウザの識別子、プロファイルの存在と名前を再確認する。ブラウザ単位では `/usr/bin/open -a <app> -u <URL>` を使う。プロファイル単位では `open -n -a <app> --args` に [Chromium のプロファイル指定](https://chromium.googlesource.com/chromium/src/+/lkgr/chrome/common/chrome_switches.h) と URL を個別の引数として渡す。シェルを介さない。既定ブラウザへの再転送は行わない。
6. 転送中は重複入力を止める。クリック回数と表示中のリンクの通し番号を確認し、ダブルクリックの2回目や前のリンクに対する操作を無視する。起動要求の失敗時はエラーを表示し、リンクを保持して候補を再検出し、再選択を待つ。キャンセル時には起動しない。最後の処理後に選択画面を閉じ、次の URL を待つ。

候補の検出時と起動コマンドの作成時に、Foundation で XML またはバイナリの `Info.plist` を都度読み込み、[CFBundleIdentifier](https://developer.apple.com/documentation/bundleresources/information-property-list/cfbundleidentifier) と対応ブラウザの ID を大文字小文字を区別せず照合する。対応表の確認には [Apple のブラウザ情報](https://github.com/apple/password-manager-resources/blob/main/quirks/web-browser-extension-distribution-information.json) も利用した。識別子の欠落、型の不一致、値の不一致は拒否する。この照合は同名の別アプリへの誤転送を防ぐためのもので、ブラウザの署名や発行元の検証は行わない。

ブラウザの設定ファイルは内部仕様のため、将来変更される可能性がある。プロファイル指定の最終的な扱いはブラウザに依存する。`open` が成功した時点で分かるのは起動要求の受理まで。目的のプロファイルにタブが作られたかは実機で確認する。

## メニューバーと候補の設定

- `src/menu.rs` が AppKit の [NSStatusBar](https://developer.apple.com/documentation/appkit/nsstatusbar) に [NSStatusItem](https://developer.apple.com/documentation/appkit/nsstatusitem) を置く。項目とアクションの受信先はアプリの存続中保持する。メニューは「設定…」と「終了」。選択画面の生成失敗時のみ設定画面内に再試行ボタンを表示する。ブラウザのアイコンは設定画面を開くときに Mac 上のアプリから取得する。
- `src/main.rs` が URL、設定画面の表示、状態照会、終了のイベントを一つのチャネルから受け取り、画面ごとに一つのウィンドウを開く。ウィンドウを閉じた後のイベントでは必要な画面を作り直す。明示的に終了するまで常駐する。定期的なポーリングやログイン項目の登録は行わない。
- `src/settings.rs` はブラウザをまとめて切り替える行と、個別プロファイルの行を表示する。親をオフにすると子は操作不可になる。親を再びオンにすると以前の子の状態を復元する。候補の検出範囲は選択画面と共通。
- `src/preferences.rs` は無効にしたブラウザ名と「ブラウザ名/プロファイルディレクトリ」を JSON 配列で保存する。同名のプロファイルや別ブラウザの Default を区別し、表示名を変更しても設定を引き継ぐ。一時ファイルを書き込み、既存ファイルを置換する直前に再読込する。読取に失敗した場合や、別の操作で内容が変わっていた場合は置換を中止し、ディスク上の状態を再読込する。設定が読み取れない間は候補を表示しない。
- URL 受信時、設定表示時、起動失敗時に候補と設定を読み直し、GPUI の共有状態 `Catalog` 経由で両画面を同期する。リンク選択時にも設定ファイルを再確認し、変更があれば転送せずに一覧を更新する。候補が0件なら設定を開く操作を表示する。

### Chromium 系のプロファイルとアクセス許可

Chrome、Edge、Brave、Vivaldi、Chromium、Phi は同じ判定を使う。Phi の保存先は `~/Library/Application Support/com.phibrowser.Mac`。検出結果を「開ける候補」と「設定だけに出す理由」に分ける。理由はメモリ上の分類だけで、読み取ったファイルの内容やエラーの原文は表示・保存しない。

| 検出結果 | リンクの選択画面 | 設定画面 |
| --- | --- | --- |
| 通常のプロファイルがある | 有効な個別候補 | 親と子のスイッチ |
| `Local State` が存在しない | 個別にオフにした項目がない場合だけ「プロファイル指定なし」 | 従来の親スイッチ |
| 読み取り権限がない | 対象ブラウザを除外 | 対象名、目的、個別許可の手順、システム設定を開くボタン |
| その他の読み取り失敗、形式不正、有効な候補なし | 対象ブラウザを除外 | 原因別の案内。許可ボタンは出さない |

[macOS 27 のデータ保護](https://developer.apple.com/documentation/macos-release-notes/macos-27-release-notes?changes=latest_minor)を踏まえ、許可は利用者が「プライバシーとセキュリティ」→「ファイルとフォルダ」→「ce-manannan」でブラウザごとに選ぶ。複数のブラウザで拒否されても設定先は一つ。ボタンはこの画面を開くだけで、フルディスクアクセスを求めない。設定ウィンドウに戻ったら一覧を再検出し、実際に読み取れたときに案内を消す。許可を見送っても他の候補は使える。

起動直前には個別候補の存在と名前を照合する。「指定なし」もファイルの不在が続いている場合だけ許す。選択済みの候補が更新で消えたらリンクを保持し、別の候補で開くには選び直しを求める。設定画面がアクティブなままで自動更新が起きない場合に備え、問題がある間は「再読み込み」を表示する。[設計・実装・テストのレビュー記録](profile-review.md)も参照。

### Phi の起動

Phi 2.22.0（Chromium 158）で確認した。Phi は Swift のシェルから Chromium を起動し、`--` で始まらない起動引数を捨てる（[ChromiumLauncher.m](https://github.com/phibrowser/phibrowser-mac/blob/main/Sources/ChromiumBridge/ChromiumLauncher.m)）。そのため `open -n -a Phi.app --args --profile-directory=… <URL>` では、未起動時・起動中のどちらでも URL が開かない。`open -a Phi.app -u <URL>` は開くが、外部から受けたリンクは Phi の [URL ルール](https://github.com/phibrowser/phibrowser-mac/blob/main/docs/url-rules.md)と直前のウインドウでプロファイルが決まる。

Phi のプロファイルは「スペース」に結び付いている。[Phi.sdef](https://github.com/phibrowser/phibrowser-mac/blob/main/Resources/Phi.sdef) の `list spaces` は各スペースの `profileId`（`Default`、`Profile 1` など `Local State` と同じディレクトリ名）を返す。`src/phi.rs` は `/usr/bin/osascript` を次の順に呼ぶ。

1. `list windows` でウインドウを待つ（未起動時の復元待ちに最大10秒）。`list spaces` で対象プロファイルのスペースを集める。
2. いずれかのスペースを表示中のウインドウがあればそれを使う。なければ Phi を前面に出して `activate space` を送り、ウインドウの `activeSpaceId` が切り替わるまで最大3秒待つ。
3. `make new tab at window id <W>` でタブを作り、`list tabs` でタブ ID のスペースが対象プロファイルのものか確かめてから、そのウインドウを前面に出す。

どの段階でも失敗、拒否、形式不正、時間切れは起動失敗として扱い、別のウインドウやプロファイルで開き直さない。URL、スペース ID、ウインドウ番号はスクリプト本文に埋め込まず `on run argv` の引数で渡す。確認より前にタブが別のスペースへ入った場合、タブはすでに読み込みを始めている。失敗として報告するだけで閉じない。macOS の[オートメーションの許可](https://developer.apple.com/documentation/bundleresources/information-property-list/nsappleeventsusagedescription)が必要なので `NSAppleEventsUsageDescription` を宣言した。Phi の Phi Suite 命令は、命令名と成否を Phi 側の分析に送る。URL や ID は含まれない。

### 更新時のコード署名

macOS は署名に含まれる指定要件（Designated Requirement、DR）を使ってアプリの同一性を確認する。アドホック署名の DR はそのビルドの CDHash に依存する。今回の障害では、macOS が許可を記録した後、更新前の CDHash と現行版が一致せず、Chrome の一覧を読み取ったときに拒否へ戻った。[Apple TN3127](https://developer.apple.com/documentation/technotes/tn3127-inside-code-signing-requirements/) と [Apple DTS の開発用署名の推奨](https://developer.apple.com/forums/thread/739988)に従い、継続利用には Apple Development を推奨する。

- `Scripts/signing.sh` はキーチェーンの有効な Apple Development または Developer ID Application をフィンガープリントで選ぶ。40桁の SHA-1 は `codesign` に渡す証明書の選択子であり、秘密鍵は読み出さない。証明書の指定がある場合、欠落・期限切れ・利用不能時には失敗させる。
- 署名には `codesign` の標準 DR を使い、検証時にバンドル ID、Apple の信頼基点、指定した末端証明書を確認する。旧版と新版が互いの DR を満たすかも検査する。これにより証明書更新時にも署名の互換性を判定できる。署名の条件を緩めたり、アプリから macOS の許可記録を書き換えたりしない。
- 比較対象は存在する `/Applications/ce-manannan.app` と前回の出力先。旧版が証明書署名済みなら、アドホック署名への切り替えと互換性のない更新を拒否する。旧版がアドホック署名なら、初回移行や CDHash の変更を警告する。パッケージは一時ディレクトリで署名・検証してから出力する。
- `bash Scripts/test_signing.sh` は合成した実行ファイルで、片方向だけ一致する場合も含めて照合を検証する。CI は秘密鍵を使わない。実際の許可保持の検証には、同じ署名設定で作った内容の異なる2版を順に使い、初回に許可した対象のスイッチとプロファイル表示が更新後も維持されることを確認する。署名の互換性だけで OS の許可状態は保証できない。
- これはローカル用ビルドで、タイムスタンプ、配布用の公証、証明書の発行や自動更新は対象外。

### 署名変更後の復旧

更新後に「ファイルとフォルダ」でオンにしても、アプリに戻るたびにオフになる場合の手順。macOS 27.2.1 で、システムログに旧版の署名要件との不一致が記録されたケースで確認した。通常の更新時にリセットは不要。

1. 保留中のリンクを処理し、帆船メニューから ce-manannan を終了する。
2. 現在のユーザーの ce-manannan に対する他アプリのデータへの許可・拒否をリセットしてよい場合のみ、次のコマンドを実行する。Chrome 以外の対象も再許可が必要になる場合がある。[Apple のリセット手順](https://developer.apple.com/documentation/xcode/resetting-access-to-protected-resources-in-macos)のようにサービス名とバンドル ID の両方で対象を限定する。下記のサービス名を受け付けない OS では実行を中止する。

   ```sh
   /usr/bin/tccutil reset SystemPolicyAppDataDetailed com.github.clearether.ce-manannan
   ```

3. インストール先のアプリを開き直す。「ファイルとフォルダ」で使うブラウザをオンにして、ce-manannan に戻っても許可とプロファイルの表示が維持されることを確認する。

## 初期設定

`src/guide.rs` が設定画面の右側にリンクの受け取りとログイン時の起動を表示し、`src/setup.rs` がアプリの配置、既定の受け取り先、ログイン許可状態を確認する。「ログイン時に起動」の帆船をドラッグすると、`src/menu.rs` が AppKit に起動中のアプリのファイル URL とアイコンを渡す。`src/checks.rs` が状態照会をまとめ、古い結果による画面更新を抑止する。設定画面からリンク選択に切り替わったときは、受信時の状況を引き継いで意図しない Return による転送を防ぐ。詳しくは [設計・互換性と実機確認項目](setup-guide.md) を参照。

## 検証手順

- `cargo test --locked` で不正 URL、オリジン表示、壊れた設定、プロファイルの順序と同名表示、起動引数、候補の消失、複数 URL とキャンセルを検証する。合成データでブラウザの入れ替え、長い接続先の省略位置、連続クリック、親子の切り替え、名前の変更、全件オフ、保存と再読込、常駐中の設定ファイル破損、保存失敗も確認する。既定設定の変更や実ブラウザの起動は行わない。
- `Scripts/package_app.sh` でリリースビルド、アイコン生成、plist 構文検査、署名検証、実行ファイル種別と容量の確認を行う。
- Phi は未起動時と起動中、対象プロファイルのスペースを表示中のウインドウがある場合とない場合で、目的のスペースにだけタブが一つ増えるか確認する。初回のオートメーション許可を拒否した場合に失敗表示になることも確認する。
- 手動確認ではまず README の明示起動で Esc と閉じる操作を試す。次にブラウザの未起動時と起動中の両方で別々のプロファイルを選び、目的のプロファイルだけにタブが一つ増えるか確認する。
- 連続する二件を受信したときは、一件目を Esc で取り消し、二件目だけを開く。明暗両方の外観、長いホスト名、候補が七件以上のページ移動、メニューから終了したときにプロセスが残らないことも確認する。
- 設定と選択画面を両方閉じて、帆船アイコンが残ることを確認する。再度リンクを開き、設定画面で一部の候補をオフにする。候補数と選択画面の一致、全件オフからの復帰、子の状態の保持、アプリ再起動後の反映を確認する。確認後は元の設定に戻す。
