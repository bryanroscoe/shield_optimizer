"""Tests for appdir_symlinks.py.

Run: python3 -m unittest discover -s v2/scripts -p 'test_*.py'
"""

import io
import os
import sys
import tempfile
import unittest
from contextlib import redirect_stderr, redirect_stdout

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from appdir_symlinks import broken, main, relink  # noqa: E402

RUNNER = "/home/runner/work/shield_optimizer/shield_optimizer/v2/target/release/bundle/appimage"


class AppDirSymlinks(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.root = os.path.join(self.tmp.name, "squashfs-root")
        os.makedirs(os.path.join(self.root, "usr/share/applications"))
        os.makedirs(os.path.join(self.root, "usr/lib/gtk-3.0"))
        self.write("ATV Optimizer.png")
        self.write("usr/share/applications/ATV Optimizer.desktop")
        self.write("usr/lib/gtk-3.0/im-xim.so")

    def tearDown(self):
        self.tmp.cleanup()

    def write(self, path):
        with open(os.path.join(self.root, path), "w") as f:
            f.write("x")

    def link(self, target, path):
        os.symlink(target, os.path.join(self.root, path))

    def run_main(self):
        out, err = io.StringIO(), io.StringIO()
        with redirect_stdout(out), redirect_stderr(err):
            code = main(["appdir_symlinks.py", self.root])
        return code, out.getvalue(), err.getvalue()

    def test_dir_icon_from_the_build_runner_becomes_relative(self):
        # The 2.6.0 AppImage as shipped (#457).
        self.link(f"{RUNNER}/ATV Optimizer.AppDir/ATV Optimizer.png", ".DirIcon")
        self.link("usr/share/applications/ATV Optimizer.desktop", "ATV Optimizer.desktop")
        self.assertEqual(len(broken(self.root)), 1)

        code, out, _ = self.run_main()

        self.assertEqual(code, 0)
        self.assertEqual(out.strip(), "1")
        self.assertEqual(os.readlink(os.path.join(self.root, ".DirIcon")), "ATV Optimizer.png")
        self.assertEqual(broken(self.root), [])

    def test_nested_link_is_relative_to_its_own_directory(self):
        self.link(f"{RUNNER}/ATV Optimizer.AppDir/ATV Optimizer.png", "usr/lib/icon.png")
        relink(self.root)
        self.assertEqual(os.readlink(os.path.join(self.root, "usr/lib/icon.png")), "../../ATV Optimizer.png")
        self.assertEqual(broken(self.root), [])

    def test_clean_tree_is_left_alone(self):
        self.link("gtk-3.0/im-xim.so", "usr/lib/im-xim.so")
        self.link("ATV Optimizer.png", ".DirIcon")
        code, out, _ = self.run_main()
        self.assertEqual((code, out.strip()), (0, "0"))
        self.assertEqual(os.readlink(os.path.join(self.root, "usr/lib/im-xim.so")), "gtk-3.0/im-xim.so")

    def test_absolute_link_outside_any_appdir_fails(self):
        self.link("/usr/lib/libc.so.6", "usr/lib/libc.so.6")
        code, out, err = self.run_main()
        self.assertEqual((code, out), (1, ""))
        self.assertIn("broken symlink: usr/lib/libc.so.6 -> /usr/lib/libc.so.6", err)

    def test_appdir_link_to_a_missing_file_fails(self):
        self.link(f"{RUNNER}/ATV Optimizer.AppDir/missing.png", ".DirIcon")
        code, _, err = self.run_main()
        self.assertEqual(code, 1)
        self.assertIn("broken symlink: .DirIcon -> missing.png", err)

    def test_relative_link_that_dangles_or_escapes_fails(self):
        self.link("gtk-3.0/gone.so", "usr/lib/gone.so")
        self.link("../../../outside", "usr/lib/escape")
        code, _, err = self.run_main()
        self.assertEqual(code, 1)
        self.assertIn("usr/lib/gone.so", err)
        self.assertIn("usr/lib/escape", err)

    def test_appdir_link_that_climbs_out_is_not_rewritten(self):
        self.link(f"{RUNNER}/ATV Optimizer.AppDir/../../../../etc/passwd", ".DirIcon")
        self.assertEqual(relink(self.root), [])
        self.assertEqual(len(broken(self.root)), 1)


if __name__ == "__main__":
    unittest.main()
