import datetime
import os
import pathlib
import subprocess
import tempfile
import unittest
from sync_upstream import due, merge


class SyncTests(unittest.TestCase):
    def test_calendar_crosses_month_and_year_boundaries(self):
        start = datetime.date(2026, 12, 2)
        days = [start + datetime.timedelta(days=i) for i in range(120)]
        scheduled = [day for day in days if due(day, "schedule")]
        self.assertEqual(len(scheduled), 40)
        self.assertTrue(all((b-a).days == 3 for a, b in zip(scheduled, scheduled[1:])))
        self.assertTrue(due(start + datetime.timedelta(days=1), "workflow_dispatch"))
        self.assertFalse(due(start + datetime.timedelta(days=1), "schedule"))

    def test_merge_preserves_fork_and_conflict_aborts(self):
        previous = os.getcwd()
        with tempfile.TemporaryDirectory() as folder:
            try:
                os.chdir(folder)
                def git(*args):
                    return subprocess.check_output(["git", *args], text=True, stderr=subprocess.DEVNULL).strip()
                git("init", "-b", "main")
                git("config", "user.name", "Test")
                git("config", "user.email", "test@example.invalid")
                pathlib.Path("base").write_text("base\n")
                git("add", "."); git("commit", "-m", "base")
                git("branch", "upstream")
                pathlib.Path("fork").write_text("identité par moteur\n")
                git("add", "."); git("commit", "-m", "fork")
                git("checkout", "upstream")
                pathlib.Path("upstream").write_text("nouveauté amont\n")
                git("add", "."); git("commit", "-m", "upstream")
                git("checkout", "main")
                self.assertTrue(merge("upstream"))
                self.assertTrue(pathlib.Path("fork").exists())
                self.assertTrue(pathlib.Path("upstream").exists())
                self.assertFalse(merge("upstream"))
                pathlib.Path("base").write_text("fork change\n")
                git("add", "."); git("commit", "-m", "fork conflict")
                before = git("rev-parse", "HEAD")
                git("checkout", "upstream")
                pathlib.Path("base").write_text("upstream change\n")
                git("add", "."); git("commit", "-m", "upstream conflict")
                git("checkout", "main")
                with self.assertRaises(RuntimeError):
                    merge("upstream")
                self.assertEqual(git("rev-parse", "HEAD"), before)
                self.assertEqual(git("status", "--porcelain"), "")
                self.assertEqual(pathlib.Path("base").read_text(), "fork change\n")
            finally:
                os.chdir(previous)


if __name__ == "__main__":
    unittest.main()
