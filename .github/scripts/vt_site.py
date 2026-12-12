import datetime
import hashlib
import json
import os
import re
import sys
import time
import urllib.request

API = "https://www.virustotal.com/api/v3"
PAGES = ("docs/index.html", "docs/fr/index.html", "docs/es/index.html")
MONTHS = {
    "en": ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"],
    "fr": ["janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre", "novembre", "décembre"],
    "es": ["enero", "febrero", "marzo", "abril", "mayo", "junio", "julio", "agosto", "septiembre", "octubre", "noviembre", "diciembre"],
}


def call(method, url, key, data=None, headers=None):
    h = {"x-apikey": key, "accept": "application/json"}
    h.update(headers or {})
    req = urllib.request.Request(url, data=data, method=method, headers=h)
    with urllib.request.urlopen(req, timeout=600) as r:
        return json.load(r)


def upload(path, key):
    url = call("GET", f"{API}/files/upload_url", key)["data"]
    boundary = "pklab" + hashlib.md5(os.urandom(16)).hexdigest()
    with open(path, "rb") as f:
        payload = f.read()
    body = (f"--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"PKLab.exe\"\r\n"
            "Content-Type: application/octet-stream\r\n\r\n").encode() + payload + f"\r\n--{boundary}--\r\n".encode()
    r = call("POST", url, key, body, {"content-type": f"multipart/form-data; boundary={boundary}"})
    return r["data"]["id"]


def wait(analysis, key, limit=3600):
    end = time.time() + limit
    while time.time() < end:
        a = call("GET", f"{API}/analyses/{analysis}", key)["data"]["attributes"]
        if a.get("status") == "completed":
            return a["stats"]
        time.sleep(30)
    raise SystemExit("VirusTotal : analyse trop longue")


def dates(day):
    return {
        "en": f"scan of {MONTHS['en'][day.month - 1]} {day.day}, {day.year}",
        "fr": f"analyse du {day.day} {MONTHS['fr'][day.month - 1]} {day.year}",
        "es": f"análisis del {day.day} de {MONTHS['es'][day.month - 1]} de {day.year}",
    }


def update_pages(root, version, sha, total, day):
    d = dates(day)
    pats = {
        "en": r"scan of [A-Z][a-z]+ \d{1,2}, \d{4}",
        "fr": r"analyse du \d{1,2} [a-zéû]+ \d{4}",
        "es": r"análisis del \d{1,2} de [a-z]+ de \d{4}",
    }
    changed = []
    for rel in PAGES:
        lang = "fr" if "/fr/" in rel else "es" if "/es/" in rel else "en"
        p = os.path.join(root, rel)
        with open(p, "rb") as f:
            s = f.read().decode("utf-8")
        old = s
        m = re.search(r"0/(\d+) antivirus", s)
        if not m:
            raise SystemExit(f"{rel} : texte 0/N antivirus introuvable")
        n = m.group(1)
        s = re.sub(r"(virustotal\.com/gui/file/)[0-9a-f]{64}", lambda x: x.group(1) + sha, s)
        s = re.sub(r"PKLab\.exe v\d+\.\d+\.\d+", f"PKLab.exe v{version}", s)
        s = re.sub(r"\(v\d+\.\d+\.\d+\)", f"(v{version})", s)
        s = s.replace(f"0/{n}", f"0/{total}")
        s = re.sub(rf"\b{n} antivirus", f"{total} antivirus", s)
        s = re.sub(pats[lang], d[lang], s)
        if s != old:
            with open(p, "wb") as f:
                f.write(s.encode("utf-8"))
            changed.append(rel)
    return changed


def main():
    exe, version = sys.argv[1], sys.argv[2].lstrip("vV.")
    root = sys.argv[3] if len(sys.argv) > 3 else "."
    key = os.environ.get("VT_API_KEY", "")
    if not key:
        raise SystemExit("Secret VT_API_KEY manquant")
    with open(exe, "rb") as f:
        sha = hashlib.sha256(f.read()).hexdigest()
    print("sha256", sha)
    stats = wait(upload(exe, key), key)
    print("résultat", stats)
    bad = int(stats.get("malicious", 0)) + int(stats.get("suspicious", 0))
    total = sum(int(stats.get(k, 0)) for k in ("malicious", "suspicious", "undetected", "harmless"))
    if bad:
        raise SystemExit(f"VirusTotal : {bad}/{total} antivirus signalent le fichier, site NON modifié : https://www.virustotal.com/gui/file/{sha}")
    if total < 40:
        raise SystemExit(f"VirusTotal : seulement {total} antivirus ont répondu, site NON modifié")
    changed = update_pages(root, version, sha, total, datetime.date.today())
    print("pages modifiées", changed)


if __name__ == "__main__":
    main()
