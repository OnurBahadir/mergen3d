"""Reads and sets what the release needs of a Windows exe (PE32+).

    python tools/winexe.py subsystem FILE            prints console or windows
    python tools/winexe.py subsystem FILE windows    sets it (or console)
    python tools/winexe.py imports FILE              prints the DLLs it imports
    python tools/winexe.py check FILE windows        fails unless the exe has
                                                     that subsystem and needs no
                                                     Visual C++ runtime DLL

`mergen3d.exe` in the release zip is `mergen3d-cli.exe` with its subsystem set
to windows, so that it starts without a console window. Only the subsystem
field changes; the entry point stays `mainCRTStartup`, as Rust's own
`windows_subsystem = "windows"` leaves it.
"""

import struct
import sys
from pathlib import Path

SUBSYSTEMS = {"windows": 2, "console": 3}
# DLLs of the Visual C++ redistributable, which a clean Windows may not have.
REDISTRIBUTABLE = ("vcruntime", "msvcp", "concrt", "vccorlib")


class Pe:
    def __init__(self, data):
        if data[:2] != b"MZ":
            raise ValueError("not an exe: no MZ header")
        (pe,) = struct.unpack_from("<I", data, 0x3C)
        if data[pe : pe + 4] != b"PE\0\0":
            raise ValueError("not an exe: no PE header")
        (sections, optional_size) = struct.unpack_from("<H12xH", data, pe + 6)
        self.optional = pe + 24
        (magic,) = struct.unpack_from("<H", data, self.optional)
        if magic != 0x20B:
            raise ValueError(f"not a 64-bit exe (optional header magic {magic:#x})")
        self.data = data
        start = self.optional + optional_size
        self.sections = [
            struct.unpack_from("<8x4I", data, start + 40 * k) for k in range(sections)
        ]

    @property
    def subsystem(self):
        (value,) = struct.unpack_from("<H", self.data, self.optional + 68)
        return value

    def set_subsystem(self, value):
        struct.pack_into("<H", self.data, self.optional + 68, value)

    def offset(self, rva):
        for size, address, raw_size, raw in self.sections:
            if address <= rva < address + max(size, raw_size):
                return rva - address + raw
        raise ValueError(f"address {rva:#x} is in no section")

    def text(self, rva):
        start = self.offset(rva)
        return self.data[start : self.data.index(b"\0", start)].decode("ascii")

    def imports(self):
        # The import directory: the second data directory of PE32+.
        (rva, size) = struct.unpack_from("<II", self.data, self.optional + 112 + 8)
        if size == 0:
            return []
        names = []
        at = self.offset(rva)
        while True:
            entry = struct.unpack_from("<5I", self.data, at)
            if not any(entry):
                return names
            names.append(self.text(entry[3]))
            at += 20


def name_of(subsystem):
    for name, value in SUBSYSTEMS.items():
        if value == subsystem:
            return name
    return f"subsystem {subsystem}"


def main(args):
    if len(args) < 2 or args[0] not in ("subsystem", "imports", "check"):
        print(__doc__, file=sys.stderr)
        return 2
    path = Path(args[1])
    pe = Pe(bytearray(path.read_bytes()))
    if args[0] == "imports":
        print("\n".join(pe.imports()))
        return 0
    if args[0] == "subsystem" and len(args) == 2:
        print(name_of(pe.subsystem))
        return 0
    wanted = args[2] if len(args) > 2 else ""
    if wanted not in SUBSYSTEMS:
        print(f"the subsystem is windows or console, not {wanted!r}", file=sys.stderr)
        return 2
    if args[0] == "subsystem":
        pe.set_subsystem(SUBSYSTEMS[wanted])
        path.write_bytes(pe.data)
        print(f"{path}: {wanted}")
        return 0
    problems = []
    if pe.subsystem != SUBSYSTEMS[wanted]:
        problems.append(f"its subsystem is {name_of(pe.subsystem)}, not {wanted}")
    needed = [n for n in pe.imports() if n.lower().startswith(REDISTRIBUTABLE)]
    if needed:
        problems.append("it needs the Visual C++ runtime: " + ", ".join(needed))
    for problem in problems:
        print(f"{path}: {problem}", file=sys.stderr)
    if not problems:
        print(f"{path}: {wanted}, no Visual C++ runtime DLL")
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
