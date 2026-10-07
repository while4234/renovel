# Mobile UI adaptation contract

This is a long-term product rule for every mobile UI change:

> A mobile UI change is complete only after the narrow portrait layout is checked against vivo X90 Pro, iPhone 18 Pro, and iPhone 18 Pro Max reference sizes.

The implementation uses fluid CSS rather than device-name checks. The current reference envelope is:

| Reference device | Published display | Layout viewport used for review |
| --- | --- | --- |
| vivo X90 Pro | 1260 × 2800 px, 6.78 in | 390–420 CSS px Android portrait range |
| iPhone 18 Pro | 1206 × 2622 px, 6.3 in | about 402 pt portrait width |
| iPhone 18 Pro Max | 1320 × 2868 px, 6.9 in | about 440 pt portrait width |

The layout review must cover the actual interaction state being changed, including long Chinese labels, disabled and enabled actions, modal content, safe-area insets, keyboard/viewport resize, and long text wrapping. Touch targets remain at least 44 CSS px where the legacy workbench can support it. Do not add a fixed device-specific width that makes another target narrower; prefer `minmax(0, 1fr)`, `clamp()`, safe-area variables, and bounded `390–440 CSS px` portrait rules.

The current workbench acceptance rules are in `apps/ui/public/workbench/mobile.css`:

- chapter actions use three equal tracks so `查看原文`, `重新改写`, and `查看对比` remain complete on one row;
- mobile comparison hides the duplicate original column, removes the inset reading-panel border, and gives the rewritten text the full modal width;
- widths below 390 CSS px reduce the action gap and label size without hiding text.

Reference sources: [vivo X90 Pro specifications](https://www.vivo.com.cn/vivo/param/x90pro) and [Apple iPhone 18 Pro and iPhone 18 Pro Max technical specifications](https://www.apple.com/iphone-18-pro/specs/).
