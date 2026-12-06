"""Compare the guarded Rust oracle with the pre-cutover Python formatting path."""

import argparse
from pathlib import Path

from tools import webapp_formatting as legacy


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("oracle_directory", type=Path)
    args = parser.parse_args()
    directory = args.oracle_directory
    source = (directory / "guarded-format-source.docx").read_bytes()
    rows = legacy.describe_rows(source, range(5))
    assert [row["formatCandidate"] for row in rows.values()] == [True, True, False, False, True]
    assert [(s["bold"], s["italic"]) for s in rows[0]["spans"]] == [(False, False), (False, True)]
    for name, slot, start, end in (("guardedFormat", 0, 1, 5), ("guardedWhole", 1, 0, 13)):
        previous = legacy.apply(source, slot, start, end, "bold", True)
        current = (directory / f"native-{name}.docx").read_bytes()
        assert current == previous, f"{name}: guarded output differs from legacy bytes"
        print(f"{name}: {len(current)} exact legacy DOCX bytes")
    for slot, start, end in ((1, 6, 7), (2, 0, 1), (3, 0, 1)):
        try:
            legacy.apply(source, slot, start, end, "bold", True)
        except ValueError:
            pass
        else:
            raise AssertionError(f"legacy admitted unsupported edit: {slot, start, end}")


if __name__ == "__main__":
    main()
