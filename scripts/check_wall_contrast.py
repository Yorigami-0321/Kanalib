#!/usr/bin/env python3
"""卡面文字渲染后对比度抽样（DQ-11）。

读取 `scripts/wall_contrast_shots.mjs` 产出的 crops + samples.json：
  - 背景色：裁剪块内出现次数最多的量化颜色（卡面压暗后的底）；
  - 文字色：亮度前 1% 像素的均值（白色标题/角标/次级行）；
  - 按 WCAG 2.x 相对亮度算对比度，正文目标 4.5:1。

用法：
  python scripts/check_wall_contrast.py .tmp/contrast

退出码：0 全部达标；1 有样本低于 4.5:1。
"""

from __future__ import annotations

import json
import pathlib
import statistics
import sys
from collections import Counter

from PIL import Image

TEXT_MIN = 4.5
TRIM = 3  # 裁剪时外扩的边距，统计时去掉，避免把邻居像素算进来


def channel(value: int) -> float:
    c = value / 255.0
    return c / 12.92 if c <= 0.03928 else ((c + 0.055) / 1.055) ** 2.4


def luminance(rgb: tuple[int, int, int]) -> float:
    return 0.2126 * channel(rgb[0]) + 0.7152 * channel(rgb[1]) + 0.0722 * channel(rgb[2])


def contrast(a: tuple[int, int, int], b: tuple[int, int, int]) -> float:
    la, lb = luminance(a), luminance(b)
    hi, lo = max(la, lb), min(la, lb)
    return (hi + 0.05) / (lo + 0.05)


def quantize(rgb: tuple[int, int, int]) -> tuple[int, int, int]:
    return (rgb[0] // 8 * 8, rgb[1] // 8 * 8, rgb[2] // 8 * 8)


def sample(path: pathlib.Path) -> tuple[tuple[int, int, int], tuple[int, int, int], float]:
    image = Image.open(path).convert("RGB")
    width, height = image.size
    pixels = []
    for y in range(TRIM, max(TRIM + 1, height - TRIM)):
        for x in range(TRIM, max(TRIM + 1, width - TRIM)):
            pixels.append(image.getpixel((x, y)))
    if not pixels:
        pixels = [image.getpixel((x, y)) for y in range(height) for x in range(width)]

    ordered = sorted(pixels, key=luminance)
    # 背景取低亮度分位（卡面压暗后的底），不用众数：亮图边缘往往是一整块纯色，
    # 反而会把被渐变压暗的底色挤成"少数派"。
    low = ordered[max(0, int(len(ordered) * 0.15)) : max(1, int(len(ordered) * 0.25))]
    background = tuple(round(sum(pixel[i] for pixel in low) / len(low)) for i in range(3))
    top = ordered[max(0, int(len(ordered) * 0.99)) :]
    foreground = tuple(round(sum(pixel[i] for pixel in top) / len(top)) for i in range(3))
    return foreground, background, contrast(foreground, background)


def main() -> int:
    root = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else ".tmp/contrast")
    data = json.loads((root / "samples.json").read_text(encoding="utf-8"))
    rows = []
    for item in data["samples"]:
        fg, bg, ratio = sample(root / item["file"])
        rows.append(
            {
                **item,
                "fg": list(fg),
                "bg": list(bg),
                "contrast": round(ratio, 2),
                "pass": ratio >= TEXT_MIN,
            }
        )

    by_kind: dict[str, list[float]] = {}
    for row in rows:
        by_kind.setdefault(row["kind"], []).append(row["contrast"])

    summary = {
        kind: {
            "count": len(values),
            "min": round(min(values), 2),
            "median": round(statistics.median(values), 2),
            "fail": sum(1 for value in values if value < TEXT_MIN),
        }
        for kind, values in sorted(by_kind.items())
    }
    failures = [row for row in rows if not row["pass"]]
    report = {"threshold": TEXT_MIN, "summary": summary, "failures": failures, "samples": rows}
    (root / "contrast-report.json").write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")

    print(json.dumps({"threshold": TEXT_MIN, "summary": summary}, ensure_ascii=False, indent=2))
    if failures:
        print(f"\n低于 {TEXT_MIN}:1 的样本 {len(failures)} 个：")
        for row in failures[:12]:
            print(f"  - {row['kind']:5s} {row['contrast']:>5.2f}  {row['text']!r}")
        return 1
    print("\n全部达标。")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
