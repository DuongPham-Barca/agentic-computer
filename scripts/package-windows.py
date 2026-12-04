"""Package the Windows x64 CLI, fixture, and verified demo files."""

import argparse
import json
import os
from pathlib import Path
import struct
import tempfile
from zipfile import ZIP_DEFLATED, ZipFile

ROOT = Path(__file__).resolve().parent.parent


def require_x64_executable(path: Path) -> None:
    with path.open("rb") as executable:
        if executable.read(2) != b"MZ":
            raise ValueError(f"{path} is not a PE executable")
        executable.seek(0x3C)
        header = int.from_bytes(executable.read(4), "little")
        executable.seek(header)
        if executable.read(4) != b"PE\0\0" or executable.read(2) != struct.pack("<H", 0x8664):
            raise ValueError(f"{path} is not a Windows x64 executable")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bin-dir", type=Path, required=True)
    parser.add_argument("--workflow", type=Path, required=True)
    parser.add_argument("--acceptance", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()

    binaries = [args.bin_dir / name for name in ("agentic-computer.exe", "agentic-service-fixture.exe")]
    for binary in binaries:
        require_x64_executable(binary)
    if json.loads(args.workflow.read_text(encoding="utf-8"))["schema_version"] != 1:
        raise ValueError("The demo requires a workflow v1 file")
    json.loads(args.acceptance.read_text(encoding="utf-8"))

    entries = [
        *((binary.name, binary) for binary in binaries),
        ("README.md", ROOT / "docs/WINDOWS-DEMO.md"),
        ("demo/workflow.json", args.workflow),
        ("demo/params.json", ROOT / "examples/service-request.params.json"),
        ("acceptance.json", args.acceptance),
    ]
    args.output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(dir=args.output.parent) as temporary:
        with ZipFile(temporary, "w", compression=ZIP_DEFLATED) as package:
            for name, source in entries:
                package.write(source, name)
        temporary.flush()
        os.link(temporary.name, args.output)
    print(args.output.resolve())


if __name__ == "__main__":
    main()
