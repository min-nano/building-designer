"""見本を IFC に書き出し、スキーマと立体の位置を IfcOpenShell で確かめる。

使い方: pip install ifcopenshell pytest && python scripts/check_ifc.py
"""

import logging
import pathlib
import subprocess
import sys
import tempfile

import ifcopenshell
import ifcopenshell.geom
import ifcopenshell.validate

root = pathlib.Path(__file__).resolve().parent.parent
folder = pathlib.Path(tempfile.mkdtemp())


def export(example):
    out = folder / f"{example}.ifc"
    subprocess.run(
        ["cargo", "run", "-q", "-p", "bd-cli", "--", "export", "ifc", f"examples/{example}", "-o", str(out)],
        cwd=root, check=True,
    )
    return ifcopenshell.open(str(out))


class Collect(logging.Handler):
    def __init__(self):
        super().__init__()
        self.records = []

    def emit(self, record):
        self.records.append(record.getMessage())


collect = Collect()
logger = logging.getLogger("ifc")
logger.addHandler(collect)
problems = []

settings = ifcopenshell.geom.settings()
settings.set("use-world-coords", True)


def extent(e):
    v = ifcopenshell.geom.create_shape(settings, e).geometry.verts
    return [(round(min(v[i::3]) * 1000, 1), round(max(v[i::3]) * 1000, 1)) for i in range(3)]


# 見本ごとに、名前 → 占める範囲 mm(X、Y、設計GLからのZ)。見本の入力から手で求めた値
expected = {}
expected["sample-2x2"] = {
    "柱:1FL_C1": [(-60, 60), (-60, 60), (522, 5842)],  # 通し柱
    "柱:1FL_C5": [(850, 970), (-60, 60), (522, 3082)],  # 胴差 240 の下端まで
    "木梁:土台:1FL_D1": [(-60, 3700), (-60, 60), (402, 522)],
    "木梁:床大梁:2FL_G5": [(1760, 1880), (60, 3580), (3052, 3322)],  # 胴差の面で止まる
    "木梁:小屋梁:RFL_R5": [(1760, 1880), (60, 3580), (5812, 6022)],
    "面材:1FL_W1_1": [(0, 910), (-69, -60), (522, 3322)],  # 南の屋外側
    "面材:1FL_W5_1": [(-69, -60), (0, 1820), (522, 3322)],  # 西の屋外側
    "筋かい:1FL_W9": [(60, 850), (3617.5, 3662.5), (522, 3082)],
    # 壁に沿う胴差 G2(せい 180)の下端まで。端の柱に直交する G3(せい 240)は関係しない
    "筋かいダブル:1FL_W8": [(3617.5, 3662.5), (2790, 3580), (522, 3142)],
}
# 斜めの壁は (5460, 0) と (6370, 455) を結ぶ。壁に沿う向きは (0.8944, 0.4472)、外向きは (0.4472, -0.8944)。
# 120 角の柱は壁に直交する向きに 60 × (0.8944 + 0.4472) = 80.5 mm 張り出すので、合板 9 mm はその外に付く。
# 南西の角は X 5460 + 80.5 × 0.4472、Y -89.5 × 0.8944。北東の角は X 6370 + 89.5 × 0.4472、Y 455 - 80.5 × 0.8944
expected["sample-slanted"] = {
    "面材:1FL_W3_1": [(5496, 6410), (-80, 383), (522, 3322)],
}

for example, boxes in expected.items():
    collect.records.clear()
    model = export(example)
    ifcopenshell.validate.validate(model, logger, express_rules=True)
    problems += [f"{example}: {x}" for x in collect.records]
    elements = model.by_type("IfcElement")
    found = {e.Name: extent(e) for e in elements}
    for name, box in boxes.items():
        # 斜めの壁の期待値は 1 mm に丸めて書く
        near = 1 if example == "sample-slanted" else 0
        here = found.get(name)
        if here is None or any(abs(a - b) > near for p, q in zip(here, box) for a, b in zip(p, q)):
            problems.append(f"{example} {name}: {here} (期待 {box})")
    print(f"{example}: 部材 {len(elements)} 件")

print(f"問題 {len(problems)} 件")
print("\n".join(problems))
sys.exit(bool(problems))
