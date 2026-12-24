import glob
import os
import subprocess
import sys

ROOT = os.path.dirname(os.path.abspath(__file__))
CHECKS = [
    ["fmt", "--check"],
    ["clippy", "--quiet", "--all-targets", "--", "-D", "warnings"],
    ["test", "--quiet"],
]


def environment():
    env = dict(os.environ, CARGO_TERM_COLOR="never")
    paths = [os.path.join(os.path.expanduser("~"), ".cargo", "bin")]
    paths += glob.glob(os.path.join(env.get("LOCALAPPDATA", ""), "Microsoft", "WinGet", "Packages",
                                    "BrechtSanders.WinLibs*", "mingw64", "bin"))
    env["PATH"] = os.pathsep.join(paths + [env.get("PATH", "")])
    env.setdefault("CARGO_TARGET_DIR", os.path.join(os.path.dirname(ROOT), "_3dstest", "rust_target", "pklab"))
    return env


def cargo(args, env):
    return subprocess.run(["cargo", *args], cwd=ROOT, env=env, stderr=subprocess.STDOUT).returncode


def main(argv):
    env = environment()
    os.environ["PATH"] = env["PATH"]
    if argv != ["check"]:
        return cargo(argv, env)
    for args in CHECKS:
        code = cargo(args, env)
        print("cargo", " ".join(args), "->", "OK" if code == 0 else f"ECHEC {code}", flush=True)
        if code:
            return code
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
