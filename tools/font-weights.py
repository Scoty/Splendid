"""Freeze the bundled variable Inter font at the web UI's weights/optical sizes."""
import sys
import json
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont
from fontTools import subset

WEIGHTS = (350, 400, 450, 500, 550, 600, 650, 700, 800)


def advances(font):
    units = font["head"].unitsPerEm
    metrics = font["hmtx"].metrics
    return {chr(codepoint): metrics[glyph][0] / units
            for codepoint, glyph in font.getBestCmap().items()}


def face(directory, weight, display):
    font = TTFont(directory / "font.ttf")
    axes = {axis.axisTag for axis in font["fvar"].axes} if "fvar" in font else set()
    values = {"wght": weight} if "wght" in axes else {}
    if "opsz" in axes:
        values["opsz"] = 32 if display else 14
    instance = instantiateVariableFont(font, values, inplace=False) if axes else font
    instance.save(directory / f"font-{'display-' if display else ''}{weight}.ttf")
    return advances(instance)


def is_hangul(codepoint):
    # Keep in sync with is_hangul() in src/renderer.rs, which routes these to font-kr.
    return (0x1100 <= codepoint <= 0x11FF or 0x3130 <= codepoint <= 0x318F
            or 0xA960 <= codepoint <= 0xA97F or 0xAC00 <= codepoint <= 0xD7A3
            or 0xD7B0 <= codepoint <= 0xD7FF)


def is_cjk(codepoint):
    return codepoint < 0xA000 or 0xF900 <= codepoint <= 0xFAFF or 0xFF00 <= codepoint <= 0xFFEF


def fallback(directory, path, keep, family, prefix, weight):
    font = TTFont(path)
    options = subset.Options()
    options.layout_features = []
    options.name_IDs = ["*"]
    subsetter = subset.Subsetter(options=options)
    subsetter.populate(unicodes=[codepoint for codepoint in font.getBestCmap() if keep(codepoint)])
    subsetter.subset(font)
    instance = instantiateVariableFont(font, {"wght": weight}, inplace=False)
    # Derived subsets use their own family name while retaining copyright/license tables.
    style = "Regular" if weight == 400 else "Medium"
    for name_id, value in [(1, family), (2, style), (4, f"{family} {style}"),
                           (6, f"{family.replace(' ', '')}-{style}"), (16, family), (17, style)]:
        instance["name"].setName(value, name_id, 3, 1, 0x409)
    instance.save(directory / f"{prefix}-{weight}.ttf")
    return advances(instance)


def main():
    directory = Path(sys.argv[1])
    # Every face is independent, so they are built on all cores. The CJK faces take longest
    # (each subsets the whole of Noto Sans SC), so they start first.
    with ProcessPoolExecutor() as pool:
        # Noto Sans SC carries no Hangul syllables; Korean comes from Noto Sans KR.
        cjk = {weight: pool.submit(fallback, directory, sys.argv[2], is_cjk, "Splendid CJK",
                                   "font-cjk", weight) for weight in (400, 500)}
        hangul = {weight: pool.submit(fallback, directory, sys.argv[3], is_hangul, "Splendid KR",
                                      "font-kr", weight) for weight in (400, 500)}
        faces = {f"{'display-' if display else ''}{weight}": pool.submit(face, directory, weight, display)
                 for weight in WEIGHTS for display in (False, True)}
        metrics = {name: future.result() for name, future in faces.items()}
        for weight in (400, 500):
            metrics[f"fallback-{weight}"] = {**cjk[weight].result(), **hangul[weight].result()}
    (directory / "font-metrics.json").write_text(json.dumps(metrics, ensure_ascii=False), encoding="utf8")


if __name__ == "__main__":
    main()
