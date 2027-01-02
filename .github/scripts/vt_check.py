import hashlib
import os
import sys
import time
import urllib.error

import vt_site as vt


def analyse_again(key, sha):
    for left in range(15, -1, -1):
        try:
            return vt.call("POST", f"{vt.API}/files/{sha}/analyse", key, b"")
        except urllib.error.HTTPError as error:
            if error.code != 409 or not left:
                raise
            print("409, previous analysis still active, waiting", flush=True)
            time.sleep(60)


def main():
    path, rounds = sys.argv[1], int(sys.argv[2])
    key = os.environ["VT_API_KEY"]
    with open(path, "rb") as f:
        sha = hashlib.sha256(f.read()).hexdigest()
    print("sha256", sha, flush=True)
    flagged = 0
    for i in range(rounds):
        if i == 0:
            stats = vt.scan_stats(path, key, sha)
        else:
            time.sleep(60)
            again = analyse_again(key, sha)
            stats = vt.wait(again["data"]["id"], key)
        time.sleep(20)
        report = vt.call("GET", f"{vt.API}/files/{sha}", key)["data"]["attributes"]
        found = {name: r["result"] for name, r in report["last_analysis_results"].items() if r["category"] in ("malicious", "suspicious")}
        microsoft = report["last_analysis_results"].get("Microsoft", {}).get("category")
        bad = int(stats.get("malicious", 0)) + int(stats.get("suspicious", 0))
        flagged += bool(bad)
        print(f"ROUND {i + 1}/{rounds} flagged {bad} undetected {stats.get('undetected')} microsoft {microsoft} {found}", flush=True)
    if flagged:
        raise SystemExit(f"{flagged} of {rounds} rounds flagged the file")


if __name__ == "__main__":
    main()
