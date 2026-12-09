"""Offline integrity check for the UMAY OS R19 first-login ISO artifact."""

import hashlib
import re
import sys
from pathlib import Path

try:
    import pycdlib
except ImportError:
    sys.path.insert(0, r"D:\UMAY-VM-Lab\Adim4-ISO-Calisma\python")
    import pycdlib


def digest(path):
    with path.open("rb") as handle:
        return hashlib.file_digest(handle, "sha256").hexdigest()


class DigestSink:
    def __init__(self):
        self.hasher = hashlib.sha256()

    def write(self, data):
        self.hasher.update(data)
        return len(data)


def verify(iso, relative_path, original):
    reader = DigestSink()
    iso.get_file_from_iso_fp(reader, udf_path="/" + relative_path)
    expected = digest(original)
    actual = reader.hasher.hexdigest()
    if expected != actual:
        raise RuntimeError(f"Mismatch: {relative_path}: expected {expected}, found {actual}")
    print("VERIFIED", relative_path, flush=True)


def main(stage):
    media = stage / "media"
    iso_path = stage / "UMAY-OS-R19-Blobs-Koyu-FirstBoot-Test.iso"
    assert iso_path.is_file(), iso_path

    source = Path(
        r"C:\Users\fidan\Documents\ChatGPT\crminstaller\umay-installer"
        r"\src\bin\shared\desktop_apps.rs"
    ).read_text(encoding="utf-8")
    pattern = r'"([^"\r\n]+\.exe)"\s*,\s*(\d+)\s*,\s*"([a-f0-9]{64})"'
    packages = re.findall(pattern, source)
    assert len(packages) == 5, packages
    for filename, size, expected_hash in packages:
        path = media / "UMAY" / "Apps" / filename
        assert path.stat().st_size == int(size), filename
        assert digest(path) == expected_hash, filename

    iso = pycdlib.PyCdlib()
    iso.open(str(iso_path))
    try:
        ids = sorted(
            [iso.eltorito_boot_catalog.validation_entry.platform_id]
            + [section.platform_id for section in iso.eltorito_boot_catalog.sections]
        )
        assert ids == [0, 239], ids
        print("VERIFIED dual BIOS/UEFI boot catalogue", flush=True)

        for filename, _, _ in packages:
            relative = "UMAY/Apps/" + filename
            verify(iso, relative, media / relative)

        for relative in (
            "UMAY/Apps/release-apps-v1",
            "UMAY/umay-first-run.exe",
            "UMAY/GNOME-WALLPAPER-LICENSE.txt",
            "sources/boot.wim",
            "sources/install.wim",
        ):
            verify(iso, relative, media / relative)
    finally:
        iso.close()

    print("R19 ISO verified", iso_path, flush=True)
    print("ISO SHA256", digest(iso_path), flush=True)


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())
