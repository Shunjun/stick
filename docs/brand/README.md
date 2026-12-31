# Stick 图标

![Stick 应用图标与浅色、深色菜单栏模拟效果](menu-preview-rounded.png)

[应用图标](stick-rounded.png)用一张折成 S 的便签呼应 Stick，底色取自历史浮层。左上和右下的折角沿圆弧卷回，折痕下方的阴影向中间逐渐淡出。可对照[初稿](stick.png)和[初版菜单栏预览](menu-preview.png)查看变化。

在仓库根目录运行 `npm run icons`，从 `stick-rounded.png` 重新生成桌面、Android 和 iOS 图标。桌面保留透明边距，iOS 和 Android 自适应图标由系统裁切外形。换用不同尺寸或底色的原图时，请同步调整 [导出脚本](../../scripts/icons.mjs) 的裁切范围与边缘颜色。

## macOS 菜单栏

macOS 菜单栏单独使用[单色矢量图](../../src-tauri/icons/macos/StickTemplate.svg)。两端完全不透明，中间斜带的不透明度为 78%，用明暗区分折面。透明画布按 22 × 22 点设计，导出 44 × 44 像素的黑色图形。应用在编译时嵌入 [PNG](../../src-tauri/icons/macos/StickTemplate.png)，由 AppKit 按菜单栏背景着色。

修改矢量图后，从仓库根目录重新导出菜单栏资源。

```sh
out=$(mktemp -d)
npm run tauri -- icon src-tauri/icons/macos/StickTemplate.svg --png 44 --output "$out"
mv "$out/44x44.png" src-tauri/icons/macos/StickTemplate.png
rmdir "$out"
```

<details>
<summary>圆弧折角的编辑提示词（内置图像生成工具，输入为初稿 stick.png）</summary>

Edit the attached Stick app icon. One targeted refinement to the folded white S, keeping the identity. Image 1 is the edit target. Keep the existing coral-to-cherry red rounded square, same proportions, same scale, straight front view and equal transparent outer margins. Keep the two bright white horizontal pill-ended paper tabs, and keep the single pale blush diagonal strip connecting them.

Refine BOTH places where that diagonal paper strip bends back under a white tab. At the upper-left elbow and the lower-right elbow, remove the awkward short flat vertical steps and abrupt pointy corners. Replace each with a graceful continuous radiused bend where the paper curls smoothly back on itself. Keep the flat horizontal white faces. Let the crease at each end turn in a gentle short curve, with a precise, soft occlusion shadow on the folded-under paper that fades into almost white at the middle of the diagonal. The outer edges must be tangent-smooth, with no hard kink where the diagonal meets the side. Also soften the inner tips of the two open red notches by a small radius. Leave generous red counterspace. Match the two bends precisely under 180-degree rotation. It should look as if a single broad strip of thick matte white paper really wraps around two soft bends, an elegant folded S, simple and legible at 16 pixels.

Preserve the original overall S size, orientation, color palette and restrained depth. Do not redesign the symbol. No extra folds, no holes, no separate paper pieces, no lines, outlines, glossy bevels, glare, visible texture, lettering, text or mockup. A single crisp high-resolution square icon with truly transparent background outside the tile. Clean, perfectly smooth perimeter with no red halo or external glow.

</details>

<details>
<summary>初稿的生成提示词（内置图像生成工具）</summary>

Design one original polished macOS app icon, square 1:1, for Stick, a friendly, fast clipboard history utility that passes snippets between devices. One single icon floating on genuine transparency. Nothing else.
The icon is a bold warm vermilion-coral red rounded square with continuous-curvature corners, containing a beautifully simple WHITE folded-paper monogram S. The monogram is the entire idea: a wide strip of white sticky-note paper makes two opposite crisp folds to draw a confident, instantly legible, chunky geometric capital S. At the top a softly rounded wide horizontal white tab points right, in the middle a single short broad diagonal paper fold angles down to the right, at the bottom a matching wide horizontal white tab points left. Use a subtle pale blush shading only across the diagonal fold so we see it tuck under the bright white paper. The two open red notches should be generous and clear from a distance. It should read as an S at 16 pixels. The top and bottom tabs feel like two opposing paper slips. Beautifully balanced 180-degree rotational symmetry, distinctive silhouette, precise optical spacing. No other letters, no words.
Straight-on orthographic front view, centered, no tilt. A smooth rich red tile, slightly lighter coral #ff6065 toward the top, deepening into the app's #e8414e coral red and cherry #d82c42 at the bottom, with a fine soft edge highlight. The warm white S fills about 62 percent of the red tile width and 66 percent of its height. Restrained dimensionality from the folded paper and a very soft short ambient shadow directly beneath the paper. Graphic, minimal and tactile, like a high-end independent Mac productivity app. No noise or visible texture, no glassy glare, no bevels on the letter, no outline, no border, no additional graphic or pictogram, no background scene, no badges, no arrows, no mockup, no watermark. Make the red superellipse occupy 90 percent of the square canvas with equal transparent breathing space on all four sides. No solid background outside the red tile.

</details>
