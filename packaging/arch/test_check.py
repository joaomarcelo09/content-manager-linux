import json
import tarfile
import tempfile
import unittest
from pathlib import Path

import check


def members():
    result = []
    for name in check.METADATA | check.PAYLOAD.keys():
        entry = tarfile.TarInfo(name)
        entry.mode = 0o755 if name == check.BINARY else 0o644
        result.append(entry)
    return result


class PackagingTests(unittest.TestCase):
    def test_frontend(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            assets = root / "dist/assets"
            assets.mkdir(parents=True)
            (root / "src").mkdir()
            (root / "src/circuit.svg").write_text("<svg/>")
            (root / "dist/index.html").touch()
            (assets / "index-a.js").touch()
            (assets / "index-b.css").touch()
            circuit = assets / "circuit-c.svg"
            circuit.write_text("<svg/>")
            check.frontend(root)
            extra = assets / "index-a.js.map"
            extra.touch()
            with self.assertRaises(ValueError):
                check.frontend(root)
            extra.unlink()
            circuit.write_text("unknown")
            with self.assertRaises(ValueError):
                check.frontend(root)

    def test_package_info(self):
        info = ["pkgname = cm-internal", "pkgver = 0.1.0-1", "arch = x86_64"]
        info += ["depend = " + name for name in
                 ("glibc", "gcc-libs", "gtk3", "webkit2gtk-4.1", "libsoup3", "hicolor-icon-theme")]
        check.check_info(info)
        for invalid in [info[:-1], info + ["license = unsupported"], info + ["depend = steam"]]:
            with self.assertRaises(ValueError):
                check.check_info(invalid)

    def test_expected_payload(self):
        check.check_members(members())

    def test_unexpected_entries(self):
        for name in [".team/run", ".INSTALL", "../private", "usr/bin/practice",
                     "tests/fixture", "usr/share/game/acs.exe", "usr/bin/cm-internal"]:
            with self.subTest(name=name), self.assertRaises(ValueError):
                check.check_members(members() + [tarfile.TarInfo(name)])

    def test_missing_entry(self):
        with self.assertRaises(ValueError):
            check.check_members(members()[1:])

    def test_unsafe_executable(self):
        for field, value in [("type", tarfile.SYMTYPE), ("type", tarfile.LNKTYPE),
                             ("mode", 0o4755), ("mode", 0o644), ("uid", 1000)]:
            entries = members()
            binary = next(entry for entry in entries if entry.name == check.BINARY)
            setattr(binary, field, value)
            with self.subTest(field=field, value=value), self.assertRaises(ValueError):
                check.check_members(entries)

    def test_desktop(self):
        text = Path(__file__).with_name("cm-internal.desktop").read_text()
        check.check_desktop(text)
        for extra in [" %U", " --debug", "\nActions=Launch;"]:
            with self.assertRaises(ValueError):
                check.check_desktop(text.replace("Exec=/usr/bin/cm-internal",
                                                 "Exec=/usr/bin/cm-internal" + extra))

    def test_capabilities(self):
        path = Path(__file__).resolve().parents[2] / "src-tauri/capabilities/main.json"
        capability = json.loads(path.read_text())
        check.check_capability(capability)
        for change in [{"remote": {"urls": ["*"]}}, {"windows": ["*"]}, {"local": False},
                       {"permissions": check.PERMISSIONS + ["shell:default"]}]:
            with self.assertRaises(ValueError):
                check.check_capability(capability | change)


if __name__ == "__main__":
    unittest.main()
