import threading


class MapWorker:
    def __init__(self):
        self.lock = threading.Lock()
        self.wanted = None
        self.running = False

    def __call__(self, job):
        with self.lock:
            self.wanted = job
            if self.running:
                return
            self.running = True
        threading.Thread(target=self._run, name="pklab-map", daemon=True).start()

    def _run(self):
        while True:
            with self.lock:
                job, self.wanted = self.wanted, None
                if job is None:
                    self.running = False
                    return
            job()


def fill(bundle, cached, plan, failed, later=None):
    def run(make):
        found = None
        try:
            found = make()
        except Exception as error:
            failed(error)
        if found:
            bundle.update(zip(("image", "width", "height", "originX", "originY"), found))

    def draw():
        run(plan)
        bundle.pop("pending", None)

    if later is not None and not cached():
        bundle["pending"] = True
        later(draw)
    else:
        run(plan)
    return bundle
