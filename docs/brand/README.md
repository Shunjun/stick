# Stick 图标

![应用图标设计稿与浅色、深色菜单栏模拟效果](menu-preview.png)

[彩色设计稿](stick.png)用一张折成 S 的便签呼应 Stick，底色取自历史浮层。图中右侧是菜单栏的模拟效果。

macOS 菜单栏单独使用[单色矢量图](../../src-tauri/icons/macos/StickTemplate.svg)。透明画布按 22 × 22 点设计，导出 44 × 44 像素的黑色图形。应用在编译时嵌入 [PNG](../../src-tauri/icons/macos/StickTemplate.png)，由 AppKit 按菜单栏背景着色。

修改矢量图后，从仓库根目录重新导出菜单栏资源。

```sh
out=$(mktemp -d)
npm run tauri -- icon src-tauri/icons/macos/StickTemplate.svg --png 44 --output "$out"
mv "$out/44x44.png" src-tauri/icons/macos/StickTemplate.png
rmdir "$out"
```

<details>
<summary>彩色设计稿的生成提示词（内置图像生成工具）</summary>

Design one original polished macOS app icon, square 1:1, for Stick, a friendly, fast clipboard history utility that passes snippets between devices. One single icon floating on genuine transparency. Nothing else.
The icon is a bold warm vermilion-coral red rounded square with continuous-curvature corners, containing a beautifully simple WHITE folded-paper monogram S. The monogram is the entire idea: a wide strip of white sticky-note paper makes two opposite crisp folds to draw a confident, instantly legible, chunky geometric capital S. At the top a softly rounded wide horizontal white tab points right, in the middle a single short broad diagonal paper fold angles down to the right, at the bottom a matching wide horizontal white tab points left. Use a subtle pale blush shading only across the diagonal fold so we see it tuck under the bright white paper. The two open red notches should be generous and clear from a distance. It should read as an S at 16 pixels. The top and bottom tabs feel like two opposing paper slips. Beautifully balanced 180-degree rotational symmetry, distinctive silhouette, precise optical spacing. No other letters, no words.
Straight-on orthographic front view, centered, no tilt. A smooth rich red tile, slightly lighter coral #ff6065 toward the top, deepening into the app's #e8414e coral red and cherry #d82c42 at the bottom, with a fine soft edge highlight. The warm white S fills about 62 percent of the red tile width and 66 percent of its height. Restrained dimensionality from the folded paper and a very soft short ambient shadow directly beneath the paper. Graphic, minimal and tactile, like a high-end independent Mac productivity app. No noise or visible texture, no glassy glare, no bevels on the letter, no outline, no border, no additional graphic or pictogram, no background scene, no badges, no arrows, no mockup, no watermark. Make the red superellipse occupy 90 percent of the square canvas with equal transparent breathing space on all four sides. No solid background outside the red tile.

</details>
