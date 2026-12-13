# ソース公開と依存ライブラリ

公開候補は `clearether/ce-manannan-mac-lir`。Switchbar と Velja は動作の調査に使った。両アプリのコードや画像は取り込んでいない。リポジトリ内のアイコンは新規生成したもの。ブラウザのロゴ、利用者のプロファイル、実際の URL 履歴は含めない。

## 直接依存

| ライブラリ | 用途 | 上流のライセンス表記 |
| --- | --- | --- |
| [gpui](https://github.com/zed-industries/gpui/blob/main/LICENSE-APACHE) | 画面描画、イベント | Apache-2.0 |
| [gpui_platform](https://github.com/zed-industries/gpui/blob/main/crates/gpui_platform/Cargo.toml) | macOS 統合 | Apache-2.0 |
| [async-channel](https://docs.rs/crate/async-channel/latest) | 受信イベントの受け渡し | Apache-2.0 または MIT |
| [block2](https://docs.rs/crate/block2/0.6.2) | 既定ブラウザの変更要求に対する完了通知 | MIT |
| [objc2](https://docs.rs/crate/objc2/0.6.5) | メニュー通知、ServiceManagement の状態照会と設定画面の表示 | MIT |
| [objc2-app-kit](https://docs.rs/crate/objc2-app-kit/0.3.2) | メニューバー、アプリアイコン、ファイルのドラッグ、既定の受け取り先の照会と変更要求 | Zlib または Apache-2.0 または MIT |
| [objc2-foundation](https://docs.rs/crate/objc2-foundation/0.3.2) | バンドルと起動情報の読取、表示済みフラグ | MIT |
| [serde_json](https://github.com/serde-rs/json/blob/master/Cargo.toml) | プロファイル一覧の読取と表示設定の保存 | MIT または Apache-2.0 |
| [url](https://github.com/servo/rust-url/blob/main/url/Cargo.toml) | URL 検査 | MIT または Apache-2.0 |

この表は各プロジェクトの上流の宣言の確認結果。ソースには Cargo の依存指定を置き、第三者ライブラリのソースを同梱しない。ce-manannan 自体のライセンスは未指定。[GitHub でのソース公開と利用許諾](https://docs.github.com/en/repositories/managing-your-repositorys-settings-and-features/customizing-your-repository/licensing-a-repository) は別途判断する。

## Apple Silicon 向けの依存確認

0.3.2 の `Cargo.lock` を使い、`aarch64-apple-darwin` を対象に確認した。`cargo metadata` の外部パッケージ342件はすべてライセンスを宣言している。`cargo tree --edges normal` でたどれる通常依存はバージョン別に270件。ビルド時だけの依存もあるため、342件すべてがアプリに含まれるわけではない。

MPL-2.0 を宣言する2件のうち、`cbindgen 0.28.0` は GPUI のビルド時に使う。`option-ext 0.2.0` はフォント処理からの通常依存で、[当該バージョンのソース](https://docs.rs/crate/option-ext/0.2.0/source/) を変更せずに使う。バイナリを外部配布する際は [Mozilla の FAQ](https://www.mozilla.org/en-US/MPL/2.0/FAQ/) と [MPL 第3条](https://www.mozilla.org/en-US/MPL/2.0/#responsibilities) に沿い、対象ソースの入手先を利用者に案内する。

## 公開前の確認

1. `Cargo.lock` をアプリのソースと一緒に管理する。`Scripts/setup.sh` で固定したバージョンの依存を取得する。
2. `Scripts/licenses.sh` で現在の Mac 向けの依存一覧を `build/dependencies.tsv` に出力する。未宣言は REVIEW と表示される。各バージョンに含まれる LICENSE、NOTICE、ソースや素材ごとの特記も確認する。一覧の生成だけで再配布の条件を満たしたとはみなさない。
3. バイナリを配布する場合は、実際に同梱する依存と素材について各条件を満たし、[Apache-2.0 第4条](https://www.apache.org/licenses/LICENSE-2.0#redistribution) などが求めるライセンス本文・表示・通知を同梱する。現行のパッケージはローカル試用向け。GitHub Actions はテストとビルド確認を行い、バイナリ公開は行わない。
