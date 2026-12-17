import os
import importlib.util
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest import mock


SCRIPT = Path(__file__).with_name("inspect_race_ini.py")
SPEC = importlib.util.spec_from_file_location("inspect_race_ini", SCRIPT)
inspector = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(inspector)


class InspectionTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(prefix="SECRET_PRIVATE_PATH")
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.probe = self.root.name

    def fixture(self, name, data):
        path = self.root / name
        path.write_bytes(data)
        return path

    def run_tool(self, *args, input_text=None):
        return subprocess.run([sys.executable, str(SCRIPT), *map(str, args)],
                              input=input_text, text=True, capture_output=True, timeout=5)

    def assert_private(self, result):
        output = result.stdout + result.stderr
        self.assertNotIn(self.probe, output)
        self.assertNotIn(str(self.root), output)

    def test_single_allowlist_and_no_writes(self):
        data = (f"[RACE]\nMODEL={self.probe}\nTRACK=x\nOTHER={self.probe}\n"
                f"[UNRELATED]\nMODEL={self.probe}\n").encode()
        path = self.fixture("snapshot", data)
        before = path.stat()
        result = self.run_tool(path)
        self.assertEqual(result.returncode, 0)
        self.assertIn("RACE MODEL: present", result.stdout)
        self.assertIn("RACE CONFIG_TRACK: absent", result.stdout)
        self.assertNotIn("OTHER", result.stdout)
        self.assertNotIn("UNRELATED", result.stdout)
        self.assert_private(result)
        self.assertEqual(path.read_bytes(), data)
        self.assertEqual((path.stat().st_mtime_ns, path.stat().st_size), (before.st_mtime_ns, before.st_size))
        self.assertEqual(list(self.root.iterdir()), [path])

    def test_comparison_and_absence(self):
        first = self.fixture("first", b"[RACE]\nMODEL=a\nTRACK=x\nCONFIG_TRACK=z\n")
        second = self.fixture("second", b"[RACE]\nMODEL=b\nTRACK=x\n[CAR_0]\nMODEL=c\n")
        result = self.run_tool(first, second)
        self.assertEqual(result.returncode, 0)
        for expected in ("RACE MODEL: present in both; changed", "RACE TRACK: present in both; unchanged",
                         "RACE CONFIG_TRACK: present in first; absent in second",
                         "CAR_0 MODEL: absent in first; present in second", "SESSION_0 TYPE: absent in both"):
            self.assertIn(expected, result.stdout)
        self.assert_private(result)

    def test_reread_requires_enter(self):
        path = self.fixture("snapshot", b"[RACE]\nMODEL=x\n")
        result = self.run_tool("--reread", path, input_text="\nquit\n")
        self.assertEqual(result.returncode, 0)
        self.assertEqual(result.stdout.count("RACE MODEL:"), 2)
        self.assertIn("present in both; unchanged", result.stdout)
        result = self.run_tool("--reread", path, input_text="quit\n")
        self.assertEqual(result.stdout.count("RACE MODEL:"), 1)
        self.assert_private(result)

    def test_invalid_data_is_private(self):
        cases = [b"[RACE]\nMODEL=x\nMODEL=y\n", b"[RACE]\nMODEL=x\n[race]\nMODEL=y\n",
                 b"[RACE]\nTRACK=x\n[race]\ntrack=y\n", b"[RACE]\nMODEL=x\n TRACK=y\n",
                 b"[RACE]\nMODEL=x\n continuation\n", b"[RACE]junk\nTRACK=x\n",
                 b"[RACE ]\nTRACK=x\n", b" [RACE]\nTRACK=x\n",
                 b"[RACE\nMODEL=x\n", b"[RACE]\nMODEL=\xff\n", b"[RACE]\nMODEL=\x00\n",
                 b"[DEFAULT]\nMODEL=x\n[RACE]\nTRACK=y\n"]
        valid = self.fixture("valid", b"[RACE]\nTRACK=x\n")
        for index, data in enumerate(cases):
            with self.subTest(index=index):
                path = self.fixture(f"bad{index}", b"# " + self.probe.encode() + b"\n" + data)
                result = self.run_tool(path)
                self.assertEqual(result.returncode, 1)
                self.assertIn("Inspection failed", result.stderr)
                self.assert_private(result)
                result = self.run_tool(valid, path)
                self.assertEqual(result.returncode, 1)
                self.assertEqual(result.stdout, "")
                self.assert_private(result)

    def test_bom_crlf_and_bound(self):
        good = self.fixture("good", b"\xef\xbb\xbf[RACE]\r\nMODEL=x\r\n")
        self.assertEqual(self.run_tool(good).returncode, 0)
        large = self.fixture("large", b"x" * (1024 * 1024 + 1))
        result = self.run_tool(large)
        self.assertEqual(result.returncode, 1)
        self.assertIn("limit", result.stderr)
        self.assert_private(result)

    def test_unsupported_line_separators(self):
        for separator in ("\r", "\v", "\f", "\x1c", "\x1d", "\x1e", "\x85", "\u2028", "\u2029"):
            with self.subTest(separator=repr(separator)):
                data = f"[RACE]{separator}TRACK=x\n".encode()
                path = self.fixture("separator", data)
                result = self.run_tool(path)
                self.assertEqual(result.returncode, 1)
                self.assertIn("Inspection failed", result.stderr)
                self.assert_private(result)
        result = self.run_tool(self.fixture("crlf", b"[RACE]\r\nTRACK=x\r\n"))
        self.assertEqual(result.returncode, 0)
        self.assertIn("RACE TRACK: present", result.stdout)

    def test_symlinks_special_files_and_missing(self):
        regular = self.fixture("regular", b"[RACE]\nMODEL=x\n")
        link = self.root / "link"
        link.symlink_to(regular)
        directory_link = self.root / "dirlink"
        directory_link.symlink_to(self.root, target_is_directory=True)
        fifo = self.root / "fifo"
        os.mkfifo(fifo)
        for path in (link, directory_link / "regular", fifo, self.root, self.root / "missing"):
            with self.subTest(path=path.name):
                result = self.run_tool(path)
                self.assertEqual(result.returncode, 1)
                self.assert_private(result)

    def test_special_file_is_never_opened_for_reading(self):
        fifo = self.root / "fifo"
        os.mkfifo(fifo)
        real_open = os.open
        calls = []

        def record_open(path, flags, *args, **kwargs):
            calls.append((path, flags))
            return real_open(path, flags, *args, **kwargs)

        with mock.patch.object(inspector.os, "open", side_effect=record_open):
            with self.assertRaises(inspector.InspectionError):
                inspector.read_file(str(fifo))
        self.assertTrue(calls[-1][1] & os.O_PATH)
        self.assertTrue(calls[-1][1] & os.O_NOFOLLOW)
        self.assertFalse(any(str(path).startswith("/proc/self/fd/") for path, flags in calls))

    def test_reopened_file_must_match_pinned_file(self):
        original = self.fixture("original", b"[RACE]\nTRACK=x\n")
        replacement = self.fixture("replacement", b"[RACE]\nTRACK=y\n")
        real_open = os.open

        def replace_reopen(path, flags, *args, **kwargs):
            if str(path).startswith("/proc/self/fd/"):
                path = str(replacement)
            return real_open(path, flags, *args, **kwargs)

        with mock.patch.object(inspector.os, "open", side_effect=replace_reopen):
            with self.assertRaises(inspector.InspectionError):
                inspector.read_file(str(original))

    def test_stream_failures_are_private(self):
        path = self.fixture("snapshot", b"[RACE]\nTRACK=x\n")
        code = """
import sys
class Broken:
    def read(self, *args): raise OSError(probe)
    def readline(self, *args): raise OSError(probe)
    def write(self, *args): raise OSError(probe)
    def flush(self): raise OSError(probe)
mode, probe, script, path = sys.argv[1:]
sys.argv = [script, '--reread', path]
if mode == 'stdin': sys.stdin = Broken()
if mode == 'stdout': sys.stdout = Broken()
if mode == 'stderr':
    sys.stderr = Broken()
    sys.argv.append('--invalid')
exec(compile(open(script, 'rb').read(), '<script>', 'exec'))
"""
        for mode in ("stdin", "stdout", "stderr"):
            with self.subTest(mode=mode):
                result = subprocess.run([sys.executable, "-c", code, mode, self.probe, str(SCRIPT), str(path)],
                                        text=True, capture_output=True, timeout=5)
                self.assertEqual(result.returncode, 1)
                self.assertNotIn("Traceback", result.stderr)
                self.assert_private(result)

    def test_argument_failures_and_help_are_private(self):
        for args in ((str(self.root / self.probe), "--invalid-" + self.probe), ("--reread", "a", "b"), ()):
            result = self.run_tool(*args)
            self.assertEqual(result.returncode, 2)
            self.assert_private(result)
        result = self.run_tool("--help", str(self.root / self.probe))
        self.assertEqual(result.returncode, 0)
        self.assert_private(result)

    def test_program_label_does_not_reveal_argv_zero(self):
        code = "import sys; sys.argv[0] = sys.argv.pop(1); exec(compile(open(sys.argv.pop(1), 'rb').read(), '<script>', 'exec'))"
        for argument, expected in (("--help", 0), ("--invalid", 2)):
            result = subprocess.run([sys.executable, "-c", code, self.probe, str(SCRIPT), argument],
                                    text=True, capture_output=True, timeout=5)
            self.assertEqual(result.returncode, expected)
            self.assertIn("inspect_race_ini.py", result.stdout + result.stderr)
            self.assert_private(result)


if __name__ == "__main__":
    unittest.main()
