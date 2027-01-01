import re
import subprocess
import sys
import time


def read():
    stats = subprocess.check_output(["/usr/bin/vm_stat"], text=True)
    size = int(re.search(r"page size of (\d+) bytes", stats)[1])
    pages = {key: int(count) * size for key, count in re.findall(r"^([^:\n]+):\s+(\d+)\.", stats, re.M)}
    return stats.splitlines()[0], pages, sum(pages[key] for key in ("Pages free", "File-backed pages", "Pages purgeable"))


memory = subprocess.check_output(["/usr/sbin/sysctl", "hw.memsize"], text=True).strip()
wanted = int(sys.argv[1]) << 20 if len(sys.argv) > 1 else 0
head, pages, available = read()
before = available
for _ in range(20):
    if available >= wanted:
        break
    time.sleep(15)
    head, pages, available = read()
print(f"::notice::{memory}, {head}, free+file-backed+purgeable={available} bytes, {before} at first, {wanted} wanted")
if available < wanted:
    most = subprocess.check_output(["/bin/ps", "-axm", "-o", "rss=,comm="], text=True).splitlines()[:15]
    print("::notice::" + "%0A".join(most))
