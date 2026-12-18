from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from cm_gamescope import arguments


class Display(unittest.TestCase):
    def args(self, settings):
        with TemporaryDirectory() as folder:
            path = Path(folder) / "video.ini"
            path.write_text("[VIDEO]\nWIDTH=1600\nHEIGHT=900\n[CM_LINUX]\n" + settings)
            return arguments(path, "2560x1080", ["Proton run", "two words"])

    def test_defaults(self):
        args = self.args("")
        self.assertEqual(args[1:10], ["-w", "1600", "-h", "900", "-W", "2560", "-H", "1080", "-f"])
        self.assertIn("stretch", args)
        self.assertEqual(args[-2:], ["Proton run", "two words"])

    def test_modes(self):
        args = self.args("WINDOW=borderless\nSCALER=fit\nFILTER=fsr\nREFRESH=75")
        for item in ["-b", "fit", "fsr", "75"]:
            self.assertIn(item, args)
        self.assertNotIn("-W", self.args("WINDOW=windowed"))
        for item in ["FILTER=--", "REFRESH=9999", "SCALER=stretch -f"]:
            with self.assertRaises(ValueError):
                self.args(item)
