"""Regenerate the fixture from the pinned Debian source (see README.md)."""

import ctypes as c
import hashlib
from pathlib import Path
import struct
import sys


def bind(library, name, result, *params):
    function = getattr(library, name)
    function.restype = result
    function.argtypes = params
    return function


def subset(data, ranges=((0x20, 0x7E),), *, retain_names=True):
    hb = c.CDLL("libharfbuzz.so.0")
    hb_subset = c.CDLL("libharfbuzz-subset.so.0")
    ptr, uint = c.c_void_p, c.c_uint
    if bind(hb, "hb_version_string", c.c_char_p)() != b"10.2.0":
        raise SystemExit("Expected HarfBuzz 10.2.0")

    # HB_MEMORY_MODE_DUPLICATE: HarfBuzz owns its copy of the source bytes.
    source = bind(hb, "hb_blob_create_or_fail", ptr, c.c_char_p, uint, c.c_int, ptr, ptr)(
        data, len(data), 0, None, None
    )
    if not source:
        raise SystemExit("Could not load source")
    face = bind(hb, "hb_face_create", ptr, ptr, uint)(source, 0)
    options = bind(hb_subset, "hb_subset_input_create_or_fail", ptr)()
    if not options:
        raise SystemExit("Could not allocate subset options")
    unicodes = bind(hb_subset, "hb_subset_input_unicode_set", ptr, ptr)(options)
    add_range = bind(hb, "hb_set_add_range", None, ptr, uint, uint)
    for start, end in ranges:
        add_range(unicodes, start, end)
    # HB_SUBSET_SETS_NAME_ID: retain all original records, including license
    # and trademark notices; rename the face identification records below.
    if retain_names:
        name_ids = bind(hb_subset, "hb_subset_input_set", ptr, ptr, c.c_int)(options, 4)
        add_range(name_ids, 0, 14)
    result = bind(hb_subset, "hb_subset_or_fail", ptr, ptr, ptr)(face, options)
    if not result:
        raise SystemExit("Could not subset source")
    blob = bind(hb, "hb_face_reference_blob", ptr, ptr)(result)
    size = uint()
    address = bind(hb, "hb_blob_get_data", ptr, ptr, c.POINTER(uint))(blob, c.byref(size))
    output = c.string_at(address, size.value)
    for library, name, handle in (
        (hb, "hb_blob_destroy", blob),
        (hb, "hb_face_destroy", result),
        (hb_subset, "hb_subset_input_destroy", options),
        (hb, "hb_face_destroy", face),
        (hb, "hb_blob_destroy", source),
    ):
        bind(library, name, None, ptr)(handle)
    return output


def rename(table):
    names = {
        1: "Rocx Layout Fixture Sans",
        3: "RocxLayoutFixtureSans-Regular:2.004",
        4: "Rocx Layout Fixture Sans Regular",
        6: "RocxLayoutFixtureSans-Regular",
    }
    version, count, storage = struct.unpack_from(">HHH", table)
    assert version == 0
    records = bytearray()
    strings = bytearray()
    replaced = set()
    for platform, encoding, language, name_id, size, offset in struct.iter_unpack(
        ">6H", table[6 : 6 + 12 * count]
    ):
        text = table[storage + offset : storage + offset + size]
        if name_id in names:
            assert (platform, encoding, language) == (3, 1, 0x409)
            text = names[name_id].encode("utf-16-be")
            replaced.add(name_id)
        records += struct.pack(
            ">6H", platform, encoding, language, name_id, len(text), len(strings)
        )
        strings += text
    assert replaced == names.keys()
    return struct.pack(">HHH", version, count, 6 + len(records)) + records + strings


def pad(data):
    return data + bytes(-len(data) % 4)


def checksum(data):
    return sum(word for (word,) in struct.iter_unpack(">I", pad(data))) & 0xFFFFFFFF


def rename_font(data):
    # Repack the TrueType table directory and recompute both checksum levels.
    count = struct.unpack_from(">H", data, 4)[0]
    end = 12 + 16 * count
    directory = bytearray(data[:12])
    tables = bytearray()
    head = None
    for tag, _, offset, size in struct.iter_unpack(">4sIII", data[12:end]):
        table = data[offset : offset + size]
        position = end + len(tables)
        if tag == b"name":
            table = rename(table)
        elif tag == b"head":
            head = position
            table = table[:8] + bytes(4) + table[12:]
        directory += struct.pack(">4sIII", tag, checksum(table), position, len(table))
        tables += pad(table)
    assert head is not None
    output = directory + tables
    struct.pack_into(">I", output, head + 8, (0xB1B0AFBA - checksum(output)) & 0xFFFFFFFF)
    return output


def main():
    if len(sys.argv) != 3:
        raise SystemExit(f"Usage: {sys.argv[0]} SOURCE.ttf OUTPUT.ttf")
    source = Path(sys.argv[1]).read_bytes()
    if hashlib.sha256(source).hexdigest() != (
        "89c3c497f618fdaa0b2d1e98fef93582f28c71debd2c4a8cdf41f190ced2909d"
    ):
        raise SystemExit("Wrong source font; see README.md for the pinned source")
    Path(sys.argv[2]).write_bytes(rename_font(subset(source)))


if __name__ == "__main__":
    main()
