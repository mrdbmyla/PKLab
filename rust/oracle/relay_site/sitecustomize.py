import os

import garde

assert garde.watch
if os.environ.get("PKLAB_RELAY_CLOCK"):
    import importlib
    import time

    importlib.import_module("http.server")

    def fixed(path=os.environ["PKLAB_RELAY_CLOCK"], real=time.time):
        try:
            with open(path, encoding="ascii") as file:
                return float(file.read())
        except (OSError, ValueError):
            return real()

    time.time = fixed
    if os.environ.get("PKLAB_RELAY_MONOTONE"):
        time.monotonic = fixed

if os.environ.get("PKLAB_RELAY_SUIVI"):
    import sys
    import threading
    import time

    def follow():
        seen, last = {}, time.perf_counter()
        while True:
            time.sleep(0.02)
            now = time.perf_counter()
            step, last = now - last, now
            alive = {}
            for ident, frame in sys._current_frames().items():
                place, handler = None, False
                while frame:
                    name = os.path.basename(frame.f_code.co_filename)
                    if place is None and name.startswith("social_"):
                        place = f"{name}:{frame.f_lineno}"
                    handler |= frame.f_code.co_name == "do_POST"
                    frame = frame.f_back
                if handler:
                    alive[ident] = seen.get(ident) or {}
                    alive[ident][place] = alive[ident].get(place, 0) + step
            for ident, places in seen.items():
                if ident not in alive and sum(places.values()) > 1:
                    print("lente", {place: round(spent, 2) for place, spent in places.items()}, flush=True)
            seen = alive

    threading.Thread(target=follow, daemon=True).start()
