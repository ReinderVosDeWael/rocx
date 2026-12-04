"""Report exact source-color bounds and quadrant orders in Writer PDF rasters."""

from collections import defaultdict
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory

from generate_inline_bmp import COLORS
from generate_inline_rotation import CASES


def pixels(path):
    with path.open("rb") as f:
        assert f.readline().strip() == b"P6"
        width, height = map(int, f.readline().split())
        assert f.readline().strip() == b"255"
        rgb = f.read()
        assert len(rgb) == 3 * width * height
    points = defaultdict(list)
    for index, color in enumerate(zip(rgb[::3], rgb[1::3], rgb[2::3])):
        if color in COLORS:
            points[color].append((index % width, index // width))
    if not points:
        return None
    coords = [point for group in points.values() for point in group]
    left, top = (min(axis) for axis in zip(*coords))
    right, bottom = (max(axis) + 1 for axis in zip(*coords))
    if len(points) != len(COLORS):
        return (left, top, right, bottom), None
    centers = []
    for color in COLORS:
        group = points[color]
        centers.append(tuple(sum(axis) / len(group) for axis in zip(*group)))
    order = sorted(
        range(len(COLORS)),
        key=lambda i: (centers[i][1] >= (top + bottom) / 2, centers[i][0]),
    )
    return (left, top, right, bottom), order


def main():
    here = Path(__file__).parent
    names = [f"physical-inline-rotation-{case}" for case in CASES]
    with TemporaryDirectory(prefix="rocx-writer-rotation-", dir="/tmp/opencode") as scratch:
        root = Path(scratch)
        subprocess.run(["libreoffice", "--version"], check=True)
        subprocess.run([
            "libreoffice", f"-env:UserInstallation={(root / 'lo').as_uri()}",
            "--headless", "--convert-to", "pdf", "--outdir", scratch,
            *(str(here / f"{name}.docx") for name in names),
        ], check=True, stdout=subprocess.DEVNULL)
        for name in names:
            subprocess.run([
                "pdftoppm", "-r", "144", str(root / f"{name}.pdf"), str(root / name),
            ], check=True)
            observed = [(p, ink) for p in sorted(root.glob(f"{name}-*.ppm"))
                        if (ink := pixels(p)) is not None]
            if name.endswith(("-diagonal", "-non-square")) and not observed:
                print(f"{name}: no exact source-color pixels at 144 dpi")
                continue
            (sheet, (bounds, order)), = observed
            if name.endswith(("-zero", "-quarter", "-half", "-three-quarter")):
                assert order is not None
            print(f"{sheet.stem}: bounds={bounds}, quadrant candidates={order}")


if __name__ == "__main__":
    main()
