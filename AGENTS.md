# ce-manannan-mac-lir

- ce-manannan は macOS の HTTP(S) リンクを手動で振り分けるアプリ。Rust と GPUI で実装する。
- 仕事用と個人用を取り違えないよう、キャンセル時や起動失敗時に別の宛先へ切り替えない。
- URL やプロファイルの履歴を記録しない。テストには合成データを使い、既定ブラウザやユーザーのプロファイルを変更しない。
- 着手時に rustc、cargo、rustfmt、Clippy と macOS SDK を確認し、不足があれば Scripts/setup.sh で開発環境を整える。
- 変更時は cargo test と Scripts/package_app.sh を実行する。確認できなかった項目は明記する。
- 公開対象はソースと独自素材。build/ と target/ 内の生成物、ローカルのブラウザデータをコミットしない。
