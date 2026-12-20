import os
import shutil
import subprocess
import sys

SRC = r"C:\pkmn"
REPO = r"C:\pkmn\github"
IDENT = ["-c", "user.name=mrdbmyla", "-c", "user.email=243741079+mrdbmyla@users.noreply.github.com"]


def git(*args):
    return subprocess.run(["git", *args], cwd=REPO, capture_output=True, text=True, check=True).stdout


def fail(message):
    print("REFUS :", message)
    sys.exit(1)


def main(argv):
    if len(argv) < 2:
        fail('usage : python C:\\pkmn\\relais_commit.py "message in English" chemin/relatif [...]')
    message, paths = argv[0], [p.replace("\\", "/").strip("/") for p in argv[1:]]
    if not message.isascii():
        fail("message de commit en anglais (ASCII) requis")
    for rel in paths:
        if rel.startswith("..") or os.path.isabs(rel) or "/../" in f"/{rel}/":
            fail(f"chemin invalide : {rel}")
    dirty = [line for line in git("status", "--porcelain", "--untracked-files=all").splitlines() if line[3:] not in paths]
    if dirty:
        fail("le dépôt n'est pas propre :\n" + "\n".join(dirty))
    for rel in paths:
        src, dst = os.path.join(SRC, rel), os.path.join(REPO, rel)
        if os.path.isfile(src):
            os.makedirs(os.path.dirname(dst) or REPO, exist_ok=True)
            shutil.copyfile(src, dst)
        elif not os.path.isfile(dst):
            fail(f"introuvable dans C:\\pkmn et dans le dépôt : {rel}")
    git("add", "--", *paths)
    staged = set(git("diff", "--cached", "--name-only").split())
    if not staged:
        fail("aucun changement à commiter")
    extra = staged - set(paths)
    if extra:
        git("reset", "-q")
        fail(f"fichiers inattendus : {sorted(extra)}")
    print(git("diff", "--cached", "--stat"))
    git(*IDENT, "commit", "-q", "-m", message)
    print(git("log", "--oneline", "-1").strip())
    left = git("status", "--short")
    if left:
        fail("état non propre après commit :\n" + left)


if __name__ == "__main__":
    main(sys.argv[1:])
