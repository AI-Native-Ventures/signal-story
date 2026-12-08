#!/usr/bin/env python3
"""Build the compact South African GeoNames place list.

Run from any directory with:

    python3 desktop/src/features/discovery/data/build_south_african_places.py

Optional local inputs can be supplied with --za-zip and --admin1. The builder
keeps feature-class P names, WGS84 points rounded to three decimal places, and
their GeoNames admin1 province. Other columns are discarded.
"""

from __future__ import annotations

import argparse
from io import BytesIO, TextIOWrapper
import json
from pathlib import Path
from urllib.request import Request, urlopen
from zipfile import ZipFile


HERE = Path(__file__).resolve().parent
OUTPUT = HERE / "south-african-places.json"
ZA_URL = "https://download.geonames.org/export/dump/ZA.zip"
ADMIN1_URL = "https://download.geonames.org/export/dump/admin1CodesASCII.txt"
MAX_ZA_BYTES = 20_000_000
MAX_ADMIN1_BYTES = 4_000_000
MAX_OUTPUT_BYTES = 400_000


def read_source(path: Path | None, url: str, limit: int) -> bytes:
    if path is not None:
        with path.open("rb") as source:
            content = source.read(limit + 1)
    else:
        request = Request(url, headers={"User-Agent": "Colony Discovery data builder/1.0"})
        with urlopen(request, timeout=30) as response:
            content = response.read(limit + 1)
    if len(content) > limit:
        raise ValueError(f"Source exceeded the {limit}-byte limit: {url}")
    return content


def admin1_names(source: bytes) -> dict[str, str]:
    names: dict[str, str] = {}
    for line in source.decode("utf-8").splitlines():
        fields = line.split("\t")
        if len(fields) < 2 or not fields[0].startswith("ZA."):
            continue
        names[fields[0][3:]] = fields[1]
    return names


def build(za_source: bytes, admin1_source: bytes) -> bytes:
    provinces = admin1_names(admin1_source)
    with ZipFile(BytesIO(za_source)) as archive:
        with TextIOWrapper(archive.open("ZA.txt"), encoding="utf-8") as source:
            selected = []
            for line in source:
                row = line.rstrip("\n").split("\t")
                if len(row) >= 11 and row[6] == "P" and row[10] in provinces:
                    selected.append(row)
    province_codes = sorted({row[10] for row in selected})
    province_names = [provinces[code] for code in province_codes]
    province_indexes = {code: index for index, code in enumerate(province_codes)}

    places = [
        [
            row[1],
            round(float(row[4]) * 1000),
            round(float(row[5]) * 1000),
            province_indexes[row[10]],
        ]
        for row in selected
    ]
    places.sort(key=lambda place: (place[3], place[0].casefold(), place[1], place[2]))
    content = json.dumps(
        {"regions": province_names, "places": places},
        ensure_ascii=False,
        separators=(",", ":"),
    ).encode("utf-8")
    if len(content) >= MAX_OUTPUT_BYTES:
        raise ValueError(
            f"Generated asset is {len(content)} bytes; limit is below {MAX_OUTPUT_BYTES}"
        )
    return content + b"\n"


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--za-zip", type=Path, help="use a local GeoNames ZA.zip")
    parser.add_argument("--admin1", type=Path, help="use a local admin1CodesASCII.txt")
    args = parser.parse_args()

    za_source = read_source(args.za_zip, ZA_URL, MAX_ZA_BYTES)
    admin1_source = read_source(args.admin1, ADMIN1_URL, MAX_ADMIN1_BYTES)
    content = build(za_source, admin1_source)
    OUTPUT.write_bytes(content)
    print(f"Wrote {OUTPUT} ({len(content)} bytes)")


if __name__ == "__main__":
    main()
