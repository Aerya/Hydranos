import datetime
import os
import pathlib
import subprocess
import tempfile
import unittest
from unittest.mock import patch
from sync_upstream import due, merge, MergeConflict, notify


class SyncTests(unittest.TestCase):
    @patch.dict(os.environ, {"GITHUB_RUN_ID": "42"})
    @patch("sync_upstream.subprocess.check_output", return_value="")
    @patch("sync_upstream.api")
    def test_draft_for_conflict_and_reuse_after_upstream_moves(self, api, remote):
        pr = {"html_url": "https://github.com/Aerya/Hydranos/pull/42",
              "user": {"login": "github-actions[bot]"},
              "head": {"label": "Aerya:sync/conflict-aaaaaaaaaaaa"}}
        api.side_effect = [[[]], {}, pr, [[], [pr]]]
        self.assertEqual(notify("a" * 40, ["config.rs", "a\n@other"]), pr["html_url"])
        create = api.call_args_list[2].args
        self.assertIn("draft=true", create)
        self.assertIn("base=main", create)
        self.assertIn("head=sync/conflict-aaaaaaaaaaaa", create)
        self.assertIn("@Aerya", create[-1])
        self.assertIn("config.rs", create[-1])
        self.assertNotIn("\n@other", create[-1])
        self.assertEqual(notify("b" * 40, ["other"]), pr["html_url"])
        self.assertEqual(api.call_count, 4)
        remote.assert_called_once()

    @patch("sync_upstream.api", return_value=[[]])
    @patch("sync_upstream.subprocess.check_output", return_value="different refs/heads/example")
    def test_never_overwrite_manual_resolution(self, remote, api):
        with self.assertRaises(RuntimeError):
            notify("a" * 40, ["config.rs"])
        api.assert_called_once()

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
                with self.assertRaises(MergeConflict) as error:
                    merge("upstream")
                self.assertEqual(error.exception.files, ["base"])
                self.assertEqual(git("rev-parse", "HEAD"), before)
                self.assertEqual(git("status", "--porcelain"), "")
                self.assertEqual(pathlib.Path("base").read_text(), "fork change\n")
            finally:
                os.chdir(previous)


if __name__ == "__main__":
    unittest.main()
