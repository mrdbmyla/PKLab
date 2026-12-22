import osdep

if osdep.IS_WIN:
    import pymem
    import pymem.memory
    from pymem.exception import MemoryReadError, MemoryWriteError

    MEMORY_ACCESS_ERRORS = (OSError, MemoryReadError, MemoryWriteError)

    class _Process(pymem.Pymem):
        def open_process_from_id(self, process_id):
            self.process_handle = pymem.process.open(process_id, debug=False)
            self.process_id = process_id
            if not self.process_handle:
                super().open_process_from_id(process_id)

        def __del__(self):
            if self.process_handle:
                self.close_process()
else:
    MEMORY_ACCESS_ERRORS = (OSError,)


class NdsEmulatorNotFound(Exception):
    pass


class NdsMemory:
    def __init__(self, proc_name, root_pid=None, *, require_pid=False):
        self.require_pid = require_pid
        self.proc_name = proc_name
        self.root_pid = root_pid
        self.pm = None
        self.pid = None

    def attach(self):
        if not osdep.IS_WIN:
            pid = osdep.find_process(osdep.LINUX_EMU_NAMES["melonds"], self.root_pid) if self.root_pid else None
            try:
                self.pm = osdep.ProcMem(pid) if pid else None
            except OSError as e:
                raise NdsEmulatorNotFound(f"melonDS inaccessible : {e}")
            if self.pm is None:
                raise NdsEmulatorNotFound("melonDS process not found")
            self.pid = pid
            return
        pids = self.candidates()
        if not pids or (self.require_pid and self.root_pid not in pids):
            raise NdsEmulatorNotFound(f"{self.proc_name} process not found")
        pid = self.root_pid if self.root_pid in pids else pids[0]
        try:
            pm = _Process()
            pm.open_process_from_id(pid)
        except Exception as e:
            raise NdsEmulatorNotFound(f"{self.proc_name} process not found: {e}")
        self.pm = pm
        self.pid = pid

    def close(self):
        pm, self.pm = self.pm, None
        if pm is not None:
            try:
                pm.close_process()
            except Exception:
                pass

    def candidates(self):
        name = self.proc_name.lower().encode()
        return [p.th32ProcessID for p in pymem.process.list_processes() if p.szExeFile.lower() == name]

    def process_alive(self):
        if not self.pm:
            return False
        if not osdep.IS_WIN:
            return self.pm.alive()
        try:
            pymem.memory.virtual_query(self.pm.process_handle, self.pm.base_address)
            return True
        except Exception:
            return False

    def _big_readable_regions(self, min_size=1024 * 1024, max_size=256 * 1024 * 1024):
        if not osdep.IS_WIN:
            return self.pm.rw_regions(min_size, max_size)
        regions = []
        address = 0x10000
        while address < 0x7FFFFFFF0000:
            try:
                mbi = pymem.memory.virtual_query(self.pm.process_handle, address)
                region_addr, region_size, state, protect = mbi.BaseAddress, mbi.RegionSize, mbi.State, mbi.Protect
            except Exception:
                break
            if region_size <= 0:
                break
            if state == 0x1000 and (protect & 0x100) == 0 and (protect & 0xFF) in {0x02, 0x04, 0x08, 0x10, 0x20, 0x40, 0x80}:
                if min_size <= region_size <= max_size:
                    regions.append((region_addr, region_size))
            nxt = region_addr + region_size
            if nxt <= address:
                break
            address = nxt
        return regions
