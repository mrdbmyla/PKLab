import contextlib
import io
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import relais_commit


def git(repo, *args):
    return subprocess.run(["git", *relais_commit.IDENT, *args], cwd=repo, capture_output=True, text=True, check=True).stdout


class RelaisCommitTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.src, self.repo = Path(directory.name, "src"), Path(directory.name, "repo")
        (self.src / "app").mkdir(parents=True)
        (self.repo / "app").mkdir(parents=True)
        for root in (self.src, self.repo):
            (root / "app" / "a.py").write_bytes(b"old\n")
            (root / "app" / "wip.py").write_bytes(b"committed\n")
        (self.src / "app" / "wip.py").write_bytes(b"work in progress\n")
        git(self.repo, "init", "-q")
        git(self.repo, "add", "-A")
        git(self.repo, "commit", "-q", "-m", "init")
        for name, value in (("SRC", str(self.src)), ("REPO", str(self.repo))):
            patcher = mock.patch.object(relais_commit, name, value)
            patcher.start()
            self.addCleanup(patcher.stop)

    def run_tool(self, *args):
        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            try:
                relais_commit.main(list(args))
                code = 0
            except SystemExit as stop:
                code = stop.code
        return code, output.getvalue()

    def test_copies_only_the_named_files_and_commits_them(self):
        (self.src / "app" / "a.py").write_bytes(b"new\n")
        (self.src / "app" / "added.py").write_bytes(b"added\n")
        code, output = self.run_tool("fix: test", "app/a.py", "app/added.py")
        self.assertEqual(code, 0, output)
        self.assertEqual(git(self.repo, "show", "HEAD:app/a.py"), "new\n")
        self.assertEqual(git(self.repo, "show", "HEAD:app/added.py"), "added\n")
        self.assertEqual(git(self.repo, "show", "HEAD:app/wip.py"), "committed\n")
        self.assertEqual((self.repo / "app" / "wip.py").read_bytes(), b"committed\n")
        self.assertEqual(git(self.repo, "status", "--porcelain"), "")

    def test_commits_a_file_created_directly_in_the_repository(self):
        (self.repo / "README.md").write_bytes(b"readme\n")
        code, output = self.run_tool("docs: test", "README.md")
        self.assertEqual(code, 0, output)
        self.assertEqual(git(self.repo, "show", "HEAD:README.md"), "readme\n")

    def test_refuses_when_another_file_is_dirty(self):
        (self.src / "app" / "a.py").write_bytes(b"new\n")
        (self.repo / "foreign.txt").write_bytes(b"x\n")
        head = git(self.repo, "rev-parse", "HEAD")
        code, output = self.run_tool("fix: test", "app/a.py")
        self.assertEqual(code, 1)
        self.assertIn("foreign.txt", output)
        self.assertEqual(git(self.repo, "rev-parse", "HEAD"), head)
        self.assertEqual((self.repo / "app" / "a.py").read_bytes(), b"old\n")

    def test_refuses_paths_outside_the_project(self):
        code, output = self.run_tool("fix: test", "../secret.txt")
        self.assertEqual(code, 1)
        self.assertIn("chemin invalide", output)


if __name__ == "__main__":
    unittest.main()
