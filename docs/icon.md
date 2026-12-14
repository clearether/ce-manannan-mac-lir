# ce-manannan のアイコン

内蔵の image_gen で新規生成。元画像は [AppIcon.png](../Resources/AppIcon.png)。パッケージ時に [Scripts/icon.sh](../Scripts/icon.sh) が `sips` で各解像度の PNG を作り、macOS 標準の `iconutil` で ICNS にまとめる。変換に失敗した場合はパッケージ作成を中止する。エラーの詳細は `build/icons/iconutil.log` で確認できる。

## 小さいアイコンの検証

16px と 32px の画像だけが壊れていても、最大サイズの画像を縮小すると正常に見える。そこで、生成した ICNS を `iconutil` で展開し、[Scripts/verify_icon.swift](../Scripts/verify_icon.swift) で等倍と 2 倍の計 10 枚を変換前の PNG と比較する。画像が欠けている、寸法が違う、または色の差が大きい場合はパッケージ作成を中止する。

比較には、sRGB の各色にアルファ値を乗じた RGBA 値を使う。画像ごとに全チャンネルの絶対差（0〜255）を平均し、8 までを許容する。macOS 27.2.1 での正常な変換では最大 3.64、手作業で ICNS を組み立てて色化けした 16px と 32px の画像ではそれぞれ 85.59、92.92 だった。

## 生成プロンプト

Use case: logo-brand. Create a single original, polished macOS app icon for ce-manannan, a tiny browser chooser inspired by the sea god's self-steering boat. Square 1024 x 1024, transparent outside the tile. One centered deep midnight navy blue rounded-square tile occupying 84% of canvas width with continuous corners and a fine polished rim. Inside, a very bold maritime emblem: two wind-filled triangular sails rising side by side with a narrow negative-space gap, the taller left sail luminous warm ivory, right sail vivid aqua. Together the two sails subtly suggest a navigation pointer and the choice of two destinations. Below, a single beautifully sweeping curved turquoise wave serves as the boat hull. Clean confident geometric silhouettes, softly beveled enamel with gentle directional light and restrained depth, crisp contrast and extremely legible at 32px. Straight-on orthographic, no tilt. No typography, no letters, no extra symbols or decorative dots, no computer, no surrounding scene, no mockup, no watermark.
