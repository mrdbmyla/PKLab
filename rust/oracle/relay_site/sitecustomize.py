import os

if os.environ.get("PKLAB_RELAY_CLOCK"):
    import http.server
    import time

    def fixed(path=os.environ["PKLAB_RELAY_CLOCK"], real=time.time):
        try:
            with open(path, encoding="ascii") as file:
                return float(file.read())
        except (OSError, ValueError):
            return real()

    time.time = fixed
    if os.environ.get("PKLAB_RELAY_MONOTONE"):
        time.monotonic = fixed
