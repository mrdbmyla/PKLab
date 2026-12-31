import re
import subprocess

stats = subprocess.check_output(["/usr/bin/vm_stat"], text=True)
memory = subprocess.check_output(["/usr/sbin/sysctl", "hw.memsize"], text=True).strip()
size = int(re.search(r"page size of (\d+) bytes", stats)[1])
pages = {key: int(count) for key, count in re.findall(r"^([^:\n]+):\s+(\d+)\.", stats, re.M)}
keys = ["Pages free", "Pages inactive", "Pages speculative", "File-backed pages", "Pages purgeable"]
free, inactive, speculative, files, purgeable = [pages.get(key, 0) for key in keys]
old = (free + inactive + speculative) * size
new = (free + files + purgeable) * size
print(f"::notice::{memory}, free+inactive+speculative={old}, free+file-backed+purgeable={new} bytes")
print("::notice::" + "%0A".join([stats.splitlines()[0]] + [line for line in stats.splitlines() if line.startswith(tuple(keys))]))
