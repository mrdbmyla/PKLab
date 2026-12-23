import atexit
from concurrent.futures import ThreadPoolExecutor
import ctypes
import http.server
import filecmp
import json
import os
import random
import re
import secrets
import shutil
import struct
import subprocess
import sys
import tempfile
import threading
import unicodedata
import time
import webbrowser

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
os.environ.setdefault("OPENBLAS_NUM_THREADS", "1")

try:
    from pycaw.pycaw import AudioUtilities
    _PYCAW_AVAILABLE = True
except Exception:
    _PYCAW_AVAILABLE = False

import discord_presence
from coop_direct import LocalCoopPose, PartnerPosition
from coop_trade_dialogue import TradeRuntime
from coop_dialogue_any import GenericTradeRuntime, MgbaInputLock
from coop_battle_stream import BattleViewer, battle_team_snapshot
from coop_spectator import BattleSpectator, BattleWindowCapture, capture_battle_window
from collections import deque
from pathlib import Path
from coop_trade_files import TradeFiles, _sv as _trade_save, describe as _trade_description, inventory as _trade_inventory
import crash_report
from social_client import SocialClient, coop_game_digest
import bw2_coop_patch
from bw2_coop_actor import BW2_REVISIONS
import coop_collision
import coop_talk
import coop_trade_live
from bw2_coop_live import BW2LiveStory
from bw2_coop_nameplate import BATTLE_GROUP, BattleChatToast, PartnerNameplate, project_partner
from soul_link import SoulLink
import coop_any
from coop_overlay_any import GenericOverlay
from coop_mgba import MgbaPartners
import coop_maps
from coop_ds_walk import DsWalk
from coop_ctr_walk import CtrWalk
import ctr_field
from coop_trade_any import GAME_FAMILY, AnyTrades, describe as any_trade_describe, inventory as any_trade_inventory, open_save as any_trade_save
import win_notify
from bw2_coop_party import BW2PartyDisplay, CoopPartyMovement
from bw2_coop_story import BW2Story
from social_relay import SocialError, watch_link
import paths
import osdep
from osdep import IS_WIN
from nds_mem import MEMORY_ACCESS_ERRORS, NdsMemory, NdsEmulatorNotFound
from games import GAMES
import engine
import gen3_engine
from nds_reader import NdsReader
import nds_reader
import gen3_maps
import gen2_maps
import gen4_maps
import gen5_maps
import randomizer
import randomizer_gen6
import randomizer_gen7
import save_convert
import save_copies
import save_editor
import save_repair
import shiny4_azahar
import shiny_patch
import shiny4
import melonds_states
import updater
import i18n
import rom_finder
import azahar_reader
import azahar_setup
import ctr_maps
import ui_backgrounds
import melon_screens
import map_worker
import tracker
import tomllib
import capture

from paths import BASE_DIR, res

MAP_WORKER = map_worker.MapWorker()
TRACKER = tracker.Tracker(BASE_DIR, lambda sp: (engine.SPECIES.get(sp) or (None,))[0])
DETECTION_LOG_PATH = os.path.join(BASE_DIR, "detection.log")
_IGNORED_SEEN = set()


def _log_ignored():
    try:
        e = sys.exc_info()[1]
        if isinstance(e, FileNotFoundError):
            return
        line = sys._getframe(1).f_lineno
        if line in _IGNORED_SEEN:
            return
        _IGNORED_SEEN.add(line)
        with open(DETECTION_LOG_PATH, "a", encoding="utf-8") as f:
            f.write(f"[{time.strftime('%H:%M:%S')}] [Erreur ignorée] app.py:{line} {type(e).__name__}: {str(e)[:160]}\n")
    except Exception:
        pass


PORT = int(os.environ.get("PKLAB_PORT") or 8731)

GEN3_RAW_PATH = os.path.join(BASE_DIR, "gen3_raw.json")
_MGBA_SOCIAL_INPUT_LOCK = os.path.join(BASE_DIR, "mgba_social_input.lock")
GEN3_RAW_FRESH_SECONDS = 2.0
GEN3_CODE_PREFIX_TO_KEY = {
    "BPE": "EMERALD", "BPR": "FIRERED", "BPG": "LEAFGREEN",
    "AXV": "RUBY", "AXP": "SAPPHIRE",
}

POLL_INTERVAL = 0.15
HEARTBEAT_INTERVAL = 0.5
NDS_LOCATE_INTERVAL = 0.5
NDS_LOST_GRACE_S = 3.0
PLAYER_EMPTY_STREAK_TO_CLEAR = 4


_GEN3_LAST_RAW = None


def _bridge_file(path):
    if shiny4.S.get("engine") != "mgba":
        return path
    kept, dirs = shiny4.kept(), shiny4.S["dirs"]
    folder = kept["dir"] if kept else dirs[0] if shiny4.active() and dirs else None
    return os.path.join(folder, os.path.basename(path)) if folder else path


def read_gen3_raw():
    global _GEN3_LAST_RAW
    path = _bridge_file(GEN3_RAW_PATH)
    try:
        st = os.stat(path)
    except OSError:
        return None
    if time.time() - st.st_mtime > GEN3_RAW_FRESH_SECONDS:
        return None
    key = (path, st.st_mtime_ns, st.st_size)
    if _GEN3_LAST_RAW is not None and _GEN3_LAST_RAW[0] == key:
        return _GEN3_LAST_RAW[1]
    for _ in range(3):
        try:
            with open(path, "r", encoding="utf-8") as f:
                _GEN3_LAST_RAW = (key, json.load(f))
            return _GEN3_LAST_RAW[1]
        except Exception:
            _log_ignored()
            time.sleep(0.01)
    return _GEN3_LAST_RAW[1] if _GEN3_LAST_RAW else None


def gen3_game_key_from_code(code):
    if not code:
        return None
    if code.startswith("GEN2:"):
        return code[5:] or None
    code = code.replace("AGB-", "")
    return GEN3_CODE_PREFIX_TO_KEY.get(code[:3])


GBC_EXTS = (".gbc", ".gb")
MGBA_SCRIPT_PATH = res("mgba_gen3_bridge.lua")
MGBA_GEN2_SCRIPT_PATH = res("mgba_gen2_bridge.lua")
GEN2_ROM_PATH = None


def gbc_game_key(path):
    found = rom_finder.identify(path) if path and path.lower().endswith(GBC_EXTS) else None
    return found[1] if found else None


def gen2_rom_for(game_key):
    if GEN2_ROM_PATH and os.path.isfile(GEN2_ROM_PATH) and gbc_game_key(GEN2_ROM_PATH) == game_key:
        return GEN2_ROM_PATH
    return next((r["path"] for r in ROM_INDEX.roms("mgba") if r["game"] == game_key and os.path.isfile(r["path"])), None)
ROM_SCAN_DIRS = [os.path.join(os.path.expanduser("~"), d) for d in ("Downloads", "Desktop", "Documents")]
TEST_ROMS_DIR = os.path.join(BASE_DIR, "roms") if paths.TEST_DATA_DIR else None
if TEST_ROMS_DIR:
    os.makedirs(TEST_ROMS_DIR, exist_ok=True)
    ROM_SCAN_DIRS = [TEST_ROMS_DIR]
ROM_INDEX = rom_finder.RomIndex(os.path.join(BASE_DIR, "rom_index.json"), ROM_SCAN_DIRS, scan_drives=not TEST_ROMS_DIR)


def _path_in_test_library(path):
    if not TEST_ROMS_DIR:
        return True
    folder = os.path.normcase(os.path.realpath(TEST_ROMS_DIR))
    target = os.path.normcase(os.path.realpath(path))
    try:
        return os.path.commonpath((folder, target)) == folder
    except ValueError:
        return False


def rom_scan_dirs():
    return ROM_INDEX.dirs()

EMULATOR_BUNDLES = {
    "melonds": {
        "label": "melonDS",
        "bundle_dir": "melonds_bundle",
        "exe_name": "melonDS.exe",
        "extra_files": [],
        "rom_ext": ".nds",
        "needs_script": False,
    },
    "mgba": {
        "label": "mGBA",
        "bundle_dir": "mgba_bundle",
        "exe_name": "mGBA.exe",
        "extra_files": [],
        "rom_ext": ".gba",
        "rom_exts": [".gba", ".gbc", ".gb"],
        "needs_script": True,
    },
    "azahar": {
        "label": "Azahar",
        "bundle_dir": None,
        "exe_name": "azahar.exe",
        "extra_files": [],
        "rom_ext": ".3ds",
        "rom_exts": [".3ds", ".cci", ".cxi"],
        "needs_script": False,
    },
}
AZAHAR_DIR = os.path.join(BASE_DIR, "azahar")
AZAHAR_SAVE_DIR = ("user", "sdmc", "Nintendo 3DS", "0" * 32, "0" * 32, "title", "00040000")


def _ini_has(path, line):
    try:
        with open(path, encoding="utf-8") as f:
            return any(x.strip() == line for x in f)
    except OSError:
        return False


def _prepare_azahar_config():
    os.makedirs(os.path.join(AZAHAR_DIR, "user", "config"), exist_ok=True)
    ini = os.path.join(AZAHAR_DIR, "user", "config", "qt-config.ini")
    _ini_set(ini, "[Debugging]", {"enable_rpc_server\\default": "false", "enable_rpc_server": "true"})
    _ini_set(ini, "[Renderer]", {"frame_limit\\default": "true", "frame_limit": "100",
                                 "use_vsync\\default": "false", "use_vsync": "false"})
    if IS_WIN and not _ini_has(ini, "graphics_api\\default=false"):
        _ini_set(ini, "[Renderer]", {"graphics_api\\default": "false", "graphics_api": "2"})
    _ini_set(ini, "[Miscellaneous]", {"check_for_update_on_start\\default": "false",
                                      "check_for_update_on_start": "false"})
    sc = "Shortcuts\\Main%20Window\\"
    _ini_set(ini, "[UI]", {"confirmClose\\default": "false", "confirmClose": "false",
                           "Updater\\check_for_update_on_start\\default": "false",
                           "Updater\\check_for_update_on_start": "false",
                           "fullscreen\\default": "false", "fullscreen": "false",
                           sc + "Quick%20Save\\KeySeq\\default": "false", sc + "Quick%20Save\\KeySeq": "Shift+F1",
                           sc + "Quick%20Load\\KeySeq\\default": "false", sc + "Quick%20Load\\KeySeq": "F1",
                           sc + "Fullscreen\\KeySeq\\default": "false", sc + "Fullscreen\\KeySeq": "",
                           sc + "Exit%20Fullscreen\\KeySeq\\default": "false", sc + "Exit%20Fullscreen\\KeySeq": ""})
    _azahar_any_controller(ini)


def _azahar_any_controller(ini):
    try:
        with open(ini, encoding="utf-8") as f:
            lines = f.read().split("\n")
    except OSError:
        return
    cur, changed = "", False
    for i, line in enumerate(lines):
        t = line.strip()
        if t.startswith("[") and t.endswith("]"):
            cur = t
            continue
        if cur != "[Controls]" or "=" not in t:
            continue
        k, v = t.split("=", 1)
        if k.endswith("input_maptype\\default"):
            nv = "false"
        elif k.endswith("input_maptype"):
            nv = "0"
        elif "engine:sdl" in v or "engine$0sdl" in v:
            nv = re.sub(r"maptype(:|\$0)guid(\+port)?", r"maptype\1all", v)
        else:
            continue
        if nv != v:
            lines[i] = f"{k}={nv}"
            changed = True
    if changed:
        tmp = ini + ".tmp"
        with open(tmp, "w", encoding="utf-8", newline="") as f:
            f.write("\n".join(lines))
        os.replace(tmp, ini)


def _ctr_title_id(rom_path):
    try:
        with open(rom_path, "rb") as f:
            h = f.read(0x120)
    except OSError:
        return None
    return int.from_bytes(h[0x108:0x110] if h[0x100:0x104] == b"NCSD" else h[0x118:0x120], "little")


def azahar_has_save(rom_path):
    tid = _ctr_title_id(rom_path)
    if not tid:
        return False
    return os.path.isfile(os.path.join(AZAHAR_DIR, *AZAHAR_SAVE_DIR, f"{tid & 0xFFFFFFFF:08x}", "data", "00000001", "main"))


def _ini_set(path, section, values):
    try:
        with open(path, encoding="utf-8") as f:
            lines = f.read().split("\n")
    except OSError:
        lines = []
    todo = dict(values)
    cur, insert_at, changed = "", None, False
    for i, line in enumerate(lines):
        t = line.strip()
        if t.startswith("[") and t.endswith("]"):
            if cur == section and insert_at is None:
                insert_at = i
            cur = t
            continue
        if cur == section and "=" in t:
            k = t.split("=", 1)[0].strip()
            if k in todo:
                if t != f"{k}={todo[k]}":
                    lines[i] = f"{k}={todo[k]}"
                    changed = True
                del todo[k]
    if todo:
        add = [f"{k}={v}" for k, v in todo.items()]
        if cur == section and insert_at is None:
            while lines and not lines[-1].strip():
                lines.pop()
            lines += add + [""]
        elif insert_at is not None:
            lines[insert_at:insert_at] = add
        else:
            while lines and not lines[-1].strip():
                lines.pop()
            lines += ["", section] + add + [""]
        changed = True
    if changed:
        try:
            _atomic_write_text(path, "\n".join(lines))
        except OSError:
            pass


def _prepare_mgba_config():
    if IS_WIN:
        base = os.path.join(os.environ.get("APPDATA") or "", "mGBA")
    else:
        base = os.path.join(os.environ.get("XDG_CONFIG_HOME") or os.path.expanduser("~/.config"), "mgba")
    if not os.path.isdir(base):
        return
    _ini_set(os.path.join(base, "config.ini"), "[ports.qt]", {"mute": "0"})


def _bridge_script(rom_path=""):
    script = MGBA_GEN2_SCRIPT_PATH if (rom_path or "").lower().endswith(GBC_EXTS) else MGBA_SCRIPT_PATH
    if BASE_DIR.rstrip("/").lower() == "c:/pkmn":
        return script
    try:
        with open(script, encoding="utf-8") as f:
            src = f.read()
        out = os.path.join(BASE_DIR, os.path.splitext(os.path.basename(script))[0] + "_run.lua")
        with open(out, "w", encoding="utf-8") as f:
            f.write(src.replace("C:/pkmn/", BASE_DIR.rstrip("/") + "/"))
        return out
    except OSError:
        return script


def _resource_path(relative_path):
    base = getattr(sys, "_MEIPASS", os.path.dirname(os.path.abspath(__file__)))
    return os.path.join(base, relative_path)


def _ensure_file_extracted(stable_dir, exe_name, bundle_dir, extra_files=()):
    stable_exe = os.path.join(stable_dir, exe_name)
    if os.path.exists(stable_exe):
        return stable_exe
    bundled_exe = _resource_path(os.path.join(bundle_dir, exe_name))
    if not os.path.exists(bundled_exe):
        return None
    os.makedirs(stable_dir, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix=".pklab-", dir=stable_dir) as work:
        staged_exe = os.path.join(work, exe_name)
        shutil.copy2(bundled_exe, staged_exe)
        for extra in extra_files:
            src = _resource_path(os.path.join(bundle_dir, extra))
            if os.path.exists(src):
                shutil.copy2(src, os.path.join(stable_dir, extra))
        os.replace(staged_exe, stable_exe)
    return stable_exe


def _ensure_bundled_extracted(engine_key):
    cfg = EMULATOR_BUNDLES[engine_key]
    return _ensure_file_extracted(os.path.join(BASE_DIR, engine_key), cfg["exe_name"], cfg["bundle_dir"], cfg["extra_files"])


def scan_roms(engine_key):
    if engine_key not in EMULATOR_BUNDLES:
        return []
    return [r["path"] for r in ROM_INDEX.roms(engine_key)]


def rando_rom_entry(path):
    if not path or not os.path.isfile(path):
        return None
    low = path.lower()
    if low.endswith(".nds"):
        key = gen4_maps._rom_title(path)
        if key in gen5_maps.GAMES or key in randomizer.R4.PATHS4:
            return {"path": path, "game": key, "name": os.path.basename(path), "engine": "melonds"}
    elif low.endswith(".gba"):
        key = randomizer.R3.gba_title(path)
        if key in GBA_RANDO_KEYS and not re.search(r"\((Aleatoire|Aleatorio|Random) \d", os.path.basename(path)) \
                and not os.path.isfile(shiny_patch.side_path(os.path.splitext(path)[0])):
            return {"path": path, "game": GBA_RANDO_KEYS[key], "name": os.path.basename(path), "engine": "mgba"}
    elif low.endswith(GBC_EXTS):
        key = gbc_game_key(path)
        if key and not re.search(r"\((Aleatoire|Aleatorio|Random) \d", os.path.basename(path)) \
                and not os.path.isfile(shiny_patch.side_path(os.path.splitext(path)[0])):
            return {"path": path, "game": key, "name": os.path.basename(path), "engine": "mgba"}
    elif low.endswith(tuple(rom_finder.CTR_EXTS)):
        hit = rom_finder.identify(path)
        tid = _ctr_title_id(path)
        if hit and (hit[1] in randomizer_gen6.FAMILY or hit[1] in randomizer_gen7.FAMILY) and tid and rom_finder.base_tid(tid) == tid:
            return {"path": path, "game": hit[1], "name": os.path.basename(path), "engine": "azahar"}
    return None


RANDO_PICKED = []


def rando_roms():
    out, seen = [], set()
    for path in scan_roms("melonds") + scan_roms("mgba") + scan_roms("azahar") + RANDO_PICKED:
        e = rando_rom_entry(path)
        if e and os.path.normcase(path) not in seen:
            seen.add(os.path.normcase(path))
            out.append(e)
    return out


def rando_pick_rom():
    path = pick_rom_dialog()
    if not path:
        return {"ok": False, "cancelled": True}
    e = rando_rom_entry(path)
    if not e:
        return {"ok": False, "error": "Cette ROM n'est pas prise en charge (Pokémon 2G à 7G d'origine)"}
    if path not in RANDO_PICKED:
        RANDO_PICKED.append(path)
    return {"ok": True, "rom": e}


def rando_out_path(src, name):
    name = re.sub(r'[<>:"/\\|?*\x00-\x1f]', "", str(name or "")).strip().rstrip(".")
    if not name:
        return None, None
    if len(name) > 100:
        return None, "Nom trop long (100 caractères maximum)"
    out = os.path.join(os.path.dirname(src), name + os.path.splitext(src)[1])
    if os.path.normcase(os.path.abspath(out)) == os.path.normcase(os.path.abspath(src)):
        return None, "Ce nom est celui de la ROM d'origine : choisis-en un autre"
    if os.path.exists(out):
        return None, "Une ROM porte déjà ce nom dans ce dossier : choisis-en un autre"
    return out, None


GBA_RANDO_KEYS = {"POKEMON EMER": "EMERALD", "POKEMON FIRE": "FIRERED", "POKEMON LEAF": "LEAFGREEN",
                  "POKEMON RUBY": "RUBY", "POKEMON SAPP": "SAPPHIRE"}


RANDO_FICHE_VG = {"POKEMON B2": 14, "POKEMON W2": 14, "POKEMON D": 8, "POKEMON P": 8, "POKEMON PL": 9,
                 "POKEMON HG": 10, "POKEMON SS": 10, "RUBY": 5, "SAPPHIRE": 5, "EMERALD": 6, "FIRERED": 7,
                 "LEAFGREEN": 7, "GOLD": 3, "SILVER": 3, "CRYSTAL": 4, "POKEMON X": 15, "POKEMON Y": 15, "POKEMON OR": 16,
                 "POKEMON AS": 16, "POKEMON S": 17, "POKEMON M": 17, "POKEMON US": 18, "POKEMON UM": 18}


def run_randomizer(data):
    path = data.get("path") or ""
    roms = {r["path"]: r for r in rando_roms()}
    if path not in roms:
        return {"ok": False, "error": "ROM introuvable ou non prise en charge"}
    options = dict(data.get("options") or {})
    try:
        options["seed"] = int(options["seed"]) if str(options.get("seed") or "").strip() else None
        for k in ("wildLevels", "trainerLevels"):
            options[k] = int(options.get(k) or 0)
    except ValueError:
        return {"ok": False, "error": "La graine et les pourcentages doivent être des nombres"}
    vg = RANDO_FICHE_VG.get(roms[path]["game"], 11)
    base = None
    try:
        with open(res("data", "fiche", f"vg_{vg}.json"), encoding="utf-8") as f:
            base = json.load(f)
    except Exception:
        _log_ignored()
    out_path, err = rando_out_path(path, data.get("name"))
    if err:
        return {"ok": False, "error": err}
    if roms[path]["engine"] == "azahar":
        return _run_randomizer_ctr(path, roms[path], options, out_path, base, data.get("copySave"))
    try:
        out, report, summary = randomizer.randomize(path, options, out_path=out_path, fiche_base=base,
                                                    sprite_dir=res("data", "sprites"))
    except Exception as e:
        return {"ok": False, "error": str(e)}
    save_copied = False
    if data.get("copySave"):
        src_sav = os.path.splitext(path)[0] + ".sav"
        dst_sav = os.path.splitext(out)[0] + ".sav"
        if os.path.isfile(src_sav) and not os.path.exists(dst_sav):
            shutil.copy2(src_sav, dst_sav)
            save_copied = True
    summary = dict(summary, game=roms[path]["game"])
    remember_created(out)
    return {"ok": True, "out": out, "report": report, "saveCopied": save_copied, "engine": roms[path]["engine"], **summary}


def _copy_ctr_save(src_rom, out_rom):
    src = os.path.join(randomizer_gen6.save_dir(AZAHAR_DIR, _ctr_title_id(src_rom)), "data")
    dst = os.path.join(randomizer_gen6.save_dir(AZAHAR_DIR, _ctr_title_id(out_rom)), "data")
    if os.path.isfile(os.path.join(src, "00000001", "main")) and not os.path.exists(dst):
        shutil.copytree(src, dst)
        return True
    return False


def _ctr_used_tids(*paths):
    files = set(scan_roms("azahar"))
    dirs = set(_created_dirs()) | {os.path.dirname(os.path.abspath(p)) for p in paths if p}
    for d in dirs:
        try:
            for n in os.listdir(d):
                if os.path.splitext(n)[1].lower() in rom_finder.CTR_EXTS:
                    files.add(os.path.join(d, n))
        except OSError:
            pass
    used = set()
    for r in files:
        try:
            used.add(_ctr_title_id(r))
        except Exception:
            _log_ignored()
    return used


def _run_randomizer_ctr(path, rom, options, out_path, base, copy_save):
    used = _ctr_used_tids(path, out_path)
    try:
        mod = randomizer_gen7 if rom["game"] in randomizer_gen7.FAMILY else randomizer_gen6
        out, report, summary = mod.randomize(path, options, out_path, base, AZAHAR_DIR, used)
    except Exception as e:
        return {"ok": False, "error": str(e)}
    save_copied = _copy_ctr_save(path, out) if copy_save else False
    summary = dict(summary, game=rom["game"])
    summary.pop("tid", None)
    remember_created(out)
    return {"ok": True, "out": out, "report": report, "saveCopied": save_copied, "engine": "azahar", **summary}


SHINY_PICKED = []


def shiny_rom_entry(path):
    if not path or not os.path.isfile(path):
        return None
    low = path.lower()
    if low.endswith(".nds"):
        key = gen4_maps._rom_title(path)
        if key in gen5_maps.GAMES or key in randomizer.R4.PATHS4:
            game, eng = key, "melonds"
        else:
            return None
    elif low.endswith(".gba"):
        key = randomizer.R3.gba_title(path)
        if key not in GBA_RANDO_KEYS:
            return None
        game, eng = GBA_RANDO_KEYS[key], "mgba"
    elif low.endswith(GBC_EXTS):
        game, eng = gbc_game_key(path), "mgba"
        if not game:
            return None
    elif low.endswith(tuple(rom_finder.CTR_EXTS)):
        hit = rom_finder.identify(path)
        if not hit or hit[1] not in rom_finder.CTR_TITLES.values():
            return None
        game, eng = hit[1], "azahar"
        t = shiny_patch.side_threshold(path)
        return {"path": path, "game": game, "name": os.path.basename(path), "engine": eng,
                "odds": "1 / 4096" if t == 8 else ("100 %" if t >= 0x10000 else f"1 / {round(65536 / t)}")}
    else:
        return None
    t = shiny_patch.side_threshold(path)
    return {"path": path, "game": game, "name": os.path.basename(path), "engine": eng,
            "odds": "1 / 8192" if t == 8 else ("100 %" if t >= 0x10000 else f"1 / {round(65536 / t)}")}


def shiny_roms():
    out, seen = [], set()
    for path in scan_roms("melonds") + scan_roms("mgba") + scan_roms("azahar") + SHINY_PICKED:
        e = shiny_rom_entry(path)
        if e and os.path.normcase(path) not in seen:
            seen.add(os.path.normcase(path))
            out.append(e)
    return out


def shiny_pick_rom():
    path = pick_rom_dialog()
    if not path:
        return {"ok": False, "cancelled": True}
    e = shiny_rom_entry(path)
    if not e:
        return {"ok": False, "error": "Cette ROM n'est pas prise en charge (Pokémon 2G à 7G)"}
    if path not in SHINY_PICKED:
        SHINY_PICKED.append(path)
    return {"ok": True, "rom": e}


def run_shiny_tool(data):
    path = data.get("path") or ""
    roms = {r["path"]: r for r in shiny_roms()}
    if path not in roms:
        return {"ok": False, "error": "ROM introuvable ou non prise en charge"}
    value = str(data.get("value") or "").strip()
    ctr = roms[path]["engine"] == "azahar"
    try:
        label = (shiny_patch.ctr_resolve(value) if ctr else shiny_patch.resolve(value, ds=path.lower().endswith(".nds")))["label"]
    except ValueError as e:
        return {"ok": False, "error": str(e)}
    out, err = rando_out_path(path, data.get("name"))
    if err:
        return {"ok": False, "error": err}
    if out is None:
        root, ext = os.path.splitext(path)
        out = f"{root} (Shiny {label.replace(' / ', '-').replace(' %', 'pc')}){ext}"
        if os.path.exists(out):
            return {"ok": False, "error": "Une ROM porte déjà ce nom dans ce dossier : donne-lui un nom"}
    used = _ctr_used_tids(path, out) if ctr else set()
    try:
        line = shiny_patch.make_shiny_rom(path, out, value, AZAHAR_DIR, used)
    except Exception as e:
        return {"ok": False, "error": str(e)}
    save_copied = False
    if data.get("copySave") and ctr:
        save_copied = _copy_ctr_save(path, out)
    elif data.get("copySave"):
        src_sav, dst_sav = os.path.splitext(path)[0] + ".sav", os.path.splitext(out)[0] + ".sav"
        if os.path.isfile(src_sav) and not os.path.exists(dst_sav):
            shutil.copy2(src_sav, dst_sav)
            save_copied = True
    remember_created(out)
    return {"ok": True, "out": out, "change": line, "saveCopied": save_copied,
            "engine": roms[path]["engine"], "game": roms[path]["game"]}


_TRADE_ROM_LOCK = threading.Lock()


def _is_trade_rom(path):
    try:
        with open(shiny_patch.side_path(os.path.splitext(path)[0]), "rb") as f:
            return f.read(18) == b'{"tradeOnly":true,'
    except OSError:
        return False


def _ds_ascii_stem(stem):
    name = unicodedata.normalize("NFKD", stem).encode("ascii", "ignore").decode("ascii").strip(" .")
    return name or "Pokemon"


def _trade_copy_name(root, windows_ds, legacy):
    folder, stem = os.path.split(root)
    if windows_ds:
        name = _ds_ascii_stem(stem)
        return os.path.join(folder, name if legacy else name + " (Sans echange)")
    return root + " (Sans échange)"


def run_trade_rom_tool(data, legacy=False):
    path = data.get("path") or ""
    save = data.get("save") or ""
    if save:
        if not _allowed_save(save):
            return {"ok": False, "error": "Sauvegarde introuvable"}
        path = _save_rom(save)[0]
        rom = shiny_rom_entry(path)
    elif legacy:
        rom = shiny_rom_entry(path)
    else:
        rom = next((r for r in rando_roms() if r["path"] == path), None)
    if not rom:
        return {"ok": False, "error": "ROM introuvable ou non prise en charge"}
    try:
        vg = RANDO_FICHE_VG.get(rom["game"], 11)
        root, ext = os.path.splitext(path)
        source_sheet = shiny_patch.side_path(root)
        sheet_path = source_sheet if os.path.isfile(source_sheet) else res("data", "fiche", f"vg_{vg}.json")
        with open(sheet_path, encoding="utf-8") as f:
            fiche = json.load(f)
        ctr = rom["engine"] == "azahar"
        with _TRADE_ROM_LOCK:
            base = _trade_copy_name(root, IS_WIN and rom["engine"] == "melonds", legacy)
            dest = base
            legacy_key = os.path.normcase(os.path.abspath(path)) if legacy else None
            n = 2
            def destinations(stem):
                return (stem + ext, shiny_patch.side_path(stem), stem + ".sav",
                        stem + ext + ".exefsdir", stem + ext + ".romfsdir", stem + ".ml1")
            while any(os.path.lexists(p) for p in destinations(dest)):
                if legacy:
                    candidate, info, save_copy, *_ = destinations(dest)
                    if os.path.isfile(candidate) and _is_trade_rom(candidate):
                        with open(info, encoding="utf-8") as f:
                            if json.load(f).get("legacyTradeSource") == legacy_key:
                                return {"ok": True, "out": candidate, "count": 0, "saveCopied": os.path.isfile(save_copy),
                                        "engine": rom["engine"], "game": rom["game"]}
                dest = f"{base} {n}"
                n += 1
            out, side, sav, exefs, romfs, state_copy = destinations(dest)
            used = _ctr_used_tids(path, out) if ctr else set()
            save_copied = False
            with tempfile.TemporaryDirectory(prefix=".pklab-evo-", dir=os.path.dirname(os.path.abspath(out))) as temp:
                staged = os.path.join(temp, os.path.basename(out))
                staged_side = shiny_patch.side_path(os.path.splitext(staged)[0])
                stages = [(staged_side, side)]
                if legacy:
                    shutil.copy2(path, staged)
                    fiche["legacyTradeSource"] = legacy_key
                    with open(staged_side, "x", encoding="utf-8") as f:
                        json.dump(fiche, f, ensure_ascii=False, separators=(",", ":"))
                    count = 0
                else:
                    count = randomizer.make_trade_rom(path, staged, rom["game"], fiche, AZAHAR_DIR, used)
                if ctr:
                    for suffix, dst in ((".exefsdir", exefs), (".romfsdir", romfs)):
                        if os.path.isdir(path + suffix):
                            shutil.copytree(path + suffix, staged + suffix)
                            stages.append((staged + suffix, dst))
                elif os.path.isfile(save or root + ".sav"):
                    save_stage = os.path.join(temp, os.path.basename(sav))
                    shutil.copy2(save or root + ".sav", save_stage)
                    stages.append((save_stage, sav))
                    save_copied = True
                moved = []
                try:
                    for source, target in stages + [(staged, out)]:
                        if os.path.lexists(target):
                            raise FileExistsError(target)
                        os.rename(source, target)
                        moved.append((source, target))
                except OSError:
                    for source, target in reversed(moved):
                        os.rename(target, source)
                    raise
            save_warning = False
            if ctr:
                try:
                    save_copied = _copy_ctr_save(path, out)
                except OSError:
                    _log_ignored()
                    save_warning = True
            remember_created(out)
        return {"ok": True, "out": out, "count": count, "saveCopied": save_copied, "saveWarning": save_warning,
                "engine": rom["engine"], "game": rom["game"]}
    except Exception as e:
        return {"ok": False, "error": str(e)}


CREATED_DIRS_PATH = os.path.join(BASE_DIR, "created_roms_dirs.json")
_CREATED_ROM_DELETE_LOCK = threading.Lock()


def _created_dirs():
    try:
        with open(CREATED_DIRS_PATH, encoding="utf-8") as f:
            return [d for d in json.load(f) if isinstance(d, str)]
    except Exception:
        _log_ignored()
        return []


def remember_created(out_path):
    d = os.path.dirname(os.path.abspath(out_path))
    dirs = _created_dirs()
    if os.path.normcase(d) not in {os.path.normcase(x) for x in dirs}:
        dirs.append(d)
        try:
            with open(CREATED_DIRS_PATH, "w", encoding="utf-8") as f:
                json.dump(dirs, f, ensure_ascii=False)
        except Exception:
            _log_ignored()


def created_rom_entry(path):
    stem = os.path.splitext(path)[0]
    rando, shiny = os.path.isfile(shiny_patch.side_path(stem)), os.path.isfile(stem + ".shiny.json")
    if not (rando or shiny):
        return None
    e = shiny_rom_entry(path)
    if not e:
        return None
    seed, report = None, stem + ".txt"
    trade_only = rando and _is_trade_rom(path)
    if rando and os.path.isfile(report):
        try:
            with open(report, encoding="utf-8") as f:
                for line in [next(f, "") for _ in range(4)]:
                    m = re.match(r"\s*[^\s:]+\s*:\s*(\d+)\b", line)
                    if m:
                        seed = int(m.group(1))
                        break
        except Exception:
            _log_ignored()
    info = os.stat(path)
    created = getattr(info, "st_birthtime", info.st_ctime if sys.platform == "win32" else info.st_mtime)
    return {"path": path, "name": os.path.splitext(os.path.basename(path))[0], "game": e["game"], "engine": e["engine"],
            "kind": "rando" if rando else "shiny", "tradeOnly": trade_only, "odds": e["odds"], "seed": seed,
            "report": report if rando and os.path.isfile(report) else None,
            "date": int(created * 1000)}


def created_roms():
    cands = scan_roms("melonds") + scan_roms("mgba") + scan_roms("azahar") + RANDO_PICKED + SHINY_PICKED
    for d in _created_dirs():
        try:
            cands += [os.path.join(d, n) for n in os.listdir(d)
                      if n.lower().endswith((".nds", ".gba") + GBC_EXTS + tuple(rom_finder.CTR_EXTS))]
        except Exception:
            _log_ignored()
            continue
    out, seen = [], set()
    for path in cands:
        key = os.path.normcase(os.path.abspath(path))
        if key in seen:
            continue
        seen.add(key)
        try:
            e = created_rom_entry(path)
        except Exception:
            _log_ignored()
            e = None
        if e:
            out.append(e)
    out.sort(key=lambda e: -e["date"])
    return out


def _created_by_path(path):
    if not path:
        return None
    key = os.path.normcase(os.path.abspath(path))
    return next((e for e in created_roms() if os.path.normcase(os.path.abspath(e["path"])) == key), None)


def _to_recycle_bin(paths):
    return osdep.to_trash(paths)


def _trash_created_rom(path):
    stem = os.path.splitext(path)[0]
    files = [path] + [f for f in (shiny_patch.side_path(stem), stem + ".shiny.json", stem + ".txt") if os.path.isfile(f)]
    for suffix in (".exefsdir", ".romfsdir"):
        if os.path.isdir(path + suffix):
            files.append(path + suffix)
    try:
        return _to_recycle_bin([os.path.abspath(f) for f in files])
    except OSError:
        _log_ignored()
        return False


def created_rom_delete(data):
    multiple = "paths" in data
    paths = data.get("paths") if multiple else [data.get("path")]
    missing = "ROM introuvable"
    if not isinstance(paths, list) or not paths or any(not isinstance(path, str) or not path for path in paths):
        return {"ok": False, "error": missing}
    requested = {os.path.normcase(os.path.abspath(path)): path for path in paths}
    deleted, failed = [], []
    with _CREATED_ROM_DELETE_LOCK:
        available = {os.path.normcase(os.path.abspath(e["path"])): e["path"] for e in created_roms()}
        for key, path in requested.items():
            target = available.get(key)
            if not target:
                failed.append({"path": path, "error": missing})
            elif _trash_created_rom(target):
                deleted.append(path)
            else:
                failed.append({"path": path, "error": "Impossible de la mettre à la corbeille (ROM ouverte ?)"})
    if multiple:
        return {"ok": not failed, "deleted": deleted, "failed": failed}
    return {"ok": False, "error": failed[0]["error"]} if failed else {"ok": True}


def created_rom_action(data):
    e = _created_by_path(data.get("path"))
    if not e:
        return {"ok": False}
    if data.get("what") == "folder":
        osdep.reveal(e["path"])
    elif data.get("what") == "report" and e["report"]:
        osdep.open_file(e["report"])
    else:
        return {"ok": False}
    return {"ok": True}


APP_VERSION = paths.CURRENT_VERSION
ABOUT_LINKS = {
    "author": "https://github.com/mrdbmyla",
    "issues": "https://github.com/mrdbmyla/PKLab/issues",
    "mgba": "https://mgba.io",
    "melonds": "https://melonds.kuribo64.net",
    "melonds-src": "https://github.com/melonDS-emu/melonDS",
    "azahar": "https://azahar-emu.org",
    "azahar-src": "https://github.com/azahar-emu/azahar",
    "pokeapi": "https://pokeapi.co",
    "font": "https://fonts.google.com/specimen/Barlow+Condensed",
}
UPDATE_REPO = "mrdbmyla/PKLab"
UPDATE_INFO = {}


def check_update():
    if not UPDATE_REPO:
        return {"ok": True, "version": APP_VERSION, "configured": False}
    import urllib.request
    try:
        req = urllib.request.Request(f"https://api.github.com/repos/{UPDATE_REPO}/releases/latest",
                                     headers={"User-Agent": "PKLab", "Accept": "application/vnd.github+json"})
        with urllib.request.urlopen(req, timeout=8) as r:
            rel = json.load(r)
    except Exception as e:
        if getattr(e, "code", None) == 404:
            return {"ok": True, "version": APP_VERSION, "configured": True, "latest": "", "newer": False, "notes": []}
        return {"ok": False, "version": APP_VERSION, "configured": True, "error": "Pas de connexion au serveur de mises à jour"}
    latest = str(rel.get("tag_name") or "").lstrip("vV.")
    notes = [ln.strip()[2:].strip() for ln in str(rel.get("body") or "").splitlines() if ln.strip().startswith(("- ", "* "))][:6]
    url = str(rel.get("html_url") or "")
    UPDATE_INFO["url"] = url if url.startswith(f"https://github.com/{UPDATE_REPO}/") else ""
    UPDATE_INFO["zip"] = UPDATE_INFO["exe"] = UPDATE_INFO["appimage"] = None
    for a in rel.get("assets") or []:
        dl = str(a.get("browser_download_url") or "")
        if not dl.startswith(f"https://github.com/{UPDATE_REPO}/releases/download/"):
            continue
        info = {"url": dl, "digest": str(a.get("digest") or ""), "version": latest}
        if a.get("name") == updater.ZIP_NAME and info["digest"].startswith("sha256:"):
            UPDATE_INFO["zip"] = info
        elif a.get("name") == updater.EXE_NAME and info["digest"].startswith("sha256:"):
            UPDATE_INFO["exe"] = info
        elif a.get("name") == updater.APPIMAGE_NAME and info["digest"].startswith("sha256:"):
            UPDATE_INFO["appimage"] = info
    auto = (paths.UPDATABLE and bool(UPDATE_INFO["zip"] or UPDATE_INFO["exe"])) or bool(paths.APPIMAGE and UPDATE_INFO["appimage"])
    rejected = updater.rejected_version()
    rejected = bool(rejected) and paths.ver_tuple(latest) <= paths.ver_tuple(rejected)
    optional = "pklab:optional" in str(rel.get("body") or "")
    return {"ok": True, "version": APP_VERSION, "configured": True, "latest": latest,
            "newer": paths.ver_tuple(latest) > paths.ver_tuple(APP_VERSION), "notes": notes, "light": auto,
            "canUpdate": bool(paths.UPDATABLE or paths.APPIMAGE) and not rejected and not optional}


def _game_busy():
    proc = CURRENT_EMULATOR_PROC
    return (proc is not None and proc.poll() is None) or shiny4.active() or _COOP_HUNT is not None


def apply_update():
    global APP_VERSION
    z, e = UPDATE_INFO.get("zip"), UPDATE_INFO.get("appimage" if paths.APPIMAGE else "exe")
    r = {"ok": False, "needExe": True, "error": "Aucune mise à jour automatique disponible"}
    if z:
        r = updater.apply_light_update(z["url"], z["digest"], z["version"])
    light = bool(r.get("ok"))
    if not light and r.get("needExe") and e:
        r = updater.apply_exe_update(e["url"], e["digest"])
        if r.get("needPage"):
            r["needExe"] = True
    if r.get("ok"):
        if STATE:
            STATE.log(f"Mise à jour installée : {z['version'] if light else e['version']}")
        if light:
            APP_VERSION = r.get("version") or z["version"]
            LIGHT_PENDING.clear()
            LIGHT_PENDING["version"] = APP_VERSION
            r["reload"] = True
        else:
            UPDATE_INFO["installed"] = e["version"]
            r["restart"] = True
            r["deferred"] = _game_busy()
            threading.Thread(target=_restart_after_update, daemon=True).start()
    return r


LIGHT_PENDING = {}


def _light_guard(version, wait=90):
    global APP_VERSION
    time.sleep(wait)
    if LIGHT_PENDING.get("version") != version or not LIGHT_PENDING.get("reloading"):
        return
    LIGHT_PENDING.clear()
    paths._drop_light_update()
    updater.reject_version(version)
    APP_VERSION = paths.APP_VERSION
    if STATE:
        STATE.log(f"Mise à jour {version} annulée : la page ne démarrait pas")
    try:
        import webview
        webview.windows[0].load_url(f"http://localhost:{PORT}/pklab.html?v={int(time.time())}")
    except Exception:
        pass


def update_reloading():
    version = LIGHT_PENDING.get("version")
    if version and not LIGHT_PENDING.get("reloading"):
        LIGHT_PENDING["reloading"] = True
        threading.Thread(target=_light_guard, args=(version,), daemon=True).start()
    return {"ok": True}


def update_ok():
    light = bool(LIGHT_PENDING.get("reloading"))
    if light:
        LIGHT_PENDING.clear()
    return {"ok": True, "confirmed": updater.confirm_started() or light}


def _restart_after_update():
    time.sleep(1.0)
    while _game_busy():
        time.sleep(2.0)
    cmd, env = updater.guard_command(UPDATE_INFO.get("installed") or "")
    try:
        subprocess.Popen(cmd, env=env, close_fds=True, creationflags=osdep.DETACHED,
                         start_new_session=not IS_WIN)
    except OSError:
        return
    stop_emulator()
    os._exit(0)


ROM_SIDE_PATH = None


def load_rom_side_data(rom_path):
    global ROM_SIDE_PATH
    ROM_SIDE_PATH = None
    engine.TYPE_OVERRIDE = {}
    engine.SHINY_THRESHOLD = shiny_patch.side_threshold(rom_path)
    side = shiny_patch.side_path(os.path.splitext(rom_path)[0])
    if not os.path.isfile(side):
        return
    try:
        with open(side, encoding="utf-8") as f:
            data = json.load(f)
        engine.TYPE_OVERRIDE = {int(k): (v[0], v[1]) for k, v in data.get("engineTypes", {}).items()}
        ROM_SIDE_PATH = side
    except Exception as e:
        print("[rando] fichier de données illisible :", side, e)


SAVE_PICKED = []
_SAVE_LAUNCH_LOCK = threading.RLock()
_SAVE_EDITS_PATH = os.path.join(BASE_DIR, "save-editor-edits.json")
_SAVE_EDIT_TIMES = None
_TRADE_FILES = TradeFiles(Path(BASE_DIR) / "coop-trades")
_COOP_TALK = deque(maxlen=1)
_COOP_WATCH = deque(maxlen=1)
_COOP_TRADE_LIVE = None
_ANY_TRADES = AnyTrades(_TRADE_FILES)
_GENERIC_COOP = None


def _soul_area(bundle):
    area = bundle.get("soulArea")
    return area + 1 if isinstance(area, int) and 0 <= area < 999 else None


def _save_identity(path):
    return os.path.normcase(os.path.realpath(path))


def _save_edit_times():
    global _SAVE_EDIT_TIMES
    if _SAVE_EDIT_TIMES is None:
        try:
            with open(_SAVE_EDITS_PATH, encoding="utf-8") as file:
                edits = json.load(file)
            _SAVE_EDIT_TIMES = edits if isinstance(edits, dict) else {}
        except (OSError, ValueError):
            _SAVE_EDIT_TIMES = {}
    return _SAVE_EDIT_TIMES


def _battery_save_path(engine_key, rom_path):
    if not rom_path:
        return None
    if engine_key == "azahar":
        tid = _ctr_title_id(rom_path)
        return _azahar_save_path(tid) if tid else None
    return os.path.splitext(rom_path)[0] + ".sav"


def _record_save_edit(path):
    edits = _save_edit_times()
    edits[_save_identity(path)] = time.time_ns()
    try:
        with open(_SAVE_EDITS_PATH + ".tmp", "w", encoding="utf-8") as file:
            json.dump(edits, file)
        os.replace(_SAVE_EDITS_PATH + ".tmp", _SAVE_EDITS_PATH)
    except OSError:
        _log_ignored()


def _save_editor_mutation(action, data):
    path = data.get("path")
    with _SAVE_LAUNCH_LOCK:
        proc = CURRENT_EMULATOR_PROC
        if isinstance(path, str) and path and proc is not None and proc.poll() is None:
            current = _battery_save_path(CURRENT_ENGINE_KEY, CURRENT_ROM_PATH)
            if current and _save_identity(path) == _save_identity(current):
                return {"ok": False, "error": "Quitte la partie avant de modifier cette sauvegarde."}
        if isinstance(path, str) and path and _TRADE_FILES.pending(path):
            return {"ok": False, "error": "coop_trade_pending"}
        result = action(data)
        if result.get("ok") and result.get("changed", True):
            _record_save_edit(path)
        return result


SAVE6_TITLES = {"POKEMON X", "POKEMON Y", "POKEMON OR", "POKEMON AS", "POKEMON S", "POKEMON M", "POKEMON US", "POKEMON UM"}


def _azahar_save_path(tid):
    return os.path.join(AZAHAR_DIR, *AZAHAR_SAVE_DIR, f"{tid & 0xFFFFFFFF:08x}", "data", "00000001", "main")


def _ctr_saves():
    out = {}
    for rom in scan_roms("azahar"):
        tid = _ctr_title_id(rom)
        key = rom_finder.CTR_TITLES.get(rom_finder.base_tid(tid)) if tid else None
        if key in SAVE6_TITLES:
            out.setdefault(os.path.normcase(_azahar_save_path(tid)), (rom, key))
    return out


def _save_rom(sav):
    hit = _ctr_saves().get(os.path.normcase(sav)) if os.path.basename(sav) == "main" else None
    if hit:
        return hit[0], hit[1], hit[1]
    stem = os.path.splitext(sav)[0]
    if os.path.isfile(stem + ".nds"):
        key = gen4_maps._rom_title(stem + ".nds")
        return stem + ".nds", key, key
    if os.path.isfile(stem + ".gba"):
        title = randomizer.R3.gba_title(stem + ".gba")
        return stem + ".gba", GBA_RANDO_KEYS.get(title), title
    for ext in GBC_EXTS:
        if os.path.isfile(stem + ext):
            key = gbc_game_key(stem + ext)
            return stem + ext, key, key
    return None, None, None


def save_files():
    out, seen = [], set()
    roms = scan_roms("melonds") + scan_roms("mgba")
    for path in [os.path.splitext(r)[0] + ".sav" for r in roms] + SAVE_PICKED:
        if os.path.isfile(path) and os.path.normcase(path) not in seen:
            seen.add(os.path.normcase(path))
            _, game, _ = _save_rom(path)
            out.append({"path": path, "name": os.path.basename(path), "game": game})
    for path, (rom, key) in _ctr_saves().items():
        if os.path.isfile(path) and path not in seen:
            seen.add(path)
            out.append({"path": os.path.normpath(_azahar_save_path(_ctr_title_id(rom))),
                        "name": "Azahar", "game": key})
    return out


def _allowed_save(path):
    return any(os.path.normcase(s["path"]) == os.path.normcase(path or "") for s in save_files())


def _save_shiny_threshold(rom, gen):
    if rom and 3 <= gen <= 5:
        return max(1, min(0x10000, shiny_patch.side_threshold(rom)))
    return 8


def _mon_json(m, warn=None, shiny_threshold=8):
    if not m:
        return None
    keys = ("species", "nickname", "level", "item", "moves", "pp", "ivs", "evs", "friendship", "nature", "shiny", "egg",
            "bad", "ot", "tid", "exp", "hp", "hp_max", "ability", "ability_slot", "dv", "hp_dv", "pp_ups", "stats")
    out = {k: m[k] for k in keys if k in m}
    if shiny_threshold != 8 and not m.get("bad"):
        pid = m["pid"]
        out["shiny"] = (m["tid"] ^ m["sid"] ^ (pid >> 16) ^ (pid & 0xFFFF)) < shiny_threshold
    if warn:
        out["warnings"] = warn(m)
    return out


_SAVE_TABLES = {}


def _save_table(path, gen):
    rom = _save_rom(path)[0]
    if rom:
        key = (os.path.normcase(rom), os.path.getmtime(rom))
        if key not in _SAVE_TABLES:
            try:
                _SAVE_TABLES[key] = save_editor.species_table(rom)
            except Exception as e:
                print(f"Éditeur : stats de base illisibles dans {os.path.basename(rom)} ({e}), données d'origine utilisées")
                _SAVE_TABLES[key] = None
        if _SAVE_TABLES[key]:
            return _SAVE_TABLES[key]
    return save_editor.base_table(gen)


_SAVE_POCKETS = {}


def _save_pockets(path, sv):
    rom = _save_rom(path)[0]
    if rom:
        key = (os.path.normcase(rom), os.path.getmtime(rom))
        if key not in _SAVE_POCKETS:
            try:
                _SAVE_POCKETS[key] = save_editor.item_pockets(rom)
            except Exception as e:
                print(f"Éditeur : objets illisibles dans {os.path.basename(rom)} ({e}), données d'origine utilisées")
                _SAVE_POCKETS[key] = None
        if _SAVE_POCKETS[key]:
            return _SAVE_POCKETS[key]
    return save_editor.item_pockets_default(save_editor.save_family(sv))


def _save_trade_rules(rom, sv):
    return save_editor.trade_evolution_rules(rom or None, os.path.getmtime(rom) if rom else None, sv.gen, sv.family)


def save_load(data):
    path = data.get("path") or ""
    if not _allowed_save(path):
        return {"ok": False, "error": "Sauvegarde introuvable"}
    try:
        rom, game, title = _save_rom(path)
        sv = save_editor.open_save(path, title)
        boxes, names = sv.pc()
        shiny_threshold = _save_shiny_threshold(rom, sv.gen)
        table = _save_table(path, sv.gen)
        for b in boxes:
            for m in b:
                if m and not m.get("bad") and m.get("species") in table:
                    m["level"] = save_editor.level_for_exp(table[m["species"]][6], m["exp"])
        pockets = _save_pockets(path, sv)
        bag = save_editor.bag(sv)
        for pk in bag:
            pk["allowed"] = sorted({i for i, c in pockets.items() if pk["code"] is None or c == pk["code"]} |
                                   {it for it, _ in pk["items"]})
        warn = lambda m: save_editor.check_mon(sv.gen, m, table, pockets, sv.family)
        try:
            trade_evolutions = _save_trade_rules(rom, sv)
        except Exception:
            _log_ignored()
            trade_evolutions = {}
        return {"ok": True, "gen": sv.gen, "game": game, "family": sv.family, "problems": sv.problems,
                "readOnly": getattr(sv, "read_only", None),
                "bag": bag, "dex": save_editor.dex(sv), "ext": save_editor.MON_EXT[sv.gen],
                "baseStats": {k: v[:6] for k, v in table.items()}, "tradeEvolutions": trade_evolutions,
                "tradeRom": bool(rom), "shinyForced": shiny_threshold == 0x10000,
                "trainer": sv.trainer(), "party": [_mon_json(m, warn, shiny_threshold) for m in sv.party()],
                "boxes": [[_mon_json(m, warn, shiny_threshold) for m in b] for b in boxes], "boxNames": names,
                "backup": _save_backup_info(path)}
    except Exception as e:
        return {"ok": False, "error": str(e)}


def _save_backup_info(path):
    bak = path + ".bak"
    if not os.path.isfile(bak):
        return {"exists": False}
    return {"exists": True, "date": int(os.path.getmtime(bak) * 1000)}


def save_restore(data):
    path = data.get("path") or ""
    if not isinstance(path, str) or not _allowed_save(path):
        return {"ok": False, "error": "Sauvegarde introuvable"}
    if not os.path.isfile(path + ".bak"):
        return {"ok": False, "error": "Pas de copie d'origine pour cette sauvegarde"}

    def check():
        if _emulators_running():
            raise ValueError("Quitte le jeu ou l'émulateur avant de restaurer la sauvegarde.")

    try:
        res = save_copies.restore_original(path, check=check)
        return {"ok": True, "changed": res["changed"], "kept": res["backup"] and os.path.basename(res["backup"])}
    except Exception as e:
        return {"ok": False, "error": str(e)}


def _repair_context(path):
    rom, game, title = _save_rom(path)
    table = pockets = None
    if rom:
        try:
            sv = save_editor.open_save(path, title)
            key = (os.path.normcase(rom), os.path.getmtime(rom))
            _save_table(path, sv.gen)
            _save_pockets(path, sv)
            table, pockets = _SAVE_TABLES.get(key), _SAVE_POCKETS.get(key)
        except Exception:
            _log_ignored()
    return game, title, table, pockets


def save_diagnose(data):
    path = data.get("path") or ""
    if not isinstance(path, str) or not _allowed_save(path):
        return {"ok": False, "error": "Sauvegarde introuvable"}
    try:
        game, title, table, pockets = _repair_context(path)
        rep = save_repair.diagnose_file(path, title, table, pockets)
        if table is None and rep["gen"]:
            rep["structure"].append({"id": "rom", "level": "info", "text": (
                "ROM introuvable ou illisible : les Pokémon ne sont contrôlés que sur leur structure "
                "(espèces, objets et niveaux non vérifiés contre la ROM).")})
        return {"ok": True, "game": game, "sha256": rep["sha256"], "report": rep}
    except Exception as e:
        return {"ok": False, "error": str(e)}


def save_repair_request(data):
    path, sha, fixes = data.get("path") or "", data.get("sha256"), data.get("fixes")
    if not isinstance(path, str) or not _allowed_save(path):
        return {"ok": False, "error": "Sauvegarde introuvable"}
    if not isinstance(sha, str) or not isinstance(fixes, list) or not all(isinstance(f, str) for f in fixes):
        return {"ok": False, "error": "Requête de réparation invalide"}
    if _emulators_running():
        return {"ok": False, "error": "Quitte le jeu ou l'émulateur avant de réparer la sauvegarde."}
    try:
        _, title, table, pockets = _repair_context(path)
        res = save_repair.repair_file(path, sha, fixes, title, table, pockets)
        return {"ok": True, "changed": res["changed"], "backup": res["backup"] and os.path.basename(res["backup"]),
                "sha256": res["sha256"], "report": res["report"]}
    except Exception as e:
        return {"ok": False, "error": str(e)}


def save_copies_list(data):
    path = data.get("path") or ""
    if not isinstance(path, str) or not _allowed_save(path):
        return {"ok": False, "error": "Sauvegarde introuvable"}
    try:
        _, title, table, pockets = _repair_context(path)
        return {"ok": True, **save_copies.list_copies(path, title, table, pockets)}
    except Exception as e:
        return {"ok": False, "error": str(e)}


def save_copy_restore(data):
    path, name, sha, copy_sha = (data.get(k) for k in ("path", "name", "sha256", "copySha256"))
    if not all(isinstance(v, str) and v for v in (path, name, sha, copy_sha)):
        return {"ok": False, "error": "Demande invalide"}
    if not _allowed_save(path):
        return {"ok": False, "error": "Sauvegarde introuvable"}

    def check():
        if _emulators_running():
            raise ValueError("Quitte le jeu ou l'émulateur avant de revenir à une ancienne copie.")

    try:
        check()
        _, title, table, pockets = _repair_context(path)
        res = save_copies.restore_copy(path, name, sha, copy_sha, title, table, pockets, check=check)
        return {"ok": True, "backup": os.path.basename(res["backup"]), "sha256": res["sha256"]}
    except Exception as e:
        return {"ok": False, "error": str(e)}


def save_size_check(data):
    path = data.get("path") or ""
    if not isinstance(path, str) or not _allowed_save(path):
        return {"ok": False, "error": "Sauvegarde introuvable"}
    try:
        _, title, table, pockets = _repair_context(path)
        return {"ok": True, **save_convert.check_file(path, title, table, pockets)}
    except Exception as e:
        return {"ok": False, "error": str(e)}


def save_size_convert(data):
    path, sha = data.get("path") or "", data.get("sha256")
    if not isinstance(path, str) or not _allowed_save(path):
        return {"ok": False, "error": "Sauvegarde introuvable"}
    if not isinstance(sha, str):
        return {"ok": False, "error": "Demande invalide"}
    try:
        _, title, table, pockets = _repair_context(path)
        res = save_convert.convert_file(path, sha, title, table, pockets)
        if res["path"] not in SAVE_PICKED:
            SAVE_PICKED.append(res["path"])
        return {"ok": True, "path": res["path"], "name": os.path.basename(res["path"]),
                "folder": os.path.dirname(res["path"]), "size": res["size"]}
    except Exception as e:
        return {"ok": False, "error": str(e)}


def save_write(data):
    path = data.get("path") or ""
    if not _allowed_save(path):
        return {"ok": False, "error": "Sauvegarde introuvable"}
    try:
        rom, _, title = _save_rom(path)
        sv = save_editor.open_save(path, title)
        sv.shiny_threshold = _save_shiny_threshold(rom, sv.gen)
        if data.get("money") is not None:
            save_editor.set_money(sv, int(data["money"]))
        allowed = {"species", "item", "moves", "ivs", "evs", "friendship", "level", "nature", "nickname", "shiny"}
        table = _save_table(path, sv.gen)
        if data.get("bag"):
            pockets = _save_pockets(path, sv)
            for pk in save_editor.bag(sv):
                had = {it for it, _ in pk["items"]}
                for it, _ in data["bag"].get(pk["key"], []):
                    if pk["code"] is not None and pockets.get(int(it)) != pk["code"] and int(it) not in had:
                        return {"ok": False, "error": f"objet {it} : pas dans la poche {pk['label']}"}
            save_editor.set_bag(sv, data["bag"])
        if data.get("dex"):
            save_editor.set_dex(sv, data["dex"].get("seen", []), data["dex"].get("caught", []), table)
        evolved = set()
        names = None
        rules = None
        for e in data.get("edits") or []:
            changes = {k: v for k, v in (e.get("changes") or {}).items() if k in allowed}
            where = tuple(e.get("where") or ())
            if trade := e.get("tradeEvolution"):
                if not where:
                    raise ValueError("Emplacement du Pokémon invalide")
                if rules is None:
                    rules = _save_trade_rules(rom, sv)
                    names = _save_names(path)
                source, target = map(int, trade)
                save_editor.trade_evolve(sv, where, source, target, changes, rules, table, names)
                evolved.add(target)
            elif changes and where:
                save_editor.edit_mon(sv, where, changes, table)
        if evolved:
            dex = save_editor.dex(sv)
            save_editor.set_dex(sv, set(dex["seen"]) | evolved, set(dex["caught"]) | evolved, table)
        save_editor.write_save(sv, path)
        return {"ok": True}
    except Exception as e:
        return {"ok": False, "error": str(e)}


EXPORT_DIR = os.path.join(BASE_DIR, "pokemon_exportes")


def _file_dialog(kind, ext, name=None):
    try:
        import webview
        if not webview.windows:
            return None
        types = (f"Pokémon (*{ext})", i18n.tr("Tous les fichiers (*.*)"))
        if kind == "save":
            r = webview.windows[0].create_file_dialog(webview.FileDialog.SAVE, directory=EXPORT_DIR, save_filename=name,
                                                      file_types=types)
        else:
            r = webview.windows[0].create_file_dialog(webview.FileDialog.OPEN, directory=EXPORT_DIR, file_types=types)
        if not r:
            return None
        return r if isinstance(r, str) else r[0]
    except Exception:
        _log_ignored()
        return None


def _where(data):
    w = data.get("where") or []
    return ("party", int(w[1])) if w and w[0] == "party" else ("box", int(w[1]), int(w[2]))


def save_export_mon(data):
    path = data.get("path") or ""
    if not _allowed_save(path):
        return {"ok": False, "error": "Sauvegarde introuvable"}
    try:
        sv = save_editor.open_save(path, _save_rom(path)[2])
        raw = save_editor.export_mon(sv, _where(data))
        if raw is None:
            return {"ok": False, "error": "place vide"}
        ext = save_editor.MON_EXT[sv.gen]
        base = "".join(c for c in (data.get("name") or "pokemon") if c.isalnum() or c in " -_") or "pokemon"
        os.makedirs(EXPORT_DIR, exist_ok=True)
        dest = _file_dialog("save", ext, base + ext)
        if not dest:
            if _has_window():
                return {"ok": False, "error": "annulé"}
            dest, k = os.path.join(EXPORT_DIR, base + ext), 2
            while os.path.exists(dest):
                dest, k = os.path.join(EXPORT_DIR, f"{base} ({k}){ext}"), k + 1
        with open(dest, "wb") as f:
            f.write(raw)
        return {"ok": True, "file": dest}
    except Exception as e:
        return {"ok": False, "error": str(e)}


def _has_window():
    try:
        import webview
        return bool(webview.windows)
    except Exception:
        _log_ignored()
        return False


def save_import_mon(data):
    path = data.get("path") or ""
    if not _allowed_save(path):
        return {"ok": False, "error": "Sauvegarde introuvable"}
    try:
        _, _, title = _save_rom(path)
        sv = save_editor.open_save(path, title)
        ext = save_editor.MON_EXT[sv.gen]
        src = data.get("file") or _file_dialog("open", ext)
        if not src:
            return {"ok": False, "error": "annulé"}
        if not src.lower().endswith(tuple(save_editor.MON_EXT.values())):
            return {"ok": False, "error": "choisis un fichier .pk2, .pk3, .pk4, .pk5, .pk6 ou .pk7"}
        if not src.lower().endswith(ext):
            return {"ok": False, "error": f"cette sauvegarde prend les fichiers {ext} (Pokémon de la même génération)"}
        with open(src, "rb") as f:
            raw = f.read(400)
        save_editor.import_mon(sv, _where(data), raw, _save_table(path, sv.gen))
        save_editor.write_save(sv, path)
        return {"ok": True, "file": src}
    except Exception as e:
        return {"ok": False, "error": str(e)}


_SAVE_NAMES = {}


def _save_names(path):
    rom = _save_rom(path)[0]
    if not rom:
        return None
    key = (os.path.normcase(rom), os.path.getmtime(rom))
    if key not in _SAVE_NAMES:
        try:
            _SAVE_NAMES[key] = save_editor.species_names_raw(rom)
        except Exception as e:
            print(f"Éditeur : noms des Pokémon illisibles dans {os.path.basename(rom)} ({e}), noms français utilisés")
            _SAVE_NAMES[key] = None
    return _SAVE_NAMES[key]


def rom_has_save(rom_path):
    if rom_path.lower().endswith(tuple(rom_finder.CTR_EXTS)):
        return azahar_has_save(rom_path)
    sav = os.path.splitext(rom_path)[0] + ".sav"
    if not os.path.isfile(sav):
        return False
    try:
        with open(sav, "rb") as f:
            raw = f.read()
        if not raw or raw.count(raw[0]) == len(raw):
            return False
        if rom_path.lower().endswith(GBC_EXTS):
            sv = save_editor.open_save(sav, gbc_game_key(rom_path))
            return any(m and not m.get("bad") for m in sv.party())
        title = None if rom_path.lower().endswith(".gba") else gen4_maps._rom_title(rom_path)
        sv = save_editor.open_save(sav, title)
        buf, o = save_editor._party_count_at(sv)
        n = struct.unpack_from("<I", buf, o)[0]
        return 1 <= n <= 6 and any(m and not m.get("bad") for m in sv.party()[:n])
    except Exception as e:
        print(f"Detection : sauvegarde {os.path.basename(sav)} illisible ({e}), consideree comme une partie en cours")
        return True


def save_create_mon(data):
    path = data.get("path") or ""
    if not _allowed_save(path):
        return {"ok": False, "error": "Sauvegarde introuvable"}
    try:
        rom, _, title = _save_rom(path)
        sv = save_editor.open_save(path, title)
        sv.shiny_threshold = _save_shiny_threshold(rom, sv.gen)
        save_editor.create_mon(sv, _where(data), int(data["species"]), int(data.get("level") or 5),
                               int(data.get("nature") or 0), bool(data.get("shiny")), data.get("moves") or [],
                               _save_table(path, sv.gen), names=_save_names(path))
        save_editor.write_save(sv, path)
        return {"ok": True}
    except Exception as e:
        return {"ok": False, "error": str(e)}


def save_remove_mon(data):
    path = data.get("path") or ""
    if not _allowed_save(path):
        return {"ok": False, "error": "Sauvegarde introuvable"}
    try:
        sv = save_editor.open_save(path, _save_rom(path)[2])
        save_editor.remove_mon(sv, _where(data))
        save_editor.write_save(sv, path)
        return {"ok": True}
    except Exception as e:
        return {"ok": False, "error": str(e)}


def pick_save_dialog():
    try:
        import webview
        if not webview.windows:
            return None
        result = webview.windows[0].create_file_dialog(webview.FileDialog.OPEN,
                                                       file_types=(i18n.tr("Sauvegarde (*.sav;*.dsv;*.duc;*.srm;*.sps;*.gsv)"), i18n.tr("Tous les fichiers (*.*)")))
        return result[0] if result and _path_in_test_library(result[0]) else None
    except Exception:
        _log_ignored()
        return None


def pick_rom_dialog():
    try:
        import webview
        if not webview.windows:
            return None
        exts = sorted({e for cfg in EMULATOR_BUNDLES.values() for e in cfg.get("rom_exts", [cfg["rom_ext"]])})
        pattern = ";".join(f"*{ext}" for ext in exts)
        result = webview.windows[0].create_file_dialog(
            webview.FileDialog.OPEN,
            directory=TEST_ROMS_DIR or "",
            file_types=(f"ROM ({pattern})", i18n.tr("Tous les fichiers (*.*)")),
        )
        if not result or not _path_in_test_library(result[0]):
            return None
        return result[0]
    except Exception:
        _log_ignored()
        return None


def _hide_window_by_title(pid, title, timeout=6.0, poll_interval=0.2):
    user32 = ctypes.windll.user32
    WNDENUMPROC = ctypes.WINFUNCTYPE(ctypes.c_bool, ctypes.c_void_p, ctypes.c_void_p)

    def find_once():
        found = []

        def callback(hwnd, _lparam):
            length = user32.GetWindowTextLengthW(hwnd)
            buf = ctypes.create_unicode_buffer(length + 1)
            user32.GetWindowTextW(hwnd, buf, length + 1)
            if buf.value == title:
                win_pid = ctypes.c_uint32()
                user32.GetWindowThreadProcessId(hwnd, ctypes.byref(win_pid))
                if win_pid.value == pid:
                    found.append(hwnd)
            return True

        user32.EnumWindows(WNDENUMPROC(callback), None)
        return found[0] if found else None

    deadline = time.time() + timeout
    while time.time() < deadline:
        hwnd = find_once()
        if hwnd:
            user32.ShowWindow(hwnd, 0)
            return True
        time.sleep(poll_interval)
    return False


def _find_window_containing(pid, title_contains, timeout=8.0, poll_interval=0.2, include_hidden=False):
    user32 = ctypes.windll.user32
    WNDENUMPROC = ctypes.WINFUNCTYPE(ctypes.c_bool, ctypes.c_void_p, ctypes.c_void_p)

    def find_once():
        found = []

        def callback(hwnd, _lparam):
            if not include_hidden and not user32.IsWindowVisible(hwnd):
                return True
            if pid is not None:
                win_pid = ctypes.c_uint32()
                user32.GetWindowThreadProcessId(hwnd, ctypes.byref(win_pid))
                if win_pid.value != pid:
                    return True
            length = user32.GetWindowTextLengthW(hwnd)
            buf = ctypes.create_unicode_buffer(length + 1)
            user32.GetWindowTextW(hwnd, buf, length + 1)
            if title_contains in buf.value:
                found.append(hwnd)
            return True

        user32.EnumWindows(WNDENUMPROC(callback), None)
        return found[0] if found else None

    deadline = time.time() + timeout
    while time.time() < deadline:
        hwnd = find_once()
        if hwnd:
            return hwnd
        time.sleep(poll_interval)
    return None


EMBED_TITLE_HINTS = {"melonds": "melonDS", "mgba": "mGBA -", "azahar": "Azahar "}
GWL_STYLE = -16
WS_CHILD = 0x40000000
WS_POPUP = 0x80000000
WS_CAPTION = 0x00C00000
WS_THICKFRAME = 0x00040000
WS_SYSMENU = 0x00080000
WS_MINIMIZEBOX = 0x00020000
WS_MAXIMIZEBOX = 0x00010000
SWP_NOZORDER = 0x0004
SWP_FRAMECHANGED = 0x0020
SWP_NOACTIVATE = 0x0010
SW_HIDE = 0
SW_SHOW = 5
TOPBAR_HEIGHT_PX = 48
SIDEBAR_EXPANDED_PX = 320
SIDEBAR_COLLAPSED_PX = 0

CURRENT_CANVAS_HWND = None
CURRENT_EMBEDDED_HMENU = None
_LAST_RESIZE_PARAMS = None
_EMBED_PLACED = None
_EMBED_REFITS = []
OWN_HWND = None
EMBED_DESIRED_VISIBLE = True
_EMBED_USER_VISIBLE = True
_EMBED_OVERLAY = False
_SOCIAL_GAME_LAYOUT = None
_SOCIAL_SPECTATE_LAYOUT = (1, True)
_SOCIAL_SPECTATE_HIDDEN = None
_SOCIAL_GAME_DISABLED = set()
_SOCIAL_GAME_CLIPPED = None
_EMBED_LAYOUT_LOCK = threading.RLock()
CURRENT_SIDEBAR_PX = SIDEBAR_EXPANDED_PX
CURRENT_BAND_PX = 0


def _to_signed32(val):
    val &= 0xFFFFFFFF
    return val - 0x100000000 if val >= 0x80000000 else val


class _RECT(ctypes.Structure):
    _fields_ = [("left", ctypes.c_long), ("top", ctypes.c_long), ("right", ctypes.c_long), ("bottom", ctypes.c_long)]


_U32 = None


def _user32():
    global _U32
    if _U32 is not None:
        return _U32
    user32 = ctypes.windll.user32
    user32.GetWindowLongW.restype = ctypes.c_long
    user32.GetWindowLongW.argtypes = [ctypes.c_void_p, ctypes.c_int]
    user32.SetWindowLongW.restype = ctypes.c_long
    user32.SetWindowLongW.argtypes = [ctypes.c_void_p, ctypes.c_int, ctypes.c_long]
    user32.SetParent.restype = ctypes.c_void_p
    user32.SetParent.argtypes = [ctypes.c_void_p, ctypes.c_void_p]
    user32.SetWindowPos.argtypes = [ctypes.c_void_p, ctypes.c_void_p, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_uint]
    user32.GetWindowRect.argtypes = [ctypes.c_void_p, ctypes.POINTER(_RECT)]
    user32.GetClientRect.argtypes = [ctypes.c_void_p, ctypes.POINTER(_RECT)]
    user32.GetMenu.restype = ctypes.c_void_p
    user32.GetMenu.argtypes = [ctypes.c_void_p]
    user32.GetWindowTextW.argtypes = [ctypes.c_void_p, ctypes.c_wchar_p, ctypes.c_int]
    user32.GetMenuItemCount.argtypes = [ctypes.c_void_p]
    user32.GetMenuItemInfoW.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_bool, ctypes.POINTER(_MENUITEMINFOW)]
    user32.PostMessageW.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_void_p, ctypes.c_void_p]
    user32.SetWindowLongPtrW.restype = ctypes.c_void_p
    user32.SetWindowLongPtrW.argtypes = [ctypes.c_void_p, ctypes.c_int, ctypes.c_void_p]
    user32.ClientToScreen.argtypes = [ctypes.c_void_p, ctypes.POINTER(_POINT)]
    user32.SetForegroundWindow.argtypes = [ctypes.c_void_p]
    user32.SetFocus.argtypes = [ctypes.c_void_p]
    user32.MessageBoxW.restype = ctypes.c_int
    user32.MessageBoxW.argtypes = [ctypes.c_void_p, ctypes.c_wchar_p, ctypes.c_wchar_p, ctypes.c_uint]
    user32.GetForegroundWindow.restype = ctypes.c_void_p
    user32.GetWindowThreadProcessId.restype = ctypes.c_uint
    user32.GetWindowThreadProcessId.argtypes = [ctypes.c_void_p, ctypes.c_void_p]
    user32.AttachThreadInput.restype = ctypes.c_int
    user32.AttachThreadInput.argtypes = [ctypes.c_uint, ctypes.c_uint, ctypes.c_int]
    user32.WindowFromPoint.restype = ctypes.c_void_p
    user32.WindowFromPoint.argtypes = [_POINT]
    user32.IsChild.argtypes = [ctypes.c_void_p, ctypes.c_void_p]
    user32.GetParent.restype = ctypes.c_void_p
    user32.GetParent.argtypes = [ctypes.c_void_p]
    user32.IsWindowVisible.argtypes = [ctypes.c_void_p]
    user32.GetAsyncKeyState.restype = ctypes.c_short
    user32.IsWindowEnabled.argtypes = [ctypes.c_void_p]
    user32.EnableWindow.argtypes = [ctypes.c_void_p, ctypes.c_bool]
    _U32 = user32
    return user32


class _POINT(ctypes.Structure):
    _fields_ = [("x", ctypes.c_long), ("y", ctypes.c_long)]


class _MENUITEMINFOW(ctypes.Structure):
    _fields_ = [
        ("cbSize", ctypes.c_uint), ("fMask", ctypes.c_uint), ("fType", ctypes.c_uint),
        ("fState", ctypes.c_uint), ("wID", ctypes.c_uint), ("hSubMenu", ctypes.c_void_p),
        ("hbmpChecked", ctypes.c_void_p), ("hbmpUnchecked", ctypes.c_void_p),
        ("dwItemData", ctypes.c_void_p), ("dwTypeData", ctypes.c_wchar_p),
        ("cch", ctypes.c_uint), ("hbmpItem", ctypes.c_void_p),
    ]


MIIM_STATE = 0x1
MIIM_ID = 0x2
MIIM_SUBMENU = 0x4
MIIM_FTYPE = 0x100
MIIM_STRING = 0x40
MFT_SEPARATOR = 0x800
MFS_DISABLED = 0x3
WM_COMMAND = 0x0111


def _menu_tree(user32, hmenu, depth=0):
    if not hmenu or depth > 5:
        return []
    items = []
    for i in range(user32.GetMenuItemCount(hmenu)):
        info = _MENUITEMINFOW()
        info.cbSize = ctypes.sizeof(_MENUITEMINFOW)
        buf = ctypes.create_unicode_buffer(256)
        info.fMask = MIIM_STRING | MIIM_FTYPE | MIIM_SUBMENU | MIIM_STATE | MIIM_ID
        info.dwTypeData = ctypes.cast(buf, ctypes.c_wchar_p)
        info.cch = 256
        if not user32.GetMenuItemInfoW(hmenu, i, True, ctypes.byref(info)):
            continue
        if info.fType & MFT_SEPARATOR:
            items.append({"separator": True})
            continue
        label = buf.value.replace("&", "")
        if not label:
            continue
        if info.hSubMenu:
            items.append({"label": label, "items": _menu_tree(user32, info.hSubMenu, depth + 1)})
        else:
            items.append({
                "label": label,
                "id": info.wID,
                "disabled": bool(info.fState & MFS_DISABLED),
            })
    return items


def get_embedded_menu():
    if not CURRENT_CANVAS_HWND or not CURRENT_EMBEDDED_HMENU:
        return []
    user32 = _user32()
    if not user32.IsWindow(CURRENT_CANVAS_HWND):
        return []
    return _menu_tree(user32, CURRENT_EMBEDDED_HMENU)


def _menu_ids(items):
    for item in items:
        if "items" in item:
            yield from _menu_ids(item["items"])
        elif "id" in item and not item.get("disabled"):
            yield item["id"]


def send_embedded_menu_command(item_id):
    if not isinstance(item_id, int) or item_id not in set(_menu_ids(get_embedded_menu())):
        return False
    if CURRENT_ENGINE_KEY == "melonds":
        for label, load in (("Load State", True), ("Save State", False)):
            if item_id == _find_save_state_slot1_id(_user32(), CURRENT_EMBEDDED_HMENU, label):
                return send_save_state_hotkey(load=load)
    if not CURRENT_CANVAS_HWND or not item_id:
        return False
    user32 = _user32()
    if not user32.IsWindow(CURRENT_CANVAS_HWND):
        return False
    user32.PostMessageW(CURRENT_CANVAS_HWND, WM_COMMAND, item_id, 0)
    return True


VK_SHIFT = 0x10
VK_F1 = 0x70
KEYEVENTF_KEYUP = 0x0002
WM_ACTIVATE = 0x0006
WM_SETFOCUS = 0x0007
WM_NCACTIVATE = 0x0086
WA_ACTIVE = 1


def _pump_sleep(seconds):
    import ctypes.wintypes as wintypes
    user32 = ctypes.windll.user32
    msg = wintypes.MSG()
    PM_REMOVE = 1
    end = time.time() + seconds
    while True:
        remaining = end - time.time()
        if remaining <= 0:
            break
        while user32.PeekMessageW(ctypes.byref(msg), None, 0, 0, PM_REMOVE):
            user32.TranslateMessage(ctypes.byref(msg))
            user32.DispatchMessageW(ctypes.byref(msg))
        time.sleep(min(0.01, remaining))


def _find_save_state_slot1_id(user32, hmenu, label="Save State"):
    tree = _menu_tree(user32, hmenu)
    for top in tree:
        if top.get("label") != "File":
            continue
        for item in top.get("items", []):
            if item.get("label") == label and item.get("items"):
                return item["items"][0].get("id")
    return None


def _linux_save_state_hotkey(load):
    if CURRENT_EMULATOR_PROC is None or CURRENT_EMULATOR_PROC.poll() is not None:
        return False
    if CURRENT_ENGINE_KEY == "mgba":
        return _mgba_bridge_request("loadstate1" if load else "savestate1")[0]
    wid = LINUX_EMU_WID
    if not wid:
        return False
    if CURRENT_ENGINE_KEY == "azahar":
        snap = _azahar_quicksaves
    else:
        st = state1_path(CURRENT_ENGINE_KEY, CURRENT_ROM_PATH)

        def snap():
            try:
                return {st: os.path.getmtime(st)} if st else {}
            except OSError:
                return {}
    before = snap()
    if not osdep.x11_keys(wid, ["F1" if load else "shift+F1"]):
        return False
    time.sleep(0.5)
    if load:
        return True
    end = time.time() + 10
    while time.time() < end:
        if any(before.get(f) != t for f, t in snap().items()):
            time.sleep(0.5)
            return True
        time.sleep(0.2)
    return False


MELONDS_STATE_ERROR = "État rapide incompatible ou non vérifié. Charge ta sauvegarde normale ou crée un nouvel état dans PKLab."


def send_save_state_hotkey(load=False, settle=None):
    if CURRENT_ENGINE_KEY in ("mgba", "azahar") and shiny4.kept():
        with _SAVE_LAUNCH_LOCK:
            kept = shiny4.kept()
            return bool(kept) and _shiny4_kept_state(kept, load, settle)
    if CURRENT_ENGINE_KEY != "melonds":
        return _send_emulator_state_hotkey(load, settle)
    with _SAVE_LAUNCH_LOCK:
        rom = CURRENT_ROM_PATH
        state = state1_path("melonds", rom)
        if state is None or shiny4.active():
            return False
        kept = shiny4.kept()
        if kept:
            return _shiny4_kept_state(kept, load, settle)
        if load:
            resume = _state1_for_resume("melonds", rom)
            if resume is None:
                return False
            patched = getattr(CURRENT_EMULATOR_PROC, "bw2_folder", None) is not None
            if patched != bw2_coop_patch.patched_state(rom, resume, _ml1_main_ram):
                return False
            if resume != state:
                before = _shiny4_mtime(state)
                if not _send_emulator_state_hotkey() or not _wait_new_file(state, before):
                    return False
                if not melonds_states.migrate(resume, state, rom):
                    Path(state).unlink(missing_ok=True)
                    return False
            return _send_emulator_state_hotkey(load, settle)
        before = _shiny4_mtime(state)
        if not _send_emulator_state_hotkey(load, settle) or not _wait_new_file(state, before):
            return False
        try:
            melonds_states.seal(state)
        except (OSError, ValueError):
            _log_ignored()
            return False
        return True


def _send_emulator_state_hotkey(load=False, settle=None):
    if CURRENT_ENGINE_KEY == "mgba" and shiny4.kept():
        return _mgba_bridge_request("loadstate1" if load else "savestate1")[0]
    if not IS_WIN:
        return _linux_save_state_hotkey(load)
    if not CURRENT_CANVAS_HWND or CURRENT_EMULATOR_PROC is None or CURRENT_EMULATOR_PROC.poll() is not None:
        return False
    user32 = _user32()
    if not user32.IsWindow(CURRENT_CANVAS_HWND):
        return False

    hmenu = user32.GetMenu(CURRENT_CANVAS_HWND)
    if hmenu:
        item_id = _find_save_state_slot1_id(user32, hmenu, "Load State" if load else "Save State")
        if item_id:
            user32.PostMessageW(CURRENT_CANVAS_HWND, WM_COMMAND, item_id, 0)
            time.sleep(0.5)
            return True

    if not OWN_HWND:
        return False
    azahar_before = _azahar_quicksaves() if CURRENT_ENGINE_KEY == "azahar" and not load else None
    kernel32 = ctypes.windll.kernel32
    current_thread_id = kernel32.GetCurrentThreadId()
    foreground_hwnd = user32.GetForegroundWindow()
    foreground_thread_id = user32.GetWindowThreadProcessId(foreground_hwnd, None) if foreground_hwnd else 0
    attached = False
    if foreground_thread_id and foreground_thread_id != current_thread_id:
        attached = bool(user32.AttachThreadInput(current_thread_id, foreground_thread_id, True))
    try:
        user32.SetForegroundWindow(OWN_HWND)
        user32.SetFocus(CURRENT_CANVAS_HWND)
    finally:
        if attached:
            user32.AttachThreadInput(current_thread_id, foreground_thread_id, False)
    _pump_sleep(0.25)
    if user32.GetForegroundWindow() != OWN_HWND:
        user32.mouse_event(0x0001, 0, 0, 0, 0)
        user32.SetForegroundWindow(OWN_HWND)
        _pump_sleep(0.15)
        if user32.GetForegroundWindow() != OWN_HWND:
            return False
    user32.PostMessageW(CURRENT_CANVAS_HWND, WM_NCACTIVATE, 1, 0)
    user32.PostMessageW(CURRENT_CANVAS_HWND, WM_ACTIVATE, WA_ACTIVE, 0)
    user32.SetFocus(CURRENT_CANVAS_HWND)
    user32.PostMessageW(CURRENT_CANVAS_HWND, WM_SETFOCUS, 0, 0)
    _pump_sleep(settle if settle is not None else 0.3 if CURRENT_ENGINE_KEY == "azahar" else 1.0)
    if user32.GetForegroundWindow() != OWN_HWND:
        return False
    if not load:
        user32.keybd_event(VK_SHIFT, 0, 0, 0)
        _pump_sleep(0.05)
    user32.keybd_event(VK_F1, 0, 0, 0)
    _pump_sleep(0.05)
    user32.keybd_event(VK_F1, 0, KEYEVENTF_KEYUP, 0)
    _pump_sleep(0.05)
    if not load:
        user32.keybd_event(VK_SHIFT, 0, KEYEVENTF_KEYUP, 0)
    _pump_sleep(0.3)
    if azahar_before is not None:
        end = time.time() + 10
        while time.time() < end:
            now = _azahar_quicksaves()
            if any(azahar_before.get(f) != t for f, t in now.items()):
                _pump_sleep(0.5)
                break
            _pump_sleep(0.2)
    return True


STATE1_EXT = {"mgba": ".ss1"}


def _azahar_user():
    kept = shiny4.kept()
    return os.path.join(kept["dir"] if kept and kept.get("port") else AZAHAR_DIR, "user")


def _azahar_port():
    kept = shiny4.kept()
    if shiny4.active() and shiny4.S.get("ports"):
        return shiny4.S["ports"][0]
    return kept and kept.get("port") or azahar_reader.RPC_PORT


def _azahar_quicksaves():
    d = os.path.join(_azahar_user(), "states")
    try:
        return {f: os.path.getmtime(os.path.join(d, f)) for f in os.listdir(d) if f.endswith(".00.cst")}
    except OSError:
        return {}


def state1_path(engine_key, rom_path):
    if engine_key == "melonds":
        try:
            state = melonds_states.slot(BASE_DIR, rom_path) if rom_path else None
            return str(state) if state else None
        except OSError:
            return None
    if engine_key == "azahar":
        tid = _ctr_title_id(rom_path) if rom_path else None
        return os.path.join(AZAHAR_DIR, "user", "states", f"{tid:016X}.00.cst") if tid else None
    ext = STATE1_EXT.get(engine_key)
    return os.path.splitext(rom_path)[0] + ext if ext and rom_path else None


def _state1_for_resume(engine_key, rom_path):
    state = state1_path(engine_key, rom_path)
    with _SAVE_LAUNCH_LOCK:
        try:
            if engine_key == "melonds":
                bw2_coop_patch.recover_state(state)
            if engine_key == "melonds" and not melonds_states.matches(state):
                if state and os.path.exists(state):
                    return None
                old = melonds_states.legacy(rom_path)
                state = str(old) if old else None
            if not state:
                return None
            stamp = os.stat(state).st_mtime_ns
            save_path = _battery_save_path(engine_key, rom_path)
            edited = _save_edit_times().get(_save_identity(save_path), 0) if save_path else 0
            return state if stamp >= edited or not os.path.isfile(save_path) else None
        except OSError:
            return None


def _ml1_main_ram(path, key):
    try:
        with open(path, "rb") as f:
            head = f.read(0x401000)
    except OSError:
        return None
    p = head.find(key.encode() + b"\0", 0x3FFE00)
    base = p - 0x3FFE00
    if p < 0 or base > 0x1000 or len(head) < base + 0x400000:
        return None
    return head[base:base + 0x400000]


def _ram_match(a, b, step=0x1000):
    n = min(len(a), len(b)) // step
    return sum(a[i * step:(i + 1) * step] == b[i * step:(i + 1) * step] for i in range(n)) / max(1, n)


def _thumb(img, engine_key):
    np = ui_backgrounds.np
    img = ui_backgrounds._frame(img, engine_key)
    h, w = img.shape[:2]
    g = img[:, :, :3].astype(np.float32).mean(axis=2)
    ys = (np.arange(24) * h // 24)
    xs = (np.arange(40) * w // 40)
    return g[np.ix_(ys, xs)]


def _game_ready(engine_key):
    if STATE is None:
        return False
    if engine_key == "melonds":
        return STATE.mem is not None and NdsReader.find_main_ram(STATE.mem) is not None
    if engine_key == "azahar":
        return STATE.ctr is not None and bool(getattr(STATE.ctr, "title", None))
    return True


def _state_loaded_probe(engine_key, st, rom):
    if engine_key == "melonds" and STATE is not None and STATE.mem is not None:
        found = NdsReader.find_main_ram(STATE.mem)
        ref = _ml1_main_ram(st, found[1]) if found else None
        if ref is not None:
            def ram():
                try:
                    return _ram_match(STATE.mem.pm.read_bytes(found[0], 0x400000), ref)
                except Exception:
                    _log_ignored()
                    return 0.0
            return ram, 0.6
    if engine_key == "azahar":
        log = os.path.join(_azahar_user(), "log", "azahar_log.txt")
        try:
            start = os.path.getsize(log)
        except OSError:
            start = None
        if start is not None:
            def loaded():
                try:
                    with open(log, "rb") as f:
                        f.seek(start)
                        data = f.read()
                    return 1.0 if b"Load completed" in data else 0.25 if b"Begin load" in data else 0.0
                except OSError:
                    return 0.0
            return loaded, 0.5
    shot = state_shot_path(rom)
    try:
        fresh = os.path.getmtime(shot) + 5 >= os.path.getmtime(st)
        with open(shot, "rb") as f:
            ref_img = ui_backgrounds.from_png(f.read()) if fresh else None
    except OSError:
        ref_img = None
    if ref_img is None or not IS_WIN:
        return None
    ref_t = _thumb(ref_img, engine_key)

    def screen():
        img = ui_backgrounds.capture_hwnd(CURRENT_CANVAS_HWND)
        if img is None:
            return 0.0
        return 1.0 - min(1.0, float(ui_backgrounds.np.abs(_thumb(img, engine_key) - ref_t).mean()) / 64.0)
    return screen, 0.75


_STATE1_RELAUNCH = {}


def _load_state1_when_ready(proc):
    end = time.time() + 40
    while time.time() < end and proc.poll() is None:
        if CURRENT_EMULATOR_PROC is proc and (CURRENT_CANVAS_HWND or LINUX_EMU_WID):
            break
        time.sleep(0.3)
    else:
        if STATE:
            if proc.poll() is not None:
                STATE.log("[State 1] abandon : émulateur fermé pendant l’attente de la fenêtre")
            else:
                STATE.log("[State 1] abandon : fenêtre de l’émulateur non détectée après 40 s")
        return
    engine_key, rom = CURRENT_ENGINE_KEY, CURRENT_ROM_PATH
    st = _state1_for_resume(engine_key, rom)
    if not st:
        if STATE:
            STATE.log("[State 1] abandon : aucun état 1 utilisable")
        return
    end = time.time() + (60 if engine_key == "azahar" else 25)
    ready = False
    while time.time() < end and CURRENT_EMULATOR_PROC is proc and proc.poll() is None:
        try:
            ready = _game_ready(engine_key)
        except Exception:
            _log_ignored()
            ready = False
        if ready:
            break
        time.sleep(0.5)
    time.sleep(0.0 if engine_key == "azahar" else 2.0)
    try:
        probe = _state_loaded_probe(engine_key, st, rom)
    except Exception:
        _log_ignored()
        probe = None
    before = None
    if probe:
        try:
            before = probe[0]()
        except Exception:
            _log_ignored()
            probe = None
    for attempt in range(1, 5):
        with _SAVE_LAUNCH_LOCK:
            if CURRENT_EMULATOR_PROC is not proc or proc.poll() is not None:
                if STATE:
                    STATE.log("[State 1] abandon : émulateur fermé ou remplacé avant l’envoi")
                return
            if not _state1_for_resume(engine_key, rom):
                if STATE:
                    STATE.log("[State 1] abandon : état 1 devenu inutilisable avant l’envoi")
                return
            if not _send_load_state1(None if attempt == 1 else 1.0) and engine_key == "melonds":
                if STATE:
                    STATE.log(f"[State 1] {MELONDS_STATE_ERROR}")
                return
        sent = time.time()
        if probe is None:
            if STATE:
                STATE.log(f"[State 1] chargement envoyé (jeu prêt : {ready}, non vérifiable)")
            return
        score = 0.0
        wait_end = time.time() + (15.0 if engine_key == "azahar" else 4.0)
        while time.time() < wait_end and proc.poll() is None:
            time.sleep(0.5)
            try:
                score = probe[0]()
            except Exception:
                _log_ignored()
                score = 0.0
            if score >= probe[1] and score > before + 0.05:
                break
            if engine_key == "azahar" and time.time() > sent + 3.0:
                break
        if STATE:
            STATE.log(f"[State 1] essai {attempt} : {before:.2f} -> {score:.2f} (seuil {probe[1]:.2f})")
        if engine_key == "azahar":
            azahar_reader.PAUSE["until"] = 0.0
            if proc.poll() is None and score > 0.0:
                return
        if score >= probe[1] and score > before + 0.05:
            return
        if proc.poll() is not None:
            azahar_reader.PAUSE["until"] = 0.0
            code = (proc.returncode or 0) & 0xFFFFFFFF
            if CURRENT_EMULATOR_PROC is proc and 0xC0000000 <= code < 0xFFFFFFFF and time.time() - _STATE1_RELAUNCH.get(rom, 0.0) > 120:
                _STATE1_RELAUNCH[rom] = time.time()
                if STATE:
                    STATE.log(f"[State 1] émulateur fermé pendant le chargement (code {proc.returncode}), relance")
                launch_emulator(engine_key, rom, load_state=True)
            return
        time.sleep(1.5)


def _send_load_state1(settle=None):
    if CURRENT_ENGINE_KEY == "azahar":
        azahar_reader.PAUSE["until"] = time.time() + 25.0
        time.sleep(0.3)
    if not IS_WIN:
        return send_save_state_hotkey(load=True)
    if not CURRENT_CANVAS_HWND:
        return
    user32 = _user32()
    hidden = not user32.IsWindowVisible(CURRENT_CANVAS_HWND)
    if hidden:
        user32.ShowWindow(CURRENT_CANVAS_HWND, SW_SHOW)
    loaded = send_save_state_hotkey(load=True, settle=settle)
    if hidden and not EMBED_DESIRED_VISIBLE:
        user32.ShowWindow(CURRENT_CANVAS_HWND, SW_HIDE)
    return loaded


def _window_rect(user32, hwnd):
    rect = _RECT()
    user32.GetWindowRect(hwnd, ctypes.byref(rect))
    return rect.left, rect.top, rect.right, rect.bottom


def _client_size(user32, hwnd):
    rect = _RECT()
    user32.GetClientRect(hwnd, ctypes.byref(rect))
    return rect.right - rect.left, rect.bottom - rect.top


def _embed_width(width):
    drawer, compact = _SOCIAL_GAME_LAYOUT or (0, False)
    left = 0 if compact else CURRENT_SIDEBAR_PX
    return left, max(width - round(width * drawer) - left, 1)


def set_social_game_layout(layout):
    global _SOCIAL_GAME_LAYOUT
    if not IS_WIN:
        return
    with _EMBED_LAYOUT_LOCK:
        was_open = _SOCIAL_GAME_LAYOUT is not None
        _SOCIAL_GAME_LAYOUT = layout
        resize_embedded_canvas()
        if layout is None:
            _restore_melonds_inputs()
            _restore_azahar_inputs()
            if was_open and CURRENT_ENGINE_KEY == "mgba":
                _set_mgba_input_lock(False)
        elif not was_open:
            if CURRENT_ENGINE_KEY == "mgba":
                _set_mgba_input_lock(True)
            elif CURRENT_ENGINE_KEY == "azahar" and CURRENT_EMULATOR_PROC is not None:
                for proc in shiny4.S["procs"] if shiny4.active() else [CURRENT_EMULATOR_PROC]:
                    if not _block_azahar_inputs(proc) and STATE:
                        STATE.log("[Amis] Verrou des commandes Azahar indisponible")
            elif CURRENT_ENGINE_KEY == "melonds":
                processes = shiny4.S["procs"] if shiny4.active() else [CURRENT_EMULATOR_PROC]
                for proc in processes:
                    if proc is not None and not _block_melonds_inputs(proc) and STATE:
                        STATE.log("[Amis] Verrou des commandes melonDS indisponible")



def set_embed_visibility(visible=None, overlay=None):
    global EMBED_DESIRED_VISIBLE, _EMBED_USER_VISIBLE, _EMBED_OVERLAY
    with _EMBED_LAYOUT_LOCK:
        if visible is not None:
            _EMBED_USER_VISIBLE = bool(visible)
        if overlay is not None:
            _EMBED_OVERLAY = bool(overlay)
        shown = _EMBED_USER_VISIBLE and not _EMBED_OVERLAY
        changed = shown != EMBED_DESIRED_VISIBLE
        EMBED_DESIRED_VISIBLE = shown
        if not IS_WIN:
            return False
        user32 = _user32()
        windows = list(shiny4.S["hwnds"]) if shiny4.active() else [CURRENT_CANVAS_HWND]
        ok = False
        for hwnd in windows:
            if not hwnd or not user32.IsWindow(hwnd):
                continue
            if shown and hwnd == _SOCIAL_SPECTATE_HIDDEN:
                continue
            if changed or visible is not None:
                user32.ShowWindow(hwnd, SW_SHOW if shown else SW_HIDE)
            ok = True
        return ok

_MGBA_LOCK_STAMP = 0.0


def _mgba_lock_files():
    name = os.path.basename(_MGBA_SOCIAL_INPUT_LOCK)
    if shiny4.active() and shiny4.S.get("engine") == "mgba":
        return [os.path.join(d, name) for d in shiny4.S["dirs"]]
    return [_bridge_file(_MGBA_SOCIAL_INPUT_LOCK)]


def _set_mgba_input_lock(locked):
    global _MGBA_LOCK_STAMP
    for path in _mgba_lock_files():
        if locked:
            with open(path, "w", encoding="ascii") as f:
                f.write(str(int(time.time())))
        else:
            try:
                os.remove(path)
            except FileNotFoundError:
                pass
    _MGBA_LOCK_STAMP = time.time() if locked else 0.0


def _refresh_mgba_input_lock():
    if not _MGBA_LOCK_STAMP or time.time() - _MGBA_LOCK_STAMP < 1:
        return
    if not _EMBED_LAYOUT_LOCK.acquire(blocking=False):
        return
    try:
        if _MGBA_LOCK_STAMP and _SOCIAL_GAME_LAYOUT is not None:
            _set_mgba_input_lock(True)
    except OSError:
        _log_ignored()
    finally:
        _EMBED_LAYOUT_LOCK.release()


def resize_embedded_canvas():
    with _EMBED_LAYOUT_LOCK:
        _resize_embedded_canvas()


def _resize_embedded_canvas():
    global CURRENT_CANVAS_HWND, _LAST_RESIZE_PARAMS, _SOCIAL_GAME_CLIPPED, _SOCIAL_SPECTATE_HIDDEN
    if IS_WIN and (_SOCIAL_GAME_LAYOUT is not None or _SOCIAL_GAME_DISABLED):
        user32 = _user32()
        windows = shiny4.S["hwnds"] if shiny4.active() else [CURRENT_CANVAS_HWND]
        if _SOCIAL_GAME_LAYOUT is None:
            for hwnd in _SOCIAL_GAME_DISABLED:
                if user32.IsWindow(hwnd):
                    user32.EnableWindow(hwnd, True)
            _SOCIAL_GAME_DISABLED.clear()
        else:
            for hwnd in windows:
                if hwnd and user32.IsWindow(hwnd) and user32.IsWindowEnabled(hwnd):
                    user32.EnableWindow(hwnd, False)
                    _SOCIAL_GAME_DISABLED.add(hwnd)
    if _SOCIAL_GAME_CLIPPED and (_SOCIAL_GAME_LAYOUT is None or _SOCIAL_GAME_CLIPPED != CURRENT_CANVAS_HWND):
        if _user32().IsWindow(_SOCIAL_GAME_CLIPPED):
            shiny4.unclip(_SOCIAL_GAME_CLIPPED)
        _SOCIAL_GAME_CLIPPED = None
    if _SOCIAL_GAME_LAYOUT == _SOCIAL_SPECTATE_LAYOUT and CURRENT_CANVAS_HWND and not shiny4.active():
        user32 = _user32()
        if user32.IsWindow(CURRENT_CANVAS_HWND):
            if user32.IsWindowVisible(CURRENT_CANVAS_HWND):
                user32.ShowWindow(CURRENT_CANVAS_HWND, SW_HIDE)
                _SOCIAL_SPECTATE_HIDDEN = CURRENT_CANVAS_HWND
            return
    if _SOCIAL_SPECTATE_HIDDEN is not None:
        if _SOCIAL_SPECTATE_HIDDEN == CURRENT_CANVAS_HWND and EMBED_DESIRED_VISIBLE:
            _user32().ShowWindow(CURRENT_CANVAS_HWND, 4)
        _SOCIAL_SPECTATE_HIDDEN = None
    if shiny4.active():
        shiny4.tile()
        return
    if not CURRENT_CANVAS_HWND or not OWN_HWND:
        return
    user32 = _user32()
    if not user32.IsWindow(CURRENT_CANVAS_HWND):
        CURRENT_CANVAS_HWND = None
        _LAST_RESIZE_PARAMS = None
        return
    width, height = _client_size(user32, OWN_HWND)
    params = (CURRENT_CANVAS_HWND, width, height, CURRENT_SIDEBAR_PX, CURRENT_BAND_PX, _SOCIAL_GAME_LAYOUT)
    if params == _LAST_RESIZE_PARAMS:
        return
    _LAST_RESIZE_PARAMS = params

    embed_x, embed_w = _embed_width(width)
    if _SOCIAL_GAME_LAYOUT is None:
        band = max(0, min(CURRENT_BAND_PX, (embed_w - 200) // 2))
        embed_x, embed_w = embed_x + band, embed_w - 2 * band
    embed_y = TOPBAR_HEIGHT_PX
    embed_h = max(height - TOPBAR_HEIGHT_PX, 50)
    _fit_and_center(user32, CURRENT_CANVAS_HWND, embed_x, embed_y, max(embed_w, 50), embed_h)
    if _SOCIAL_GAME_LAYOUT is not None:
        x, y, actual_w, actual_h, *_ = _EMBED_PLACED[1]
        clip_w = max(1, min(actual_w, embed_x + embed_w - x))
        clip_h = max(1, min(actual_h, embed_y + embed_h - y))
        if (clip_w, clip_h) != (actual_w, actual_h):
            shiny4._clip(CURRENT_CANVAS_HWND, clip_w, clip_h, True)
            _SOCIAL_GAME_CLIPPED = CURRENT_CANVAS_HWND
        elif _SOCIAL_GAME_CLIPPED:
            shiny4.unclip(CURRENT_CANVAS_HWND)
            _SOCIAL_GAME_CLIPPED = None


def _embed_geometry(user32, hwnd):
    l, t, r, b = _window_rect(user32, hwnd)
    origin = _POINT()
    user32.ClientToScreen(OWN_HWND, ctypes.byref(origin))
    return (l - origin.x, t - origin.y, r - l, b - t, user32.GetParent(hwnd),
            user32.GetWindowLongW(hwnd, GWL_STYLE) & 0xFFFFFFFF & (WS_CHILD | WS_POPUP | WS_CAPTION | WS_THICKFRAME))


def _make_child(user32, hwnd, parent):
    style = user32.GetWindowLongW(hwnd, GWL_STYLE) & 0xFFFFFFFF
    style &= ~(WS_POPUP | WS_CAPTION | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX)
    style |= WS_CHILD
    user32.SetWindowLongW(hwnd, GWL_STYLE, _to_signed32(style))
    if user32.GetParent(hwnd) != parent:
        user32.SetParent(hwnd, parent)


_PAD_SEEN = [None, None]


def _pad_drifted(hwnd):
    if CURRENT_ENGINE_KEY != "melonds":
        return False
    found = shiny4.measured_pad(hwnd)
    if found is None or found == shiny4.S.setdefault("pads", {}).get(hwnd, (0, 0)):
        _PAD_SEEN[:] = None, None
        return False
    if _PAD_SEEN != [hwnd, found]:
        _PAD_SEEN[:] = hwnd, found
        return False
    shiny4.S["pads"][hwnd] = found
    _PAD_SEEN[:] = None, None
    return True


def _check_embed_placement(user32):
    global _LAST_RESIZE_PARAMS
    hwnd, placed = CURRENT_CANVAS_HWND, _EMBED_PLACED
    if not hwnd or not OWN_HWND or not placed or placed[0] != hwnd or not user32.IsWindow(hwnd):
        return
    now = _embed_geometry(user32, hwnd)
    if now == placed[1] and not _pad_drifted(hwnd):
        return
    t = time.time()
    _EMBED_REFITS[:] = [x for x in _EMBED_REFITS if t - x < 10] + [t]
    if len(_EMBED_REFITS) > 4:
        return
    if now[4] != OWN_HWND or now[5] != placed[1][5]:
        _make_child(user32, hwnd, OWN_HWND)
    _LAST_RESIZE_PARAMS = None
    resize_embedded_canvas()


def _fit_melonds(user32, hwnd, x, y, w, h):
    pad = shiny4.S.setdefault("pads", {}).get(hwnd, (0, 0))
    user32.SetWindowPos(hwnd, 0, x, y, w + pad[0], h + pad[1], SWP_NOZORDER | SWP_FRAMECHANGED | SWP_NOACTIVATE)
    left, top, right, bottom = _window_rect(user32, hwnd)
    shiny4._clip(hwnd, right - left - pad[0], bottom - top - pad[1], any(pad))


def _fit_and_center(user32, hwnd, x, y, w, h):
    global _EMBED_PLACED
    _EMBED_PLACED = None
    if CURRENT_ENGINE_KEY == "melonds":
        _fit_melonds(user32, hwnd, x, y, w, h)
        _EMBED_PLACED = (hwnd, _embed_geometry(user32, hwnd))
        return
    req_w, req_h = w, h
    actual_w, actual_h = w, h
    for _ in range(4):
        user32.SetWindowPos(hwnd, 0, x, y, req_w, req_h, SWP_NOZORDER | SWP_FRAMECHANGED)
        l, t, r, b = _window_rect(user32, hwnd)
        actual_w, actual_h = max(r - l, 1), max(b - t, 1)
        if actual_w <= w and actual_h <= h:
            break
        shrink = min(w / actual_w, h / actual_h) * 0.97
        req_w = max(int(req_w * shrink), 50)
        req_h = max(int(req_h * shrink), 50)

    if actual_w < w or actual_h < h:
        centered_x = x + max((w - actual_w) // 2, 0)
        centered_y = y + max((h - actual_h) // 2, 0)
        user32.SetWindowPos(hwnd, 0, centered_x, centered_y, actual_w, actual_h, SWP_NOZORDER)
    _EMBED_PLACED = (hwnd, _embed_geometry(user32, hwnd))


def set_sidebar_collapsed(collapsed, band=0):
    global CURRENT_SIDEBAR_PX, CURRENT_BAND_PX
    CURRENT_BAND_PX = int(band) if type(band) in (int, float) and 0 <= band <= 4000 else 0
    CURRENT_SIDEBAR_PX = SIDEBAR_COLLAPSED_PX if collapsed else SIDEBAR_EXPANDED_PX
    resize_embedded_canvas()


LINUX_EMU_WID = None


def _track_linux_window(engine_key, proc):
    global LINUX_EMU_WID
    hint = EMBED_TITLE_HINTS.get(engine_key, "").rstrip(" -")
    end = time.time() + 30
    while time.time() < end and proc.poll() is None and CURRENT_EMULATOR_PROC is proc:
        pids = osdep.descendants(proc.pid)
        wid = osdep.x11_window(pids, hint)
        if wid:
            LINUX_EMU_WID = wid
            if EMULATOR_BUNDLES[engine_key]["needs_script"]:
                time.sleep(1.0)
                script = osdep.x11_window(pids, "Script")
                if script and script != wid:
                    osdep._xdotool("windowminimize", str(script))
            return
        time.sleep(0.5)


def embed_emulator_window(engine_key, pid):
    global CURRENT_CANVAS_HWND, OWN_HWND, CURRENT_EMBEDDED_HMENU, _LAST_RESIZE_PARAMS
    _LAST_RESIZE_PARAMS = None
    title_hint = EMBED_TITLE_HINTS.get(engine_key)
    if not title_hint:
        return
    emu_hwnd = _find_window_containing(pid, title_hint)
    if not emu_hwnd:
        return
    own_hwnd = OWN_HWND or _find_window_containing(os.getpid(), "PKLab", timeout=10.0)
    if not own_hwnd:
        return
    OWN_HWND = own_hwnd
    user32 = _user32()

    CURRENT_EMBEDDED_HMENU = user32.GetMenu(emu_hwnd) or None

    if engine_key == "melonds":
        shiny4.S["pads"] = {emu_hwnd: shiny4.frame_pad(emu_hwnd)}
    _make_child(user32, emu_hwnd, own_hwnd)
    CURRENT_CANVAS_HWND = emu_hwnd
    if not EMBED_DESIRED_VISIBLE and engine_key != "melonds":
        user32.ShowWindow(emu_hwnd, SW_HIDE)
    for _ in range(4):
        resize_embedded_canvas()
        time.sleep(0.75)

    if engine_key == "melonds" and not EMBED_DESIRED_VISIBLE and CURRENT_CANVAS_HWND and user32.IsWindow(CURRENT_CANVAS_HWND):
        user32.ShowWindow(CURRENT_CANVAS_HWND, SW_HIDE)


def _focus_embedded(user32):
    hwnd = CURRENT_CANVAS_HWND
    if _SOCIAL_GAME_LAYOUT is not None or not hwnd or not user32.IsWindow(hwnd):
        return
    kernel32 = ctypes.windll.kernel32
    me = kernel32.GetCurrentThreadId()
    target = user32.GetWindowThreadProcessId(hwnd, None)
    attached = bool(target and target != me and user32.AttachThreadInput(me, target, True))
    try:
        user32.SetFocus(hwnd)
    finally:
        if attached:
            user32.AttachThreadInput(me, target, False)


def flash_main_window():
    if not IS_WIN or not CURRENT_CANVAS_HWND:
        return False
    try:
        user32 = ctypes.WinDLL("user32")
        user32.GetAncestor.argtypes = [ctypes.c_void_p, ctypes.c_uint]
        user32.GetAncestor.restype = ctypes.c_void_p
        user32.GetForegroundWindow.restype = ctypes.c_void_p
        root = user32.GetAncestor(ctypes.c_void_p(CURRENT_CANVAS_HWND), 2)
        if not root or user32.GetForegroundWindow() == root:
            return False

        class FLASHWINFO(ctypes.Structure):
            _fields_ = [("cbSize", ctypes.c_uint), ("hwnd", ctypes.c_void_p), ("dwFlags", ctypes.c_uint),
                        ("uCount", ctypes.c_uint), ("dwTimeout", ctypes.c_uint)]

        fi = FLASHWINFO(ctypes.sizeof(FLASHWINFO), root, 0x3 | 0xC, 0, 0)
        user32.FlashWindowEx.argtypes = [ctypes.POINTER(FLASHWINFO)]
        return bool(user32.FlashWindowEx(ctypes.byref(fi)) or True)
    except Exception:
        _log_ignored()
        return False


def _focus_guard_loop():
    if not IS_WIN:
        return
    user32 = _user32()
    was_down = False
    pt = _POINT()
    next_check = 0.0
    while True:
        hwnd = CURRENT_CANVAS_HWND
        if hwnd and time.time() >= next_check:
            next_check = time.time() + 0.3
            try:
                _check_embed_placement(user32)
            except Exception:
                _log_ignored()
        if not hwnd or not EMBED_DESIRED_VISIBLE or _SOCIAL_GAME_LAYOUT is not None:
            was_down = False
            time.sleep(0.2)
            continue
        down = bool(user32.GetAsyncKeyState(0x01) & 0x8000 or user32.GetAsyncKeyState(0x02) & 0x8000)
        if down and not was_down and user32.GetCursorPos(ctypes.byref(pt)):
            under = user32.WindowFromPoint(pt)
            if under and (under == hwnd or user32.IsChild(hwnd, under)):
                try:
                    _focus_embedded(user32)
                except Exception:
                    _log_ignored()
        was_down = down
        time.sleep(0.02)


SPEED_STEPS = (1, 2, 5, 10, 20, 100)
MELONDS_FPS = (60.0, 1000.0, 30.0)
_MELONDS_FPS_SIG = struct.pack("<ddd", *MELONDS_FPS)
_MGBA_SYNC_SIG = bytes.fromhex("000200000000")
_MGBA_MAX_WATER = 0x100000
_MGBA_FPS60 = struct.pack("<f", 60.0)
CURRENT_SPEED = 1
_SPEED_TARGET = {"pid": None, "addr": None, "fmt": None, "base": None, "pm": None}
_SPEED_LOCK = threading.Lock()
_SPEED_SCAN_CHUNK = 0x200000
SPEED_AUTO_RESET = {"pending": False}


def _speed_available():
    if shiny4.active():
        return True
    return (CURRENT_ENGINE_KEY in ("melonds", "mgba", "azahar") and (CURRENT_CANVAS_HWND is not None or not IS_WIN)
            and CURRENT_EMULATOR_PROC is not None and CURRENT_EMULATOR_PROC.poll() is None)


def _win_regions(pm, want):
    import pymem.memory
    addr = 0
    while addr < 0x7FFFFFFF0000:
        try:
            mbi = pymem.memory.virtual_query(pm.process_handle, addr)
        except Exception:
            _log_ignored()
            return
        base, size = mbi.BaseAddress or 0, mbi.RegionSize
        if not size:
            return
        if mbi.State == 0x1000 and want(mbi) and size < 0x10000000:
            yield base, size
        addr = base + size


def _speed_regions(pm, engine_key):
    if not IS_WIN:
        return pm.rw_regions(max_size=0x10000000 - 1, files=engine_key == "azahar")
    if engine_key == "azahar":
        return _win_regions(pm, lambda m: m.Type == 0x1000000 and m.Protect in (0x04, 0x08))
    return _win_regions(pm, lambda m: m.Protect == 0x04 and m.Type == 0x20000)


_MELONDS_11_SHA256 = "04738277ba1d7ea0b7408608755d746193a68a9bfa628e2759140a9f2d5ab109"
_MELONDS_BUTTON_NAMES = "A B Select Start Right Left Up Down R L X Y".split()
_MELONDS_HOTKEY_NAMES = (
    "Lid Mic Pause Reset FastForward FrameLimitToggle FullscreenToggle SwapScreens SwapScreenEmphasis "
    "SolarSensorDecrease SolarSensorIncrease FrameStep PowerButton VolumeUp VolumeDown SlowMo FastForwardToggle "
    "SlowMoToggle GuitarGripGreen GuitarGripRed GuitarGripYellow GuitarGripBlue"
).split()
_MELONDS_HOTKEY_NAMES = ["HK_" + name for name in _MELONDS_HOTKEY_NAMES]
_MELONDS_INPUT_LOCKS = {}
_COOP_DS_KEYS = None


def _melonds_input_mappings(exe):
    import hashlib
    import tomllib
    with open(exe, "rb") as binary:
        if hashlib.file_digest(binary, "sha256").hexdigest() != _MELONDS_11_SHA256:
            return None
    with open(os.path.join(os.path.dirname(exe), "melonDS.toml"), "rb") as file:
        settings = tomllib.load(file).get("Instance0", {})
    mappings = [settings.get(device, {}).get(name, -1) & 0xFFFFFFFF
                for names in (_MELONDS_BUTTON_NAMES, _MELONDS_HOTKEY_NAMES)
                for device in ("Keyboard", "Joystick") for name in names]
    if sum(value != 0xFFFFFFFF for value in mappings[:12]) < 4:
        return None
    return struct.pack(f"<{len(mappings)}I", *mappings)


def _find_melonds_input_mappings(pm, mappings):
    target = None
    for base, size in _speed_regions(pm, "melonds"):
        for offset in range(0, size, _SPEED_SCAN_CHUNK):
            try:
                data = pm.read_bytes(base + offset, min(_SPEED_SCAN_CHUNK + len(mappings), size - offset))
            except Exception:
                break
            match = data.find(mappings)
            while 0 <= match < _SPEED_SCAN_CHUNK:
                location = base + offset + match
                if location % 4 == 0:
                    if target is not None:
                        return None
                    target = location
                match = data.find(mappings, match + 1)
    return target


def _trade_input_reader(proc, exe):
    import pymem

    mappings = _melonds_input_mappings(exe)
    if mappings is None or proc.poll() is not None:
        return None
    pm = pymem.Pymem()
    pm.open_process_from_id(proc.pid)
    try:
        address = _find_melonds_input_mappings(pm, mappings)
    finally:
        pm.close_process()
    if address is not None:
        return address, address + len(mappings) + 80
    return None


def _block_melonds_inputs(proc, address=None):
    keys = _COOP_DS_KEYS
    if keys is not None and keys[0] is proc:
        keys[1].release(pause=True)
    try:
        return _lock_melonds_inputs(proc, address)
    finally:
        if keys is not None and keys[0] is proc and proc not in _MELONDS_INPUT_LOCKS:
            keys[1].resume()


def _lock_melonds_inputs(proc, address=None):
    if proc in _MELONDS_INPUT_LOCKS:
        return True
    import pymem
    if proc.poll() is not None or not isinstance(proc.args, (list, tuple)):
        return False
    pm = None
    try:
        mappings = _melonds_input_mappings(proc.args[0])
        if mappings is None:
            return False
        pm = pymem.Pymem()
        pm.open_process_from_id(proc.pid)
        if address is None:
            address = _find_melonds_input_mappings(pm, mappings)
        if address is None:
            return False
        key_mask = address + len(mappings) + 48
        masks = struct.unpack("<II24xI", pm.read_bytes(key_mask, 36))
        if any(value > 0xFFF for value in masks):
            return False
        if pm.read_bytes(address, len(mappings)) != mappings:
            return False
        _MELONDS_INPUT_LOCKS[proc] = (pm, address, mappings)
        pm.write_bytes(address, b"\xff" * len(mappings), len(mappings))
        neutral = struct.pack("<II24xI", 0xFFF, 0xFFF, 0xFFF)
        pm.write_bytes(key_mask, neutral, len(neutral))
        return True
    except Exception:
        _log_ignored()
        return False
    finally:
        if pm and pm.process_handle and proc not in _MELONDS_INPUT_LOCKS:
            pm.close_process()


def _restore_melonds_inputs(only_proc=None):
    for proc, (pm, address, mappings) in list(_MELONDS_INPUT_LOCKS.items()):
        if only_proc is not None and proc is not only_proc:
            continue
        try:
            if proc.poll() is None:
                current = pm.read_bytes(address, len(mappings))
                if current == b"\xff" * len(mappings):
                    pm.write_bytes(address, mappings, len(mappings))
                elif current != mappings:
                    continue
        except Exception:
            _log_ignored()
            continue
        pm.close_process()
        del _MELONDS_INPUT_LOCKS[proc]
        keys = _COOP_DS_KEYS
        if keys is not None and keys[0] is proc:
            keys[1].resume()


def _coop_melon_keys(proc):
    import pymem
    if proc.poll() is not None or not isinstance(proc.args, (list, tuple)):
        return None
    pm = None
    try:
        mappings = _melonds_input_mappings(proc.args[0])
        if mappings is None:
            return None
        pm = pymem.Pymem()
        pm.open_process_from_id(proc.pid)
        address = _find_melonds_input_mappings(pm, mappings)
        if address is None or pm.read_bytes(address, len(mappings)) != mappings:
            pm.close_process()
            return None
        return coop_collision.MelonKeys(pm, address, len(mappings))
    except Exception:
        _log_ignored()
        if pm is not None and pm.process_handle:
            pm.close_process()
        return None


def _mgba_twin_lock(pm, data, start, a):
    try:
        twin = data[a - 0x48:a - 0x40] if a >= 0x48 else pm.read_bytes(start + a - 0x48, 8)
    except Exception:
        return False
    return twin[2:] == _MGBA_SYNC_SIG


def _find_speed_target(pm, engine_key):
    hits = []
    for base, size in _speed_regions(pm, engine_key):
        if len(hits) >= 2:
            break
        off = 0
        while off < size and len(hits) < 2:
            try:
                data = pm.read_bytes(base + off, min(_SPEED_SCAN_CHUNK + 32, size - off))
            except Exception:
                _log_ignored()
                break
            if engine_key == "melonds":
                i = data.find(_MELONDS_FPS_SIG)
                while 0 <= i < _SPEED_SCAN_CHUNK:
                    if (off + i) % 8 == 0:
                        hits.append((base + off + i, "<d", MELONDS_FPS[0]))
                    i = data.find(_MELONDS_FPS_SIG, i + 1)
            elif not IS_WIN:
                i = data.find(_MGBA_FPS60)
                while 0 <= i < _SPEED_SCAN_CHUNK:
                    a = base + off + i
                    if a % 4 == 0:
                        try:
                            ctx = data[i - 0x20:i] if i >= 0x20 else pm.read_bytes(a - 0x20, 0x20)
                        except Exception:
                            _log_ignored()
                            ctx = b""
                        if len(ctx) == 0x20 and not any(ctx[:0x18]) and any(ctx[0x18:0x1C]) and not any(ctx[0x1C:]):
                            hits.append((a, "<f", 60.0))
                    i = data.find(_MGBA_FPS60, i + 1)
            else:
                i = data.find(_MGBA_SYNC_SIG)
                while 0 <= i < _SPEED_SCAN_CHUNK + 2:
                    a = i - 2
                    if a >= 0 and (off + a) % 4 == 0 and a + 0x14 <= len(data):
                        water, fps = struct.unpack_from("<Qf", data, a + 8)
                        if water < _MGBA_MAX_WATER and 59.0 <= fps <= 61.0 and _mgba_twin_lock(pm, data, base + off, a):
                            hits.append((base + off + a + 0x10, "<f", fps))
                    i = data.find(_MGBA_SYNC_SIG, i + 1)
            off += _SPEED_SCAN_CHUNK
            time.sleep(0)
    return hits[0] if len(hits) == 1 else None


_AZAHAR_2126_2_SHA256 = "c248414eb5328cb8bb720775ace6959898e2f50a0a10221c3a1e7a14190183eb"
_AZAHAR_NEUTRAL_BUTTON = 0xB99E80
_AZAHAR_NEUTRAL_AXIS = 0xDE9A30
_AZAHAR_NEUTRAL_TOUCH = 0xDE9AA0
_AZAHAR_INPUT_GETTERS = (
    ("Keyboard", 0x1CDC7C8, 0xF4A350, _AZAHAR_NEUTRAL_BUTTON),
    ("SDL direction", 0x1CEBCF0, 0xFF3AD0, _AZAHAR_NEUTRAL_BUTTON),
    ("SDL axis button", 0x1CEBD58, 0xFF3C20, _AZAHAR_NEUTRAL_BUTTON),
    ("SDL button", 0x1CEBDC0, 0xFF3D80, _AZAHAR_NEUTRAL_BUTTON),
    ("GameCube button", 0x1CEC820, 0xFFC580, _AZAHAR_NEUTRAL_BUTTON),
    ("GameCube axis button", 0x1CEC940, 0xFFC820, _AZAHAR_NEUTRAL_BUTTON),
    ("SDL stick", 0x1CEBFB8, 0xFF44E0, _AZAHAR_NEUTRAL_AXIS),
    ("GameCube stick", 0x1CEC9A8, 0xFFC8F0, _AZAHAR_NEUTRAL_AXIS),
    ("Stick from buttons", 0x1CECC90, 0xFFE2F0, _AZAHAR_NEUTRAL_AXIS),
    ("SDL touchpad", 0x1CEC2A0, 0xFF4F30, _AZAHAR_NEUTRAL_TOUCH),
    ("UDP touchpad", 0x1CEB260, 0xFEB170, _AZAHAR_NEUTRAL_TOUCH),
    ("Touch from buttons", 0x1CECDC8, 0xFFF4B0, _AZAHAR_NEUTRAL_TOUCH),
)
_AZAHAR_INPUT_LOCKS = {}


def _write_azahar_input_getter(pm, slot, target):
    protect = ctypes.WinDLL("kernel32", use_last_error=True).VirtualProtectEx
    protect.argtypes = [ctypes.c_void_p, ctypes.c_void_p, ctypes.c_size_t, ctypes.c_ulong,
                        ctypes.POINTER(ctypes.c_ulong)]
    protect.restype = ctypes.c_int
    previous = ctypes.c_ulong()
    size = ctypes.sizeof(ctypes.c_uint64)
    if not protect(pm.process_handle, slot, size, 0x08, ctypes.byref(previous)):
        raise ctypes.WinError(ctypes.get_last_error())
    try:
        pm.write_ulonglong(slot, target)
    finally:
        if not protect(pm.process_handle, slot, size, previous.value, ctypes.byref(previous)):
            raise ctypes.WinError(ctypes.get_last_error())


def _block_azahar_inputs(proc):
    import hashlib
    import pymem
    if proc.poll() is not None or not isinstance(proc.args, (list, tuple)):
        return False
    pm = None
    try:
        with open(proc.args[0], "rb") as binary:
            if hashlib.file_digest(binary, "sha256").hexdigest() != _AZAHAR_2126_2_SHA256:
                return False
        pm = pymem.Pymem()
        pm.open_process_from_id(proc.pid)
        base = pm.base_address
        getters = [(base + slot, base + getter, base + neutral)
                   for _, slot, getter, neutral in _AZAHAR_INPUT_GETTERS]
        if any(pm.read_ulonglong(slot) != getter for slot, getter, _ in getters):
            return False
        _AZAHAR_INPUT_LOCKS[proc] = pm, getters
        for slot, _, neutral in getters:
            _write_azahar_input_getter(pm, slot, neutral)
        return True
    except Exception:
        _log_ignored()
        _restore_azahar_inputs()
        return False
    finally:
        if pm and pm.process_handle and proc not in _AZAHAR_INPUT_LOCKS:
            pm.close_process()


def _restore_azahar_inputs():
    for proc, (pm, getters) in list(_AZAHAR_INPUT_LOCKS.items()):
        try:
            if proc.poll() is None:
                for slot, getter, neutral in getters:
                    if pm.read_ulonglong(slot) == neutral:
                        _write_azahar_input_getter(pm, slot, getter)
        except Exception:
            _log_ignored()
            continue
        pm.close_process()
        del _AZAHAR_INPUT_LOCKS[proc]


_AZAHAR_LIMIT_LABEL = b"\x16frame_limit\x00" if IS_WIN else struct.pack("<Q", 11) + b"frame_limit\x00"
_AZAHAR_VALUE_BACK = 0x20 if IS_WIN else 0x28


def _find_azahar_speed_target(pm):
    for base, size in _speed_regions(pm, "azahar"):
        off = 0
        while off < size:
            try:
                data = pm.read_bytes(base + off, min(_SPEED_SCAN_CHUNK + 32, size - off))
            except Exception:
                _log_ignored()
                break
            i = data.find(_AZAHAR_LIMIT_LABEL)
            while 0 <= i < _SPEED_SCAN_CHUNK:
                v = base + off + i - _AZAHAR_VALUE_BACK
                try:
                    obj = pm.read_bytes(v - 0x18, 0x30)
                except Exception:
                    _log_ignored()
                    obj = b""
                if len(obj) == 0x30 and struct.unpack_from("<dd", obj, 0x20) == (100.0, 1000.0):
                    return (v if obj[0] else v - 0x10), "<d", 100.0
                i = data.find(_AZAHAR_LIMIT_LABEL, i + 1)
            off += _SPEED_SCAN_CHUNK
            time.sleep(0)
    return None


def _speed_target():
    proc = CURRENT_EMULATOR_PROC
    t = _SPEED_TARGET
    if t["pid"] == proc.pid and t["addr"]:
        return t
    try:
        if IS_WIN:
            import pymem
            pm = pymem.Pymem()
            pm.open_process_from_id(proc.pid)
        else:
            pm = osdep.ProcMem(osdep.find_process(osdep.LINUX_EMU_NAMES[CURRENT_ENGINE_KEY], proc.pid) or proc.pid)
    except Exception:
        _log_ignored()
        return None
    found = None
    for _ in range(8):
        found = (_find_azahar_speed_target(pm) if CURRENT_ENGINE_KEY == "azahar"
                 else _find_speed_target(pm, CURRENT_ENGINE_KEY))
        if found:
            break
        time.sleep(0.2)
    if not found:
        try:
            pm.close_process()
        except Exception:
            _log_ignored()
        return None
    t.update(pid=proc.pid, addr=found[0], fmt=found[1], base=found[2], pm=pm)
    return t


class _SpeedTargetLost(Exception):
    pass


def _write_speed(t, speed):
    want = struct.pack(t["fmt"], t["base"] * speed)
    cur = t["pm"].read_bytes(t["addr"], len(want))
    if cur == want:
        if t["fmt"] == "<f":
            _mgba_waits(t, speed)
        return
    if cur not in {struct.pack(t["fmt"], t["base"] * s) for s in SPEED_STEPS}:
        raise _SpeedTargetLost(cur.hex())
    t["pm"].write_bytes(t["addr"], want, len(want))
    if t["fmt"] == "<f":
        _mgba_waits(t, speed)


def _mgba_waits(t, speed):
    if not IS_WIN:
        return
    pm, key = t["pm"], (t["pid"], t["addr"])
    flags = {"sound": t["addr"] - 0x40, "screen": t["addr"] - 0x7C}
    if t.get("waits", (None,))[0] != key:
        t["waits"] = key, {name: pm.read_bytes(at, 1) for name, at in flags.items()}
    own = t["waits"][1]
    screen = own["screen"] == b"\x01"
    if speed == 1:
        want = dict(own)
    else:
        sound = screen or own["sound"] == b"\x01"
        want = {"sound": b"\x01" if sound and speed != SPEED_STEPS[-1] else b"\x00", "screen": b"\x00"}
    for name in ("sound", "screen") if screen else ("sound",) if own["sound"] == b"\x01" else ():
        if pm.read_bytes(flags[name], 1) in (b"\x00", b"\x01") and pm.read_bytes(flags[name], 1) != want[name]:
            pm.write_bytes(flags[name], want[name], 1)


def _speed_log(msg):
    if STATE:
        STATE.log("[Vitesse] " + msg)


X4_SPEED = {}


def _x4_speed_forget():
    for t in list(X4_SPEED.values()):
        try:
            t["pm"].close_process()
        except Exception:
            _log_ignored()
    X4_SPEED.clear()


def _x4_speed_write(speed):
    import pymem
    ok = True
    for p in list(shiny4.S["procs"]):
        if p.poll() is not None:
            continue
        t = X4_SPEED.get(p.pid)
        if t is None:
            try:
                pm = pymem.Pymem()
                pm.open_process_from_id(p.pid)
            except Exception:
                _log_ignored()
                ok = False
                continue
            found = None
            for _ in range(8):
                engine_key = shiny4.S.get("engine") or "melonds"
                found = _find_azahar_speed_target(pm) if engine_key == "azahar" else _find_speed_target(pm, engine_key)
                if found:
                    break
                time.sleep(0.2)
            if not found:
                try:
                    pm.close_process()
                except Exception:
                    _log_ignored()
                ok = False
                continue
            t = {"pid": p.pid, "addr": found[0], "fmt": found[1], "base": found[2], "pm": pm}
            X4_SPEED[p.pid] = t
        try:
            _write_speed(t, speed)
        except Exception:
            _log_ignored()
            X4_SPEED.pop(p.pid, None)
            ok = False
    return ok


def set_emulator_speed(speed):
    global CURRENT_SPEED
    if shiny4.active():
        if speed not in SPEED_STEPS:
            return False
        with _SPEED_LOCK:
            ok = _x4_speed_write(speed)
            if ok:
                CURRENT_SPEED = speed
        _speed_log(f"x{speed} {'appliqué' if ok else 'pas appliqué partout'} (4 fenêtres shiny)")
        return ok
    if speed not in SPEED_STEPS or not _speed_available():
        return False
    t0 = time.time()
    if not _SPEED_LOCK.acquire(timeout=3):
        _speed_log(f"x{speed} refusé : réglage précédent toujours en cours")
        return False
    try:
        t = _speed_target()
        if not t:
            _speed_log(f"x{speed} impossible : cible introuvable dans {CURRENT_ENGINE_KEY} ({time.time() - t0:.2f} s)")
            return False
        try:
            _write_speed(t, speed)
        except Exception as e:
            _speed_log(f"x{speed} : écriture impossible ({e!r})")
            _forget_speed_target()
            return False
        CURRENT_SPEED = speed
    finally:
        _SPEED_LOCK.release()
    _set_emulator_priority(speed >= 100)
    _speed_log(f"x{speed} appliqué ({CURRENT_ENGINE_KEY}, cible 0x{t['addr']:X}, {time.time() - t0:.2f} s)")
    return True


def _take_auto_reset():
    hit = SPEED_AUTO_RESET["pending"]
    SPEED_AUTO_RESET["pending"] = False
    return hit


def _set_emulator_priority(fast):
    proc = CURRENT_EMULATOR_PROC
    if proc is None:
        return
    try:
        k = ctypes.windll.kernel32
        k.SetPriorityClass.argtypes = [ctypes.c_void_p, ctypes.c_uint]
        k.SetPriorityClass(ctypes.c_void_p(int(proc._handle)), 0x4000 if fast else 0x20)
    except Exception:
        _log_ignored()


PAD_RESTART_ENGINES = ("mgba",)
PAD_STATE = {"restarting": False, "last": 0.0}


def _pad_api():
    try:
        u = ctypes.WinDLL("user32")
        u.GetRawInputDeviceList.argtypes = [ctypes.c_void_p, ctypes.POINTER(ctypes.c_uint), ctypes.c_uint]
        u.GetRawInputDeviceList.restype = ctypes.c_uint
        u.GetRawInputDeviceInfoW.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_void_p, ctypes.POINTER(ctypes.c_uint)]
        u.GetRawInputDeviceInfoW.restype = ctypes.c_uint
        return {"user32": u}
    except Exception:
        _log_ignored()
        return {}


class _RawDev(ctypes.Structure):
    _fields_ = [("h", ctypes.c_void_p), ("kind", ctypes.c_uint32)]


def connected_pads(api):
    if not IS_WIN:
        try:
            return frozenset(f for f in os.listdir("/dev/input") if f.startswith("js"))
        except OSError:
            return frozenset()
    u = api.get("user32")
    if not u:
        return frozenset()
    n = ctypes.c_uint(0)
    size = ctypes.sizeof(_RawDev)
    if u.GetRawInputDeviceList(None, ctypes.byref(n), size) != 0 or not n.value:
        return frozenset()
    devs = (_RawDev * (n.value + 8))()
    n = ctypes.c_uint(n.value + 8)
    got = u.GetRawInputDeviceList(devs, ctypes.byref(n), size)
    if got in (0xFFFFFFFF, 0):
        return frozenset()
    found = set()
    for d in devs[:got]:
        if d.kind != 2:
            continue
        info = (ctypes.c_uint32 * 8)()
        info[0] = 32
        cb = ctypes.c_uint(32)
        if u.GetRawInputDeviceInfoW(d.h, 0x2000000B, info, ctypes.byref(cb)) in (0xFFFFFFFF, 0):
            continue
        page, usage = info[5] & 0xFFFF, info[5] >> 16
        if page == 1 and usage in (4, 5, 8):
            found.add((info[2], info[3], d.h or 0))
    return frozenset(found)


def _restart_for_pad():
    if shiny4.active():
        return False
    engine_key, rom = CURRENT_ENGINE_KEY, CURRENT_ROM_PATH
    proc = CURRENT_EMULATOR_PROC
    state = state1_path(engine_key, rom)
    if not state or proc is None or proc.poll() is not None:
        return False
    keep = state + ".avant_manette"
    had_old = os.path.isfile(state)
    try:
        before = os.path.getmtime(state) if had_old else None
        if had_old:
            shutil.copy2(state, keep)
    except OSError:
        return False
    _speed_log("manette branchée : sauvegarde rapide puis relance")
    if not send_save_state_hotkey(load=False):
        return False
    end = time.time() + 8
    while time.time() < end:
        try:
            if os.path.isfile(state) and os.path.getmtime(state) != before and os.path.getsize(state) > 0:
                break
        except OSError:
            pass
        time.sleep(0.2)
    else:
        _speed_log("manette : sauvegarde rapide introuvable, pas de relance")
        return False
    time.sleep(0.8)
    if CURRENT_EMULATOR_PROC is not proc:
        return False
    ok, err = launch_emulator(engine_key, rom, load_state=True)
    if not ok:
        _speed_log(f"manette : relance impossible ({err})")
        return False
    if STATE:
        STATE.request_redetect()
    new_proc = CURRENT_EMULATOR_PROC
    end = time.time() + 40
    while time.time() < end and new_proc is not None and new_proc.poll() is None:
        if CURRENT_CANVAS_HWND or LINUX_EMU_WID:
            break
        time.sleep(0.3)
    time.sleep(15)
    try:
        if had_old:
            os.replace(keep, state)
        _speed_log("manette : relance terminée, ancienne sauvegarde rapide remise")
    except OSError:
        pass
    return True


def _pad_hotplug_loop():
    api = _pad_api() if IS_WIN else {}
    prev = connected_pads(api)
    while True:
        time.sleep(1.0)
        try:
            now = connected_pads(api)
        except Exception:
            _log_ignored()
            continue
        added = now - prev
        prev = now
        if not added or PAD_STATE["restarting"]:
            continue
        proc = CURRENT_EMULATOR_PROC
        if CURRENT_ENGINE_KEY not in PAD_RESTART_ENGINES or proc is None or proc.poll() is not None:
            continue
        if time.time() - PAD_STATE["last"] < 20:
            continue
        time.sleep(1.5)
        PAD_STATE["restarting"] = True
        try:
            _restart_for_pad()
        except Exception as e:
            _speed_log(f"manette : erreur {e}")
        finally:
            PAD_STATE["last"] = time.time()
            PAD_STATE["restarting"] = False
        try:
            prev = connected_pads(api)
        except Exception:
            _log_ignored()


def _speed_watchdog_loop():
    if not IS_WIN:
        return
    u = ctypes.windll.user32
    u.SendMessageTimeoutW.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_size_t, ctypes.c_ssize_t,
                                      ctypes.c_uint, ctypes.c_uint, ctypes.POINTER(ctypes.c_size_t)]
    u.SendMessageTimeoutW.restype = ctypes.c_ssize_t
    res = ctypes.c_size_t()
    misses = {"émulateur": 0, "fenêtre PKLab": 0}
    while True:
        time.sleep(0.5)
        h = CURRENT_CANVAS_HWND
        if CURRENT_SPEED == 1 or not h:
            misses = dict.fromkeys(misses, 0)
            continue
        for name, w in (("émulateur", h), ("fenêtre PKLab", OWN_HWND)):
            if not w:
                continue
            try:
                ok = u.SendMessageTimeoutW(w, 0, 0, 0, 0x0002, 400, ctypes.byref(res))
            except Exception:
                _log_ignored()
                ok = 1
            if ok:
                misses[name] = 0
                continue
            misses[name] += 1
            _speed_log(f"{name} ne répond pas ({misses[name]}/3) à x{CURRENT_SPEED}")
        bad = [n for n, m in misses.items() if m >= 3]
        if bad:
            misses = dict.fromkeys(misses, 0)
            try:
                if set_emulator_speed(1):
                    SPEED_AUTO_RESET["pending"] = True
                    _speed_log("remise à x1 : " + ", ".join(bad) + " ne répondait plus")
            except Exception:
                _log_ignored()


_FPS_TITLE = (re.compile(r"\((\d+(?:[.,]\d+)?)\s*(?:ips|fps)\)", re.I), re.compile(r"\[(\d+)/\d+\]"))


def emulator_fps():
    if shiny4.active():
        hs = shiny4.S["hwnds"]
        if not hs:
            return None
        try:
            buf = ctypes.create_unicode_buffer(256)
            _user32().GetWindowTextW(hs[0], buf, 256)
            m = _FPS_TITLE[1].search(buf.value) or _FPS_TITLE[0].search(buf.value)
            return round(float(m.group(1).replace(",", "."))) if m else None
        except Exception:
            _log_ignored()
            return None
    if not _speed_available():
        return None
    if not IS_WIN:
        title = osdep.x11_title(LINUX_EMU_WID) if LINUX_EMU_WID else ""
    else:
        try:
            buf = ctypes.create_unicode_buffer(256)
            _user32().GetWindowTextW(CURRENT_CANVAS_HWND, buf, 256)
            title = buf.value
        except Exception:
            _log_ignored()
            return None
    for rx in _FPS_TITLE:
        m = rx.search(title)
        if m:
            return round(float(m.group(1).replace(",", ".")))
    return None


def keep_emulator_speed():
    if shiny4.active():
        if CURRENT_SPEED != 1:
            with _SPEED_LOCK:
                for t in list(X4_SPEED.values()):
                    try:
                        _write_speed(t, CURRENT_SPEED)
                    except _SpeedTargetLost:
                        X4_SPEED.pop(t["pid"], None)
                    except Exception:
                        _log_ignored()
        return
    if CURRENT_SPEED == 1 or not _speed_available():
        return
    with _SPEED_LOCK:
        t = _SPEED_TARGET
        if t["addr"] and t["pid"] == CURRENT_EMULATOR_PROC.pid:
            try:
                _write_speed(t, CURRENT_SPEED)
            except _SpeedTargetLost as e:
                _speed_log(f"cible modifiée ({e}), vitesse non réappliquée")
                _forget_speed_target()
            except Exception:
                _log_ignored()


def _forget_speed_target():
    pm = _SPEED_TARGET["pm"]
    _SPEED_TARGET.update(pid=None, addr=None, fmt=None, base=None, pm=None)
    if pm:
        try:
            pm.close_process()
        except Exception:
            _log_ignored()


def _reset_speed_state():
    global CURRENT_SPEED
    with _SPEED_LOCK:
        CURRENT_SPEED = 1
        _forget_speed_target()


CURRENT_EMULATOR_PROC = None
CURRENT_ENGINE_KEY = None
CURRENT_ROM_PATH = None


def _emulator_audio_session():
    if CURRENT_EMULATOR_PROC is None or CURRENT_EMULATOR_PROC.poll() is not None:
        return None
    if not IS_WIN:
        return osdep.PulseVolume.find(osdep.descendants(CURRENT_EMULATOR_PROC.pid))
    if not _PYCAW_AVAILABLE:
        return None
    pid = CURRENT_EMULATOR_PROC.pid
    try:
        for session in AudioUtilities.GetAllSessions():
            if session.ProcessId == pid:
                return session.SimpleAudioVolume
    except Exception:
        _log_ignored()
    return None


EMULATOR_PID_FILE = os.path.join(BASE_DIR, ".emulator_pid")


def _write_emulator_pid_file(pid, exe_path):
    try:
        start = osdep.process_start(pid)
        with open(EMULATOR_PID_FILE, "w") as f:
            f.write(f"{pid}:{os.path.basename(exe_path)}" + ("" if start is None else f":{start}"))
    except Exception:
        _log_ignored()


def _read_emulator_pid_file():
    with open(EMULATOR_PID_FILE, "r") as f:
        parts = f.read().strip().split(":")
    if len(parts) not in (2, 3):
        raise ValueError("pid file")
    return int(parts[0]), parts[1], int(parts[2]) if len(parts) == 3 else None


def _own_melon_pid():
    proc = CURRENT_EMULATOR_PROC
    if proc is not None and CURRENT_ENGINE_KEY == "melonds" and proc.poll() is None:
        return proc.pid
    try:
        pid, exe_name, _ = _read_emulator_pid_file()
        if exe_name.lower() == "melonds.exe":
            return pid
    except Exception:
        _log_ignored()
    return None


def _same_melon(mem):
    if not IS_WIN:
        return True
    own = _own_melon_pid()
    if TEST_ROMS_DIR:
        return own is not None and own == mem.pid
    if own is None or own == mem.pid:
        return True
    try:
        return own not in mem.candidates()
    except Exception:
        _log_ignored()
        return True


def _clear_emulator_pid_file():
    try:
        os.remove(EMULATOR_PID_FILE)
    except Exception:
        _log_ignored()


def _kill_stale_emulator():
    try:
        pid, exe_name, start = _read_emulator_pid_file()
    except Exception:
        _log_ignored()
        return
    _clear_emulator_pid_file()
    if start is not None and osdep.process_start(pid) != start:
        return
    try:
        osdep.kill_pid(pid, exe_name)
    except Exception:
        _log_ignored()


def stop_emulator():
    with _SAVE_LAUNCH_LOCK:
        _stop_emulator()


def _stop_emulator(*, keep_coop_hunt=False):
    global CURRENT_EMULATOR_PROC, CURRENT_CANVAS_HWND, CURRENT_EMBEDDED_HMENU, _LAST_RESIZE_PARAMS, LINUX_EMU_WID
    if not keep_coop_hunt and _COOP_HUNT is not None:
        _finish_coop_hunt(_COOP_HUNT)
    if _SOCIAL_GAME_LAYOUT is not None or _MELONDS_INPUT_LOCKS or _AZAHAR_INPUT_LOCKS:
        set_social_game_layout(None)
    if shiny4.active():
        shiny4.stop()
    _x4_speed_forget()
    kept_x4 = shiny4.forget_kept()
    if kept_x4:
        _shiny4_sync_once(kept_x4)
    try:
        TRACKER.save(force=True)
    except Exception:
        _log_ignored()
    _reset_speed_state()
    proc = CURRENT_EMULATOR_PROC
    CURRENT_EMULATOR_PROC = None
    CURRENT_CANVAS_HWND = None
    LINUX_EMU_WID = None
    CURRENT_EMBEDDED_HMENU = None
    _LAST_RESIZE_PARAMS = None
    _clear_emulator_pid_file()
    if proc is None:
        return
    try:
        if proc.poll() is None or not IS_WIN:
            osdep.stop_tree(proc)
    except Exception:
        _log_ignored()
    if kept_x4:
        _shiny4_sync_once(kept_x4)


SHINY4_READERS = {}
SHINY4_RETRY = {}


def _shiny4_geom():
    user32 = _user32()
    width, height = _client_size(user32, OWN_HWND)
    left, available_width = _embed_width(width)
    return (left, TOPBAR_HEIGHT_PX, max(available_width, 100), max(height - TOPBAR_HEIGHT_PX, 100))


def _shiny4_mon(m):
    sp = m.get("species")
    pid = m.get("pid")
    if pid is None and m.get("ivs"):
        iv = m["ivs"]
        pid = (sp or 0) << 16 | iv["atk"] << 12 | iv["def"] << 8 | iv["spe"] << 4 | iv["spa"]
    return {"species": sp, "name": TRACKER._name(sp) if sp else "", "level": m.get("level"), "shiny": bool(m.get("shiny")),
            "pid": pid}


def _shiny4_forget(pid=None):
    for key in [pid] if pid is not None else list(SHINY4_READERS):
        r = SHINY4_READERS.pop(key, None)
        if r is not None:
            r.mem.close()


def _shiny4_read_azahar(pid):
    port = next((n for p, n in zip(shiny4.S["procs"], shiny4.S["ports"]) if p.pid == pid), None)
    found = shiny4_azahar.read(pid, port) if port else None
    if found is None:
        return None
    party, foes, ready = found
    return {"party": [_shiny4_mon(m) for m in party], "foes": [_shiny4_mon(m) for m in foes], "ready": ready}


def _shiny4_read_mgba(pid):
    folder = next((d for p, d in zip(shiny4.S["procs"], shiny4.S["dirs"]) if p.pid == pid), None)
    raw = _shiny4_raw(folder) if folder else None
    if raw is None:
        return {"party": [], "foes": [], "ready": False}
    fix = finalize_gen2_mon if raw.get("gen") == 2 else gen3_engine.finalize_gen3_mon
    party = [_shiny4_mon(fix(m)) for m in raw.get("player") or []]
    return {"party": party, "foes": [_shiny4_mon(fix(m)) for m in raw.get("enemy") or []], "ready": bool(party)}


def _shiny4_raw(folder):
    path = os.path.join(folder, os.path.basename(GEN3_RAW_PATH))
    for _ in range(3):
        try:
            if time.time() - os.stat(path).st_mtime > GEN3_RAW_FRESH_SECONDS:
                return None
            with open(path, encoding="utf-8") as f:
                return json.load(f)
        except ValueError:
            time.sleep(0.01)
        except OSError:
            return None
    return None


def _shiny4_mgba_ready(dirs):
    return all(_shiny4_raw(d) for d in dirs)


def _shiny4_mgba_ask(dirs, commands, alive, timeout=6.0):
    request, answer = os.path.basename(GEN3_CHEAT_REQUEST_PATH), os.path.basename(GEN3_CHEAT_RESULT_PATH)
    for d, command in zip(dirs, commands):
        try:
            os.remove(os.path.join(d, answer))
        except OSError:
            pass
        _atomic_write_text(os.path.join(d, request), command)
    got = {}
    end = time.time() + timeout
    while len(got) < len(dirs) and time.time() < end and alive():
        for d in dirs:
            if d not in got:
                try:
                    with open(os.path.join(d, answer), encoding="utf-8") as f:
                        got[d] = f.read().strip()
                    os.remove(os.path.join(d, answer))
                except OSError:
                    pass
        time.sleep(0.02)
    return [got.get(d, "") for d in dirs]


def _shiny4_mgba_load(dirs, alive):
    for mode in ("loadseed", "reseed"):
        seeds = random.SystemRandom().sample(range(1, 0xFFFFFFFF), len(dirs))
        with BRIDGE_LOCK:
            got = _shiny4_mgba_ask(dirs, [f"{mode}:{s:x}" for s in seeds], alive)
        bad = [i + 1 for i, r in enumerate(got) if not r.startswith("ok:")]
        if bad and alive() and STATE:
            STATE.log(f"[Shiny x4] {mode} sans effet dans les fenêtres {bad} : {got}")
        if not alive():
            return
        time.sleep(0.4)


def _shiny4_read(pid):
    r = SHINY4_READERS.get(pid)
    if r is None:
        now = time.time()
        if now < SHINY4_RETRY.get(pid, 0):
            return {"party": [], "foes": [], "ready": False}
        SHINY4_RETRY[pid] = now + 1.0
        mem = NdsMemory("melonDS.exe", pid)
        try:
            mem.attach()
            if mem.pid != pid:
                mem.close()
                return None
            found = NdsReader.find_main_ram(mem)
            r = NdsReader.locate(mem, found) if found else None
        except Exception:
            mem.close()
            raise
        if r is None:
            mem.close()
            return {"party": [], "foes": [], "ready": False}
        SHINY4_READERS[pid] = r
    snap = r.snapshot()
    if not snap:
        _shiny4_forget(pid)
        return {"party": [], "foes": [], "ready": False}
    return {"party": [_shiny4_mon(m) for m in snap[1] or []], "foes": [_shiny4_mon(m) for m in (snap[2] or [])],
            "ready": True}


def _shiny4_flash():
    try:
        user32 = ctypes.WinDLL("user32")
        user32.GetForegroundWindow.restype = ctypes.c_void_p

        class FLASHWINFO(ctypes.Structure):
            _fields_ = [("cbSize", ctypes.c_uint), ("hwnd", ctypes.c_void_p), ("dwFlags", ctypes.c_uint),
                        ("uCount", ctypes.c_uint), ("dwTimeout", ctypes.c_uint)]
        if OWN_HWND and user32.GetForegroundWindow() != OWN_HWND:
            info = FLASHWINFO(ctypes.sizeof(FLASHWINFO), OWN_HWND, 3 | 12, 0, 0)
            user32.FlashWindowEx(ctypes.byref(info))
    except Exception:
        _log_ignored()


SHINY4_TIMING = {"last": 0.0, "max": 0.0, "n": 0}


def _shiny4_sessions():
    if not _PYCAW_AVAILABLE:
        return []
    try:
        return list(AudioUtilities.GetAllSessions())
    except Exception:
        _log_ignored()
        return []


VOLUME_PREF = {"volume": None, "muted": None}


def _apply_volume_pref(vol, muted=None):
    v = VOLUME_PREF["volume"]
    m = VOLUME_PREF["muted"] if muted is None else muted
    if v is not None and abs(vol.GetMasterVolume() - v / 100.0) > 0.005:
        vol.SetMasterVolume(v / 100.0, None)
    if m is not None and bool(vol.GetMute()) != bool(m):
        vol.SetMute(bool(m), None)


def _shiny4_audio(only_pid):
    pids, done = {p.pid for p in shiny4.S["procs"]}, set()
    for sess in _shiny4_sessions():
        try:
            if sess.ProcessId in pids:
                _apply_volume_pref(sess.SimpleAudioVolume, True if sess.ProcessId != only_pid else None)
                done.add(sess.ProcessId)
        except Exception:
            _log_ignored()
    return done


def _shiny4_audio_session():
    if not shiny4.active() or not shiny4.S["procs"]:
        return None
    pid = shiny4.S["procs"][0].pid
    for sess in _shiny4_sessions():
        try:
            if sess.ProcessId == pid:
                return sess.SimpleAudioVolume
        except Exception:
            _log_ignored()
    return None


def _shiny4_unmute(pid):
    for sess in _shiny4_sessions():
        try:
            if sess.ProcessId == pid:
                _apply_volume_pref(sess.SimpleAudioVolume, bool(VOLUME_PREF["muted"]))
        except Exception:
            _log_ignored()


def _shiny4_mtime(path):
    try:
        return os.path.getmtime(path)
    except OSError:
        return None


_SHINY4_SYNC_LOCK = threading.Lock()


def _shiny4_sync_once(k):
    with _SHINY4_SYNC_LOCK:
        _shiny4_sync_pairs(k)


def _shiny4_kept_state(k, load, settle):
    src = k["pairs"][1][0]
    before = _shiny4_mtime(src)
    if load:
        return before is not None and _send_emulator_state_hotkey(True, settle)
    if not _send_emulator_state_hotkey(False, settle) or not _wait_new_file(src, before):
        return False
    _shiny4_sync_once(k)
    return k["seen"].get(src) == _shiny4_mtime(src)


def _shiny4_sync_pairs(k):
    for src, dst in k.get("pairs", []):
        m = _shiny4_mtime(src)
        if m is None or m == k["seen"].get(src):
            continue
        try:
            if not os.path.getsize(src):
                continue
            os.makedirs(os.path.dirname(dst), exist_ok=True)
            if os.path.isfile(dst) and dst not in k["backed"]:
                shutil.copy2(dst, dst + ".avant_shiny4_garde")
                k["backed"].add(dst)
            shutil.copyfile(src, dst + ".part")
            with open(dst + ".part", "rb+") as part:
                os.fsync(part.fileno())
            if _shiny4_mtime(src) != m:
                os.remove(dst + ".part")
                continue
            os.replace(dst + ".part", dst)
            if dst.endswith(".ml1"):
                melonds_states.seal(dst)
            k["seen"][src] = m
        except (OSError, ValueError):
            pass


def _shiny4_sync_loop(k):
    while shiny4.kept() is k:
        _shiny4_sync_once(k)
        time.sleep(1.0)


def _melon_window(folder):
    try:
        with open(os.path.join(folder, "melonDS.toml"), "rb") as file:
            return dict(tomllib.load(file)["Instance0"]["Window0"])
    except (OSError, ValueError, KeyError, TypeError):
        return {}


def _shiny4_restore_layout(k):
    global _LAST_RESIZE_PARAMS
    want = _melon_window(os.path.join(BASE_DIR, "melonds")).get("ScreenLayout", 0)
    if type(want) is not int or not 0 <= want < len(shiny4.LAYOUTS):
        want = 0
    settings = _melon_window(k["dir"])
    if settings.get("ScreenLayout") == want:
        return
    user32 = _user32()
    hwnd, name = k["hwnd"], shiny4.LAYOUTS[want]
    while shiny4.kept() is k and k["proc"].poll() is None and user32.IsWindow(hwnd):
        if not user32.IsWindowVisible(hwnd) or not user32.IsWindowEnabled(hwnd):
            time.sleep(0.3)
            continue
        try:
            import melon_layout
            error = melon_layout.set_layout(hwnd, name)
        except Exception as e:
            error = repr(e)
        if error:
            if not user32.IsWindowVisible(hwnd) or not user32.IsWindowEnabled(hwnd):
                continue
            if STATE:
                STATE.log(f"[Shiny x4] disposition {name} impossible : {error}")
            return
        break
    else:
        return
    k["ratio"] = _ds_ratio({**settings, "ScreenLayout": want})
    with _EMBED_LAYOUT_LOCK:
        if CURRENT_CANVAS_HWND == hwnd:
            _LAST_RESIZE_PARAMS = None
            _resize_embedded_canvas()


def _shiny4_promote(i, *, generation=None):
    with _SAVE_LAUNCH_LOCK:
        if generation is not None and shiny4.S["gen"] != generation:
            return False
        return _shiny4_promote_locked(i)


def _same_file_content(a, b):
    try:
        return filecmp.cmp(a, b, shallow=False)
    except OSError:
        return False


def _shiny4_promote_locked(i):
    global CURRENT_EMULATOR_PROC, CURRENT_CANVAS_HWND, _LAST_RESIZE_PARAMS, CURRENT_SPEED
    k = shiny4.promote(i)
    if not k:
        return False
    with _SPEED_LOCK:
        t = X4_SPEED.pop(k["proc"].pid, None)
        _x4_speed_forget()
        _forget_speed_target()
        keep = False
        if t:
            try:
                _write_speed(t, CURRENT_SPEED)
                _SPEED_TARGET.update(t)
                keep = True
            except Exception:
                _log_ignored()
                try:
                    t["pm"].close_process()
                except Exception:
                    _log_ignored()
        slowed = CURRENT_SPEED != 1 and not keep
        if not keep:
            CURRENT_SPEED = 1
    if slowed:
        SPEED_AUTO_RESET["pending"] = True
    rom, melonds = k["rom"], CURRENT_ENGINE_KEY == "melonds"
    if CURRENT_ENGINE_KEY == "azahar":
        saves = shiny4_azahar.save_pairs(k["dir"], AZAHAR_DIR, _ctr_title_id(rom))
        k["pairs"] = [saves[0], (os.path.join(k["dir"], "user", "states", k["stem"] + ".cst"), state1_path("azahar", rom)), *saves[1:]]
        k["seen"] = {src: _shiny4_mtime(src) for src, dst in k["pairs"] if _same_file_content(src, dst)}
    else:
        k["pairs"] = [(os.path.join(k["dir"], k["stem"] + ".sav"), os.path.splitext(rom)[0] + ".sav"),
                      (os.path.join(k["dir"], k["stem"] + (".ml1" if melonds else ".ss1")), state1_path(CURRENT_ENGINE_KEY, rom))]
        k["seen"] = {src: _shiny4_mtime(src) for src, _ in k["pairs"]}
    k["backed"] = set()
    if _COOP_HUNT is not None:
        k["seen"].pop(k["pairs"][0][0], None)
        _shiny4_sync_once(k)
    CURRENT_EMULATOR_PROC = k["proc"]
    CURRENT_CANVAS_HWND = k["hwnd"]
    if not melonds:
        shiny4.unclip(k["hwnd"])
    if CURRENT_ENGINE_KEY == "azahar" and shiny4.S.get("swap"):
        shiny4_azahar.player_layout(k["hwnd"])
    _write_emulator_pid_file(k["proc"].pid, EMULATOR_BUNDLES[CURRENT_ENGINE_KEY]["exe_name"])
    _shiny4_unmute(k["proc"].pid)
    _LAST_RESIZE_PARAMS = None
    resize_embedded_canvas()
    if OWN_HWND:
        _user32().RedrawWindow(ctypes.c_void_p(OWN_HWND), None, None, 0x0185)
    if OWN_HWND and EMBED_DESIRED_VISIBLE and _user32().GetForegroundWindow() == OWN_HWND:
        try:
            _focus_embedded(_user32())
        except Exception:
            _log_ignored()
    if melonds:
        threading.Thread(target=_shiny4_restore_layout, args=(k,), daemon=True).start()
    _set_emulator_priority(False)
    _shiny4_forget()
    threading.Thread(target=_shiny4_sync_loop, args=(k,), daemon=True).start()
    if STATE:
        STATE.log(f"[Shiny x4] shiny dans la fenêtre {i + 1} : les 3 autres sont fermées")
        STATE.request_redetect()
    _shiny4_flash()
    if _COOP_HUNT is not None:
        _finish_coop_hunt(_COOP_HUNT, k["proc"])
    return True


SHINY4_RNG = {}
SHINY4_RNG_FILE = os.path.join(BASE_DIR, "shiny4_hasard.json")
SHINY4_RNG_HUNT = {"gen": None}
_RNG64 = (0x5D588B656C078965, 0x269EC3)
_RNG32 = (0x41C64E6D, 0x6073)


def _shiny4_game(mem, base, key):
    try:
        code = mem.pm.read_bytes(base + (nds_reader.TITLE_NDS + 0x0C - nds_reader.NDS_RAM), 4).decode("ascii", "replace")
    except Exception:
        _log_ignored()
        code = "????"
    return f"{key}|{code}", 8 if key in ("POKEMON B", "POKEMON W", "POKEMON B2", "POKEMON W2") else 4


def _shiny4_rng_hits(a, b, size, maxn=3000):
    import numpy as np
    a32 = np.frombuffer(a, dtype=np.uint32)
    b32 = np.frombuffer(b, dtype=np.uint32)
    if size == 8:
        x = a32[:-1].astype(np.uint64) | (a32[1:].astype(np.uint64) << np.uint64(32))
        y = b32[:-1].astype(np.uint64) | (b32[1:].astype(np.uint64) << np.uint64(32))
        idx = np.nonzero((x != y) & (x >> np.uint64(40) != 0) & (y >> np.uint64(40) != 0))[0]
        m, c, k = np.uint64(_RNG64[0]), np.uint64(_RNG64[1]), None
    else:
        x, y = a32.astype(np.uint64), b32.astype(np.uint64)
        idx = np.nonzero(x != y)[0]
        m, c, k = np.uint64(_RNG32[0]), np.uint64(_RNG32[1]), np.uint64(0xFFFFFFFF)
    if len(idx) == 0 or len(idx) > 400000:
        return []
    v, want = x[idx], y[idx]
    found = set()
    with np.errstate(over="ignore"):
        for _ in range(maxn):
            v = v * m + c
            if k is not None:
                v &= k
            for h in np.nonzero(v == want)[0]:
                found.add(int(idx[h]) * 4)
    return sorted(found)


def _shiny4_rng_load():
    try:
        with open(SHINY4_RNG_FILE, "r", encoding="utf-8") as f:
            return json.load(f)
    except Exception:
        _log_ignored()
        return {}


def _shiny4_rng_save(game, off):
    d = _shiny4_rng_load()
    d[game] = off
    try:
        with open(SHINY4_RNG_FILE, "w", encoding="utf-8") as f:
            json.dump(d, f)
    except OSError:
        pass


def _shiny4_mems():
    out = []
    for i, p in enumerate(list(shiny4.S["procs"])):
        if p.poll() is not None:
            continue
        try:
            mem = NdsMemory("melonDS.exe", p.pid)
            mem.attach()
            if mem.pid != p.pid:
                continue
            found = NdsReader.find_main_ram(mem)
            if found:
                out.append((i, mem, found[0], found[1]))
        except Exception:
            _log_ignored()
            continue
    return out


def _shiny4_write_seeds(mems, off, size):
    done = []
    for i, mem, base, _key in mems:
        seed = struct.unpack("<Q", os.urandom(8))[0] | (1 << 63)
        try:
            if size == 8:
                mem.pm.write_bytes(base + off, struct.pack("<Q", seed), 8)
            else:
                mem.pm.write_bytes(base + off, struct.pack("<I", seed & 0xFFFFFFFF), 4)
            done.append(i + 1)
        except Exception:
            _log_ignored()
            continue
    if STATE and done:
        STATE.log("[Shiny x4] hasard différent dans les fenêtres " + ", ".join(map(str, done)))


def _shiny4_lcg_step(v, size, n=3000):
    m, c = _RNG64 if size == 8 else _RNG32
    mask = (1 << (8 * size)) - 1
    out = set()
    for _ in range(n):
        v = (v * m + c) & mask
        out.add(v)
    return out


def _shiny4_hunt(gen, game, size):
    try:
        _shiny4_hunt_scan(gen, game, size)
    except Exception as e:
        if STATE:
            STATE.log(f"[Shiny x4] erreur dans la recherche du hasard : {e!r}")
    finally:
        if SHINY4_RNG_HUNT["gen"] == gen:
            SHINY4_RNG_HUNT["gen"] = None


def _shiny4_hunt_scan(gen, game, size):
    fmt = "<Q" if size == 8 else "<I"
    hint = _shiny4_rng_load().get(game)
    end = time.time() + 900
    prev = None
    while shiny4.active() and shiny4.S["gen"] == gen and time.time() < end and game not in SHINY4_RNG:
        mems = _shiny4_mems()
        if not mems:
            time.sleep(1.0)
            continue
        _i, mem, base, _k = mems[0]
        try:
            cur = mem.pm.read_bytes(base, 0x400000)
        except Exception:
            _log_ignored()
            time.sleep(1.0)
            continue
        off = None
        if prev is not None:
            if isinstance(hint, int) and 0 <= hint < 0x400000 - size:
                v1 = struct.unpack_from(fmt, prev, hint)[0]
                v2 = struct.unpack_from(fmt, cur, hint)[0]
                if v1 != v2 and v2 in _shiny4_lcg_step(v1, size):
                    off = hint
            if off is None:
                try:
                    hits = _shiny4_rng_hits(prev, cur, size)
                except Exception:
                    _log_ignored()
                    hits = []
                if len(hits) == 1:
                    off = hits[0]
        if off is not None:
            SHINY4_RNG[game] = (off, size)
            _shiny4_rng_save(game, off)
            if STATE:
                STATE.log(f"[Shiny x4] hasard {game} trouvé à 0x{0x02000000 + off:X}")
            _shiny4_write_seeds(_shiny4_mems(), off, size)
            break
        prev = cur
        time.sleep(1.0)


def _shiny4_reseed():
    mems = _shiny4_mems()
    if not mems:
        return
    game, size = _shiny4_game(mems[0][1], mems[0][2], mems[0][3])
    known = SHINY4_RNG.get(game)
    if known:
        _shiny4_write_seeds(mems, known[0], known[1])
        return
    gen = shiny4.S["gen"]
    if SHINY4_RNG_HUNT["gen"] != gen:
        SHINY4_RNG_HUNT["gen"] = gen
        threading.Thread(target=_shiny4_hunt, args=(gen, game, size), daemon=True).start()


shiny4.AFTER_LOAD = _shiny4_reseed


def _shiny4_first_window():
    global CURRENT_EMULATOR_PROC
    if not _SAVE_LAUNCH_LOCK.acquire(blocking=False):
        return
    try:
        if shiny4.active() and shiny4.S["procs"]:
            CURRENT_EMULATOR_PROC = shiny4.S["procs"][0]
    finally:
        _SAVE_LAUNCH_LOCK.release()


def _shiny4_loop(gen):
    last_audio, muted = 0.0, set()
    while shiny4.active() and shiny4.S["gen"] == gen:
        try:
            _shiny4_first_window()
            t0 = time.time()
            shiny4.update_slots({"mgba": _shiny4_read_mgba, "azahar": _shiny4_read_azahar}.get(shiny4.S.get("engine"), _shiny4_read))
            dt = time.time() - t0
            SHINY4_TIMING.update(last=dt, max=max(SHINY4_TIMING["max"], dt), n=SHINY4_TIMING["n"] + 1)
            found = shiny4.S["found"]
            if found is not None and shiny4.S["gen"] == gen:
                _shiny4_promote(found, generation=gen)
                break
            procs = list(shiny4.S["procs"])
            if procs and time.time() - last_audio > (5.0 if muted == {p.pid for p in procs} else 1.0):
                last_audio = time.time()
                muted = _shiny4_audio(procs[0].pid)
        except Exception as e:
            if STATE:
                STATE.log(f"[Shiny x4] erreur dans la surveillance : {e!r}")
        time.sleep(0.25)
    _shiny4_forget()
    shiny4_azahar.forget()


def _wait_new_file(path, before, timeout=8.0):
    end = time.time() + timeout
    while time.time() < end:
        try:
            if os.path.isfile(path) and os.path.getmtime(path) != before and os.path.getsize(path) > 0:
                time.sleep(0.6)
                return True
        except OSError:
            pass
        time.sleep(0.2)
    return False


def shiny4_start():
    with _SAVE_LAUNCH_LOCK:
        return _shiny4_start()


def _shiny4_supported(engine_key, rom):
    if not rom:
        return False
    if engine_key == "mgba":
        hit = rom_finder.identify(rom)
        return bool(hit) and hit[1] in SHINY4_MGBA_GAMES
    if engine_key == "azahar":
        hit = rom_finder.identify(rom)
        return (bool(hit) and hit[1] in shiny4_azahar.RNG
                and shiny4_azahar.known(os.path.join(AZAHAR_DIR, EMULATOR_BUNDLES["azahar"]["exe_name"]), _AZAHAR_2126_2_SHA256)
                and not shiny4_azahar.custom_storage(AZAHAR_DIR))
    return engine_key == "melonds"


SHINY4_MGBA_GAMES = {"EMERALD", "FIRERED", "LEAFGREEN", "RUBY", "SAPPHIRE", "GOLD", "SILVER", "CRYSTAL"}


def _shiny4_save_state():
    if CURRENT_ENGINE_KEY == "mgba" and not shiny4.kept():
        return _mgba_bridge_request("savestate1")[0]
    return send_save_state_hotkey(load=False)


def _process_ram(proc):
    from ctypes import wintypes

    class Counters(ctypes.Structure):
        _fields_ = [("cb", wintypes.DWORD), ("faults", wintypes.DWORD)] + [(n, ctypes.c_size_t) for n in (
            "peak", "working", "a", "b", "c", "d", "pagefile", "peak_pagefile")]

    counters = Counters(cb=ctypes.sizeof(Counters))
    try:
        ok = ctypes.WinDLL("psapi").GetProcessMemoryInfo(ctypes.c_void_p(int(proc._handle)), ctypes.byref(counters), counters.cb)
        return counters.working if ok else 0
    except (AttributeError, OSError):
        return 0


def _shiny4_start():
    global CURRENT_EMULATOR_PROC, CURRENT_ENGINE_KEY, CURRENT_ROM_PATH, _COOP_HUNT
    if not IS_WIN:
        return {"ok": False, "error": "Mode shiny ×4 : Windows seulement pour l'instant"}
    if shiny4.active():
        return {"ok": True}
    rom, proc = CURRENT_ROM_PATH, CURRENT_EMULATOR_PROC
    engine_key = CURRENT_ENGINE_KEY
    if not _shiny4_supported(engine_key, rom) or proc is None or proc.poll() is not None:
        return {"ok": False, "error": "Lance d'abord un jeu compatible dans PKLab"}
    if engine_key == "mgba" and os.path.exists(os.path.join(BASE_DIR, "mgba_coop_partners.txt")):
        return {"ok": False, "error": "Termine la partie coop avant de lancer le ×4"}
    if engine_key == "azahar":
        exe = os.path.join(AZAHAR_DIR, EMULATOR_BUNDLES["azahar"]["exe_name"])
        state = state1_path("azahar", rom)
        short = shiny4_azahar.shortage(BASE_DIR, AZAHAR_DIR, _ctr_title_id(rom),
                                       os.path.getsize(state) if os.path.isfile(state) else 32 << 20, _process_ram(proc))
        if short:
            return {"ok": False, "error": short}
    else:
        exe = _ensure_bundled_extracted(engine_key)
    if not exe:
        return {"ok": False, "error": "Émulateur introuvable"}
    own = OWN_HWND or _find_window_containing(os.getpid(), "PKLab", timeout=5.0)
    if not own:
        return {"ok": False, "error": "Fenêtre PKLab introuvable"}
    if _COOP_HUNT is not None:
        return {"ok": False, "error": "La reprise de la coop est en cours"}
    hunt = None
    if _WHITE2_COOP_PROCESS is not None and _WHITE2_COOP_PROCESS[0] is proc:
        if _TRADE_FILES.pending(Path(rom).with_suffix(".sav")):
            return {"ok": False, "error": "Sauvegarde en jeu pour terminer l’échange avant de lancer le ×4"}
        if _COOP_TRADE_LIVE is None or _COOP_TRADE_LIVE[0] is not proc:
            return {"ok": False, "error": "La coop est encore en cours de connexion"}
        hunt = _COOP_HUNT = _CoopHunt(proc, rom, _WHITE2_COOP_PROCESS[1])
        if not hunt.ready.wait(10.0) or hunt.error:
            _finish_coop_hunt(hunt, proc)
            return {"ok": False, "error": hunt.error or "Impossible de préparer la coop pour le ×4"}
    try:
        st = state1_path(engine_key, rom)
        before = os.path.getmtime(st) if os.path.isfile(st) else None
        if before is not None:
            try:
                shutil.copy2(st, st + ".avant_shiny4")
            except OSError:
                pass
        if not _shiny4_save_state() or not _wait_new_file(st, before):
            if hunt is not None:
                _finish_coop_hunt(hunt, proc)
            return {"ok": False, "error": "Sauvegarde rapide impossible : clique dans le jeu puis réessaie"}
        _stop_emulator(keep_coop_hunt=hunt is not None)
        folder = getattr(proc, "bw2_folder", None)
        launch_rom = rom
        if folder is not None:
            launch_rom = os.path.join(folder.name, os.path.basename(rom))
            source = Path(rom).with_suffix(".sav")
            copy = Path(launch_rom).with_suffix(".sav")
            if source.is_file():
                shutil.copyfile(source, copy)
            else:
                copy.unlink(missing_ok=True)
        if engine_key == "melonds" and not _ensure_melonds_keyboard_defaults(os.path.dirname(exe), jit=hunt is None or folder is not None):
            raise OSError("Impossible de préparer melonDS pour le ×4")
        extra = {}
        if engine_key == "mgba":
            script = MGBA_GEN2_SCRIPT_PATH if rom.lower().endswith(GBC_EXTS) else MGBA_SCRIPT_PATH
            extra = {"script": script, "loader": _shiny4_mgba_load, "ready": _shiny4_mgba_ready,
                     "spawned": lambda p, i: threading.Thread(target=_hide_window_by_title, args=(p.pid, "Script", 20.0), daemon=True).start()}
        if engine_key == "azahar":
            _prepare_azahar_config()
            tid, ports = _ctr_title_id(rom), shiny4_azahar.free_ports()
            extra = {"ports": ports, "window_ready": lambda i: shiny4_azahar.ready(ports[i:i + 1], tid),
                     "prepared": lambda: shiny4_azahar.prepare(BASE_DIR, exe, launch_rom, st, tid, _AZAHAR_2126_2_SHA256,
                                                               not _PYCAW_AVAILABLE,
                                                               _shiny4_geom()[3] / 2 / shiny4._dpi(own) - 34),
                     "spawned": lambda p, i: shiny4_azahar.set_port(p._handle, ports[i]),
                     "loader": lambda dirs, alive: shiny4_azahar.load(dirs, list(shiny4.S["hwnds"]), ports,
                                                                      [p.pid for p in shiny4.S["procs"]], alive,
                                                                      STATE.log if STATE else None)}
        load_rom_side_data(rom)
        SHINY4_TIMING.update(last=0.0, max=0.0, n=0)
        ok, err = shiny4.launch(launch_rom, own, _shiny4_geom, BASE_DIR, exe, st,
                               mute_others=not _PYCAW_AVAILABLE,
                               input_blocked=lambda: _SOCIAL_GAME_LAYOUT is not None, engine=engine_key, **extra)
        if not ok:
            recovered, recovery_error = _shiny4_restore(rom, hunt, engine_key)
            return {"ok": False, "error": err if recovered else f"{err} · {recovery_error}"}
        if folder is not None:
            shiny4.S["rom"] = rom
            for child in shiny4.S["procs"]:
                child.bw2_folder = folder
        CURRENT_ENGINE_KEY, CURRENT_ROM_PATH = engine_key, rom
        CURRENT_EMULATOR_PROC = shiny4.S["procs"][0]
        threading.Thread(target=_shiny4_loop, args=(shiny4.S["gen"],), daemon=True).start()
        if STATE:
            STATE.request_redetect()
        return {"ok": True}
    except (OSError, RuntimeError, ValueError) as error:
        if hunt is not None:
            if CURRENT_EMULATOR_PROC is proc and proc.poll() is None:
                _finish_coop_hunt(hunt, proc)
            else:
                shiny4.stop()
                _shiny4_restore(rom, hunt)
        return {"ok": False, "error": str(error)}


def shiny4_keep(i):
    with _SAVE_LAUNCH_LOCK:
        if not shiny4.active() or not 0 <= i < shiny4.N:
            return {"ok": False, "error": "Mode shiny ×4 inactif"}
        return {"ok": _shiny4_promote_locked(i)}


def _shiny4_speed_back(proc, speed):
    end = time.time() + 40
    while time.time() < end and CURRENT_EMULATOR_PROC is proc and proc.poll() is None:
        if CURRENT_SPEED != 1:
            return
        ready = CURRENT_ENGINE_KEY == "mgba" or STATE is None or STATE.last_player_entries
        if CURRENT_CANVAS_HWND and ready and set_emulator_speed(speed):
            return
        time.sleep(0.5)


def _shiny4_restore(rom, hunt, engine_key="melonds", speed=1):
    ok, err = _launch_emulator(engine_key, rom, load_state=True, hunt=hunt)
    if ok and speed != 1 and CURRENT_EMULATOR_PROC is not None:
        threading.Thread(target=_shiny4_speed_back, args=(CURRENT_EMULATOR_PROC, speed), daemon=True).start()
    if ok and hunt is not None and engine_key == "melonds" and CURRENT_EMULATOR_PROC is not None:
        threading.Thread(target=_shiny4_quit_load, args=(CURRENT_EMULATOR_PROC, hunt), daemon=True).start()
    elif hunt is not None:
        _finish_coop_hunt(hunt)
    if STATE:
        STATE.request_redetect()
    return ok, err


def shiny4_quit():
    with _SAVE_LAUNCH_LOCK:
        if not shiny4.active():
            return {"ok": True}
        rom, hunt, speed, engine_key = shiny4.S["rom"], _COOP_HUNT, CURRENT_SPEED, CURRENT_ENGINE_KEY
        _stop_emulator(keep_coop_hunt=hunt is not None)
        ok, err = _shiny4_restore(rom, hunt, engine_key, speed)
        return {"ok": ok, "error": err}


def _shiny4_quit_load(proc, hunt):
    restored = False
    try:
        end = time.time() + 25
        while time.time() < end and proc.poll() is None:
            h = CURRENT_CANVAS_HWND
            if CURRENT_EMULATOR_PROC is proc and h and shiny4._running(h):
                break
            time.sleep(0.2)
        else:
            return
        time.sleep(1.5)
        probe = None
        for _ in range(2):
            h = CURRENT_CANVAS_HWND
            if CURRENT_EMULATOR_PROC is not proc or proc.poll() is not None or not h:
                return
            state = _state1_for_resume("melonds", CURRENT_ROM_PATH)
            if not state:
                return
            if probe is None:
                try:
                    probe = _state_loaded_probe("melonds", state, CURRENT_ROM_PATH)
                    before = probe[0]() if probe else 0.0
                except Exception:
                    _log_ignored()
                    probe = None
            shiny4._fake_activate(h)
            time.sleep(0.05)
            shiny4._post_key([h], shiny4.VK_F1, False)
            time.sleep(0.08)
            shiny4._post_key([h], shiny4.VK_F1, True)
            time.sleep(2.0)
            if probe is None or probe[0]() >= max(probe[1], before + 0.05):
                break
        restored = CURRENT_EMULATOR_PROC is proc and proc.poll() is None
    finally:
        _finish_coop_hunt(hunt, proc if restored else None)


def shiny4_status():
    d = shiny4.status()
    d["timing"] = dict(SHINY4_TIMING)
    d["speed"] = CURRENT_SPEED
    d["online"] = _COOP_HUNT is not None
    proc = CURRENT_EMULATOR_PROC
    d["quickState"] = CURRENT_ENGINE_KEY == "melonds" and proc is not None and proc.poll() is None and not d["active"]
    d["available"] = d["active"] or (IS_WIN and proc is not None and proc.poll() is None
                                     and _shiny4_supported(CURRENT_ENGINE_KEY, CURRENT_ROM_PATH))
    return d


MELONDS_CONFIG_DIR = os.path.join(os.environ.get("XDG_CONFIG_HOME") or os.path.expanduser("~/.config"), "melonDS")
MELONDS_KEYBOARD_DEFAULTS = {
    "Up": 16777235, "Down": 16777237, "Left": 16777234, "Right": 16777236,
    "A": 88, "B": 90, "X": 83, "Y": 65,
    "L": 81, "R": 87, "Start": 16777220, "Select": 16777219,
}


def _toml_line_key(line):
    return line.split("=", 1)[0].strip() if "=" in line and not line.lstrip().startswith("#") else None


def _toml_force(lines, section, key, value):
    sec = next((i for i, l in enumerate(lines) if l.strip() == section), None)
    if sec is None:
        if lines and not lines[-1].endswith("\n"):
            lines[-1] += "\n"
        lines += ["\n", section + "\n", f"{key} = {value}\n"]
        return
    end = next((i for i in range(sec + 1, len(lines)) if lines[i].strip().startswith("[")), len(lines))
    pos = next((i for i in range(sec + 1, end) if _toml_line_key(lines[i]) == key), None)
    if pos is None:
        lines.insert(sec + 1, f"{key} = {value}\n")
    else:
        lines[pos] = f"{key} = {value}\n"


def _melonds_jit(direct, generic, hunt, patched):
    return patched or (hunt is None and (direct is None or generic is not None))


def _ensure_melonds_keyboard_defaults(melonds_dir, jit=True, state_dir=None, save_dir=None):
    toml_path = os.path.join(melonds_dir, "melonDS.toml")
    top = {"TargetFPS": f"{MELONDS_FPS[0]:.1f}", "LimitFPS": "true", "FastForwardFPS": f"{MELONDS_FPS[1]:.1f}",
           "SlowmoFPS": f"{MELONDS_FPS[2]:.1f}"}
    try:
        try:
            with open(toml_path, "r", encoding="utf-8") as f:
                lines = f.readlines()
        except FileNotFoundError:
            lines = []
        first_section = next((i for i, l in enumerate(lines) if l.strip().startswith("[")), len(lines))
        seen = set()
        for i in range(first_section):
            k = _toml_line_key(lines[i])
            if k in top:
                lines[i] = f"{k} = {top[k]}\n"
                seen.add(k)
        missing = [f"{k} = {v}\n" for k, v in top.items() if k not in seen]
        lines[first_section:first_section] = missing
        start = next((i for i, l in enumerate(lines) if l.strip() == "[Instance0.Keyboard]"), None)
        if start is None:
            if lines and not lines[-1].endswith("\n"):
                lines[-1] += "\n"
            if not any(l.strip() == "[Instance0]" for l in lines):
                lines += ["\n", "[Instance0]\n"]
            lines += ["\n", "[Instance0.Keyboard]\n"]
            start = len(lines) - 1
        end = next((i for i in range(start + 1, len(lines)) if lines[i].strip().startswith("[")), len(lines))
        found = set()
        for i in range(start + 1, end):
            k = _toml_line_key(lines[i])
            if k is None:
                continue
            val = lines[i].split("=", 1)[1].strip()
            if k in MELONDS_KEYBOARD_DEFAULTS:
                found.add(k)
                if val == "-1":
                    lines[i] = f"{k} = {MELONDS_KEYBOARD_DEFAULTS[k]}\n"
        lines[end:end] = [f"{k} = {v}\n" for k, v in MELONDS_KEYBOARD_DEFAULTS.items() if k not in found]
        _toml_force(lines, "[JIT]", "Enable", "true" if jit else "false")
        _toml_force(lines, "[Screen]", "UseGL", "true")
        _toml_force(lines, "[Savestate]", "RelocSRAM", "false")
        if state_dir is not None:
            _toml_force(lines, "[Instance0]", "SavestatePath", json.dumps(state_dir.as_posix(), ensure_ascii=False))
            import tomllib
            instance = tomllib.loads("".join(lines)).get("Instance0", {})
            previous = instance.get("PKLabSavePath", "")
            current = instance.get("SaveFilePath", "")
            if save_dir is not None or previous:
                if current and current != previous:
                    return False
                directory = save_dir.as_posix() if save_dir is not None else ""
                for key in ("SaveFilePath", "PKLabSavePath"):
                    _toml_force(lines, "[Instance0]", key, json.dumps(directory, ensure_ascii=False))
            parsed = tomllib.loads("".join(lines))
            if parsed["JIT"]["Enable"] != jit:
                return False
        os.makedirs(melonds_dir, exist_ok=True)
        _atomic_write_text(toml_path, "".join(lines))
        return True
    except Exception:
        _log_ignored()
        return False


def _install_bundled_linux_emulator(engine_key, local):
    src_dir = os.path.join(paths.RES_DIR, "emulators", engine_key)
    if not paths.BUNDLED or not os.path.isdir(src_dir):
        return
    for name in os.listdir(src_dir):
        src, dst = os.path.join(src_dir, name), os.path.join(local, name)
        if os.path.isfile(dst) and os.path.getsize(dst) == os.path.getsize(src):
            continue
        try:
            os.makedirs(local, exist_ok=True)
            shutil.copyfile(src, dst + ".part")
            os.chmod(dst + ".part", 0o755)
            os.replace(dst + ".part", dst)
        except OSError:
            pass


_WHITE2_COOP_PROCESS = None
_COOP_HUNT = None
_COOP_SPECTATOR = None
_COOP_SOUL_LINK = None
_SOLO_WATCH = None
_SOLO_VIEWER = None
_SOLO_VIEWER_LOCK = threading.Lock()


def _solo_watchers():
    stamp, viewers = SOCIAL.watchers
    return viewers if time.monotonic() - stamp <= 12 else ()


class _FriendWatchChannel:
    def __init__(self, peer):
        self.peer = peer

    def is_watched(self):
        return self.peer in _solo_watchers()


class _FriendWatchLinks:
    members = {}

    @property
    def links(self):
        me = SOCIAL.me
        if not me:
            return {}
        return {peer: (watch_link(me, peer), _FriendWatchChannel(peer)) for peer in _solo_watchers()}


def _new_solo_watch(proc):
    marker = object()
    pid = proc.pid
    watch = BattleSpectator(proc, None, _FriendWatchLinks(), SOCIAL, lambda: marker,
                            lambda: capture_battle_window(CURRENT_CANVAS_HWND, pid), list)
    return watch, marker


def _solo_watch_loop():
    global _SOLO_WATCH
    marker = None
    while True:
        time.sleep(0.5)
        try:
            proc = CURRENT_EMULATOR_PROC
            want = (proc is not None and proc.poll() is None and _COOP_SPECTATOR is None
                    and _WHITE2_COOP_PROCESS is None and _GENERIC_COOP is None and _COOP_HUNT is None
                    and not shiny4.active() and bool(_solo_watchers()))
            watch = _SOLO_WATCH
            if watch is not None and (not want or watch.process is not proc or watch.closed):
                watch.close()
                _SOLO_WATCH = watch = None
            if want and watch is None:
                watch, marker = _new_solo_watch(proc)
                _SOLO_WATCH = watch
            if watch is not None:
                watch.sync(time.monotonic(), marker)
        except Exception:
            _log_ignored()


def _open_solo_viewer(peer):
    global _SOLO_VIEWER
    if not isinstance(peer, str) or peer not in SOCIAL.friend_names:
        raise SocialError("spectate_unavailable")
    link = SOCIAL.watch_friend(peer)
    viewer = BattleViewer(SOCIAL.coop_battle_connection, link)
    with _SOLO_VIEWER_LOCK:
        if _SOLO_VIEWER is not None:
            _SOLO_VIEWER.close()
        _SOLO_VIEWER = viewer

    def keep_asking():
        while not viewer.closed:
            time.sleep(4)
            if viewer.closed:
                return
            try:
                SOCIAL.watch_friend(peer)
            except (SocialError, OSError):
                pass

    threading.Thread(target=keep_asking, name="pklab-watch-request", daemon=True).start()
    return viewer



class _CoopHunt:
    def __init__(self, process, rom, session):
        self.process, self.rom, self.session = process, rom, session
        self.ready = threading.Event()
        self.wake = threading.Event()
        self.target = self.error = None


def _finish_coop_hunt(hunt, target=None):
    if _COOP_HUNT is hunt and not hunt.wake.is_set():
        hunt.target = target
        hunt.wake.set()


def _coop_hunt_standby(hunt, direct, story, soul=None):
    refresh = None
    next_refresh = 0.0

    def refresh_state():
        state = story._state()
        if soul is not None:
            try:
                soul.pulse(state)
            except (SocialError, OSError, ValueError):
                _log_ignored()
        return state

    with ThreadPoolExecutor(max_workers=1, thread_name_prefix="pklab-coop-hunt") as relay:
        while not hunt.wake.is_set():
            now = time.monotonic()
            if refresh is not None and refresh.done():
                try:
                    state = refresh.result()
                    if isinstance(direct, CoopPartyMovement):
                        direct.configure(state)
                except SocialError as error:
                    if str(error) in ("coop_session_inactive", "unknown_coop_session", "coop_session_closed", "identity"):
                        _finish_coop_hunt(hunt)
                        break
                except (OSError, ValueError):
                    _log_ignored()
                refresh = None
            if refresh is None and now >= next_refresh:
                next_refresh = now + 1.0
                refresh = relay.submit(refresh_state)
            try:
                direct.exchange(time.time_ns() // 1000, None)
            except OSError:
                pass
            hunt.wake.wait(0.08)
    return hunt.target


def _coop_trade_busy(path):
    proc = CURRENT_EMULATOR_PROC
    current = _battery_save_path(CURRENT_ENGINE_KEY, CURRENT_ROM_PATH)
    return bool(proc and proc.poll() is None and current and _save_identity(current) == _save_identity(path))


def _coop_trade_live(path=None, session=None):
    active = _COOP_TRADE_LIVE
    if active is None:
        return None
    proc, rom, story = active
    if (proc is not CURRENT_EMULATOR_PROC or proc.poll() is not None
            or (session is not None and story.session != session)
            or (path is not None and _save_identity(path) != _save_identity(Path(rom).with_suffix(".sav")))):
        return None
    return rom, story


def _coop_trade_resume(record):
    session, peer, trade = (record[key] for key in ("session", "peer", "trade"))
    state = SOCIAL.coop_trade("state", session, peer, trade=trade)
    if state is None:
        raise SocialError("coop_trade_unavailable")
    if record.get("generic") and record.get("live"):
        return _coop_trade_resume_live(record, state)
    if state["phase"] == "cancelled":
        _TRADE_FILES.finish(record)
    else:
        live = _coop_trade_live(record["save"], session) if "words" in record else None
        if _coop_trade_busy(record["save"]) and live is None:
            return state
        if state["phase"] == "open" and state["me"] not in state["ready"]:
            if record["revision"] != state["revision"]:
                _TRADE_FILES.finish(record)
                raise SocialError("coop_trade_changed")
            state = SOCIAL.coop_trade("prepare", session, peer, trade=trade, revision=record["revision"])
        if state["phase"] in ("committed", "done"):
            result = record.get("evolution")
            if live is not None:
                _, story = live
                if record.get("live_token") != story.trade_token:
                    stamp = Path(record["save"]).stat().st_mtime_ns
                    story.trade_apply(record["words"])
                    _TRADE_FILES.applied_live(record, story.trade_token, stamp)
                if not _TRADE_FILES.saved(record, story.trade_token):
                    return {**state, "liveApplied": True, "evolution": result}
            else:
                _TRADE_FILES.apply(record)
            _record_save_edit(record["save"])
            state = SOCIAL.coop_trade("done", session, peer, trade=trade, revision=record["revision"])
            _TRADE_FILES.finish(record)
            return {**state, "evolution": result}
    return state


def _generic_trade_live(game, save):
    if game in BW2_REVISIONS or not save or not _coop_trade_busy(save):
        return None
    if _in_battle():
        raise SocialError("coop_trade_live_field")
    gen = coop_any.gen_of(game)
    state = STATE
    disk = Path(save).read_bytes()
    live = None
    try:
        if gen in (4, 5):
            reader = getattr(state, "nds", None)
            party = getattr(state, "nds_party_addr", None)
            if reader is not None and party is not None and getattr(reader, "key", None) == game:
                live = coop_trade_live.ds_live(reader, party, disk, game)
        elif gen in (2, 3):
            live = coop_trade_live.gb_live(_mgba_bridge_call, disk, game)
        elif gen in (6, 7):
            reader = getattr(state, "ctr", None)
            if reader is not None and getattr(state, "ctr_game_key", None) == game:
                live = coop_trade_live.ctr_live(reader, disk, game)
    except SocialError:
        raise
    except Exception:
        _log_ignored()
        live = None
    if live is None:
        raise SocialError("coop_trade_live_field")
    return live


def _coop_trade_resume_live(record, state):
    session, peer, trade = (record[key] for key in ("session", "peer", "trade"))
    if state["phase"] == "cancelled":
        _TRADE_FILES.finish(record)
        return state
    if state["phase"] == "open" and state["me"] not in state["ready"]:
        if record["revision"] != state["revision"]:
            _TRADE_FILES.finish(record)
            raise SocialError("coop_trade_changed")
        state = SOCIAL.coop_trade("prepare", session, peer, trade=trade, revision=record["revision"])
    if state["phase"] not in ("committed", "done"):
        return state
    already_applied = record.get("applied")
    if not already_applied:
        try:
            live = _generic_trade_live(record["game"], record["save"])
        except SocialError:
            return state
        if live is None:
            return state
        _ANY_TRADES.apply_live(record, state, state["me"], live)
    if not record.get("resolution") and not _ANY_TRADES.saved_live(record):
        if already_applied and record.get("changes") and state["me"] not in state.get("done", ()):
            try:
                live = _generic_trade_live(record["game"], record["save"])
                if live is not None:
                    _ANY_TRADES.apply_live(record, state, state["me"], live)
            except (SocialError, OSError):
                _log_ignored()
        return {**state, "evolution": record.get("evolution"), "live": True, "savePending": True,
                "resolution": _ANY_TRADES.disk_proof(record, manual=True)}
    if state["phase"] != "done" or state["me"] not in state.get("done", ()):
        state = SOCIAL.coop_trade("done", session, peer, trade=trade, revision=record["revision"])
    _TRADE_FILES.finish(record)
    return {**state, "evolution": record.get("evolution"), "live": True}


def _atomic_write_text(path, text):
    fd, temporary = tempfile.mkstemp(prefix=".pklab-", dir=os.path.dirname(os.path.abspath(path)))
    try:
        try:
            with open(fd, "w", encoding="utf-8", closefd=False) as file:
                file.write(text)
                file.flush()
                os.fsync(file.fileno())
        finally:
            os.close(fd)
        os.replace(temporary, path)
    finally:
        try:
            os.remove(temporary)
        except FileNotFoundError:
            pass


def _mgba_bridge_call(request):
    with BRIDGE_LOCK:
        for path in (GEN3_CHEAT_REQUEST_PATH, GEN3_CHEAT_RESULT_PATH):
            try:
                os.remove(path)
            except FileNotFoundError:
                pass
        _atomic_write_text(GEN3_CHEAT_REQUEST_PATH, request)
        deadline = time.time() + GEN3_CHEAT_TIMEOUT
        while time.time() < deadline:
            try:
                with open(GEN3_CHEAT_RESULT_PATH, "r", encoding="utf-8") as f:
                    result = f.read().strip()
            except FileNotFoundError:
                time.sleep(0.02)
                continue
            try:
                os.remove(GEN3_CHEAT_RESULT_PATH)
            except FileNotFoundError:
                pass
            if result.startswith("ok:"):
                return result[3:]
            if result == "ok":
                return ""
            return None
    return None


COOP_PAUSED_GENS = frozenset({6, 7})


def _coop_gen(game):
    gen = coop_any.gen_of(game)
    return None if gen in COOP_PAUSED_GENS else gen


def _coop_identity(rom):
    if not isinstance(rom, str) or not os.path.isfile(rom):
        raise SocialError("coop_rom_required")
    hit = rom_finder.identify(rom)
    if hit is None or coop_any.gen_of(hit[1]) is None:
        raise SocialError("coop_incompatible_rom")
    if _coop_gen(hit[1]) is None:
        raise SocialError("coop_3ds_paused")
    return hit[1], hit[0]


def _coop_session_game(session):
    return SOCIAL.coop_request("coop_state", session=session)["session"].get("game")


def _coop_trade_generic(action, data, trade, record, game):
    session, peer = data.get("session"), data.get("peer")
    trade_id = trade["id"]
    if action == "resolve":
        _ANY_TRADES.resolve_live(record, trade, data)
        trade = _coop_trade_resume_live(record, trade)
        record = None
    if action in ("offer", "inventory") or action == "prepare" and record is None:
        rom = data.get("rom")
        if not isinstance(rom, str) or not _path_in_test_library(rom):
            raise SocialError("coop_rom_required")
        found, engine = _coop_identity(rom)
        if found != game:
            raise SocialError("coop_incompatible_rom")
        save = _battery_save_path(engine, rom)
        if not save or not os.path.isfile(save):
            raise SocialError("coop_trade_bad_save")
        live = _generic_trade_live(game, save)
        if action == "inventory":
            return any_trade_inventory(any_trade_save(live.snapshot() if live is not None else Path(save).read_bytes(), game),
                                       live is not None)
        if action == "offer":
            selection = data.get("selection")
            if not isinstance(selection, dict):
                raise SocialError("invalid")
            if trade["phase"] != "open" or trade["ready"] or (record and record.get("prepared")):
                raise SocialError("coop_trade_changed")
            offer = _ANY_TRADES.select(trade_id, session, peer, rom, save, game, selection, live)
            trade = SOCIAL.coop_trade("offer", session, peer, trade=trade_id, revision=trade["revision"], offer=offer)
        else:
            if trade["phase"] != "open" or not trade["offers"] or trade["me"] in trade["offers"]:
                raise SocialError("coop_trade_changed")
            _ANY_TRADES.select(trade_id, session, peer, rom, save, game, None, live)
            record = _TRADE_FILES.get(trade_id)
    if action == "prepare":
        if data.get("revision", trade["revision"]) != trade["revision"]:
            raise SocialError("coop_trade_changed")
        live = _generic_trade_live(game, record["save"]) if record.get("live") else None
        if live is None and _coop_trade_busy(record["save"]):
            raise SocialError("coop_trade_live_field" if record.get("live") else "coop_trade_game_open")
        if trade["phase"] != "open" or not trade["offers"]:
            raise SocialError("coop_trade_changed")
        _ANY_TRADES.prepare(record, trade, trade["me"], live)
    elif action == "cancel":
        trade = SOCIAL.coop_trade("cancel", session, peer, trade=trade_id, revision=trade["revision"])
        if record is not None:
            _TRADE_FILES.finish(record)
            record = None
    if record and record.get("prepared"):
        trade = _coop_trade_resume(record)
    gen = coop_any.gen_of(game)
    return {"trade": {**trade, "offers": {player: any_trade_describe(gen, offer, GAME_FAMILY.get(game))
                                         for player, offer in trade["offers"].items()}}}


def _coop_trade_menu(data):
    action = data["action"].removeprefix("trade_")
    session, peer = data.get("session"), data.get("peer")
    if action not in ("begin", "state", "inventory", "offer", "prepare", "cancel", "resolve"):
        raise SocialError("invalid")
    with _SAVE_LAUNCH_LOCK:
        if _COOP_HUNT is not None and _COOP_HUNT.session == session:
            raise SocialError("Les échanges reprennent après la chasse ×4")
        trade = SOCIAL.coop_trade("begin" if action == "begin" else "state", session, peer)
        if trade is None:
            return {"trade": None}
        trade_id = trade["id"]
        record = _TRADE_FILES.get(trade_id)
        game = record["game"] if record and record.get("generic") else _coop_session_game(session)
        if game not in BW2_REVISIONS:
            return _coop_trade_generic(action, data, trade, record, game)
        if action == "resolve":
            raise SocialError("invalid")
        if action in ("offer", "inventory") or action == "prepare" and record is None:
            live = _coop_trade_live(session=session)
            rom = live[0] if live is not None else data.get("rom")
            if not isinstance(rom, str) or not _path_in_test_library(rom):
                raise SocialError("coop_rom_required")
            story = BW2Story(SOCIAL, session, rom)
            story._state()
            save = Path(rom).resolve().with_suffix(".sav")
            if _coop_trade_busy(save) and live is None:
                raise SocialError("coop_trade_live_field")
            snapshot = live[1].trade_snapshot() if live is not None else None
            if action == "inventory":
                return _trade_inventory(_trade_save(snapshot if snapshot is not None else save.read_bytes()))
            if action == "offer":
                selection = data.get("selection")
                if not isinstance(selection, dict):
                    raise SocialError("invalid")
                if trade["phase"] != "open" or trade["ready"] or (record and record.get("prepared")):
                    raise SocialError("coop_trade_changed")
                offer = _TRADE_FILES.select(trade_id, session, peer, rom, story.game, selection, snapshot)
                trade = SOCIAL.coop_trade("offer", session, peer, trade=trade_id, revision=trade["revision"], offer=offer)
            else:
                if trade["phase"] != "open" or not trade["offers"] or trade["me"] in trade["offers"]:
                    raise SocialError("coop_trade_changed")
                _TRADE_FILES.select(trade_id, session, peer, rom, story.game, None, snapshot)
                record = _TRADE_FILES.get(trade_id)
        if action == "prepare":
            if data.get("revision", trade["revision"]) != trade["revision"]:
                raise SocialError("coop_trade_changed")
            live = _coop_trade_live(record["save"], session)
            if live is None and _coop_trade_busy(record["save"]):
                raise SocialError("coop_trade_live_field")
            if trade["phase"] != "open" or not trade["offers"]:
                raise SocialError("coop_trade_changed")
            snapshot = live[1].trade_snapshot() if live is not None else None
            _TRADE_FILES.prepare(record, trade, trade["me"], snapshot)
        elif action == "cancel":
            trade = SOCIAL.coop_trade("cancel", session, peer, trade=trade_id, revision=trade["revision"])
            if record is not None:
                _TRADE_FILES.finish(record)
                record = None
        if record and record.get("prepared"):
            trade = _coop_trade_resume(record)
        return {"trade": {**trade, "offers": {player: _trade_description(offer)
                                             for player, offer in trade["offers"].items()}}}


def white2_coop_menu(data):
    action = data.get("action")
    if action == "collision":
        if "enabled" in data:
            coop_collision.set_enabled(BASE_DIR, data["enabled"] is True)
        return {"collision": coop_collision.enabled(BASE_DIR)}
    if not IS_WIN:
        return {"available": False, "sessions": []}
    if action == "talk":
        spectator = _COOP_SPECTATOR
        try:
            session, peer = _COOP_WATCH.popleft()
        except IndexError:
            pass
        else:
            if spectator and spectator.process is CURRENT_EMULATOR_PROC and spectator.session == session:
                member = spectator.direct.members.get(peer, {})
                return {"peer": peer, "watch": session, "nickname": member.get("nickname")}
        try:
            return {"peer": _COOP_TALK.popleft()}
        except IndexError:
            return {}
    if isinstance(action, str) and action.startswith("soul_"):
        soul = _COOP_SOUL_LINK
        kind = action.removeprefix("soul_")
        if (soul is None or soul[0] not in (CURRENT_EMULATOR_PROC, _COOP_HUNT) or
                soul[1].session != data.get("session") or kind not in ("state", "join", "leave", "starter", "team", "fix")):
            raise SocialError("coop_soul_duo")
        return soul[1].menu(kind, data.get("starter"), data)
    if action == "spectate_list":
        spectator = _COOP_SPECTATOR
        if (spectator is None or spectator.closed or spectator.process is not CURRENT_EMULATOR_PROC
                or _COOP_HUNT is not None):
            return {"session": None, "battles": []}
        return {"session": spectator.session, "battles": spectator.live_battles, "players": spectator.live_players}
    if action == "spectate_chat" and data.get("session") is None:
        peer = data.get("peer")
        if not SOCIAL.me or not isinstance(peer, str) or peer not in SOCIAL.friend_names:
            raise SocialError("spectate_unavailable")
        extra = {"body": data["body"], "nonce": secrets.token_hex(8)} if "body" in data else {}
        result = SOCIAL.coop_battle_chat(watch_link(SOCIAL.me, peer), **extra)
        return {**result, "groupMessages": [], "group": None, "team": [], "names": {}}
    if action == "spectate_chat":
        spectator = _COOP_SPECTATOR
        if (spectator is None or spectator.process is not CURRENT_EMULATOR_PROC
                or spectator.session != data.get("session")):
            raise SocialError("spectate_unavailable")
        peer = data.get("peer")
        row = spectator.direct.links.get(peer) if isinstance(peer, str) else None
        if row is None:
            raise SocialError("spectate_unavailable")
        viewer = spectator.viewer
        same_viewer = viewer is not None and viewer.link == row[0]
        if "body" in data:
            if not same_viewer:
                raise SocialError("battle_group_unavailable")
            viewer.send_group(data["body"])
        result = spectator.client.coop_battle_chat(row[0]) if "body" not in data else {}
        team, group_messages, group = [], [], None
        if same_viewer:
            with viewer.ready:
                team, group_messages = viewer.team, viewer.room_messages
                group = viewer.room if viewer.sharing and not viewer.closed else None
        return {**result, "groupMessages": group_messages, "group": group,
                "team": team, "names": {mon["id"]: TRACKER._name(mon["id"]) for mon in team}}
    if isinstance(action, str) and action.startswith("trade_"):
        return _coop_trade_menu(data)
    if action == "list":
        rows = SOCIAL.coop_request("coop_list")["sessions"]
        proc = CURRENT_EMULATOR_PROC
        game_open = proc is not None and proc.poll() is None
        active = _WHITE2_COOP_PROCESS or _GENERIC_COOP
        return {
            "available": True, "gameOpen": game_open,
            "active": (_COOP_HUNT.session if game_open and _COOP_HUNT is not None
                       else active[1] if game_open and active and active[0] is proc else None),
            "sessions": [row for row in rows if row["rom"] == _coop_expected_rom(row["game"])],
        }
    if action == "partners":
        return {"partners": _generic_coop_partners() or []}
    if action in ("create", "join"):
        game = data.get("game", "POKEMON W2")
        expected = _coop_expected_rom(game)
        if expected is None:
            raise SocialError("coop_3ds_paused" if coop_any.gen_of(game) in COOP_PAUSED_GENS else "coop_incompatible_rom")
        return SOCIAL.coop_request(
            "coop_" + action, session=data.get("session"), peer=data.get("peer"), nonce=secrets.token_hex(16),
            rom_path=data.get("rom"), game=game, expected_rom=expected,
        )
    if action in ("invite", "kick"):
        return SOCIAL.coop_request("coop_" + action, session=data.get("session"), peer=data.get("peer"))
    if action == "close":
        return SOCIAL.coop_request("coop_close", session=data.get("session"))
    if action == "validate":
        rom = data.get("rom")
        if not isinstance(rom, str):
            raise SocialError("coop_rom_required")
        game, engine = _coop_identity(rom)
        if game not in BW2_REVISIONS:
            return {"game": game, "engine": engine}
        try:
            return {"game": BW2Story(SOCIAL, None, rom).game, "engine": engine}
        except OSError as error:
            raise SocialError("coop_rom_required") from error
    raise SocialError("invalid")


def _coop_expected_rom(game):
    if not isinstance(game, str):
        return None
    if game in BW2_REVISIONS:
        return BW2_REVISIONS[game].digest
    return coop_game_digest(game) if _coop_gen(game) else None


def _sync_bw2_coop(proc, story, direct, nameplate=None, group=None, dialogue=None, spectator=None,
                   battle_toast=None, soul=None):
    sequence = time.time_ns() // 1000
    next_story = next_packet = next_render = 0.0
    next_refresh = 0.0
    story_call = shown = None
    samples = LocalCoopPose()
    track = PartnerPosition()
    frame_lock = getattr(story, "frame_lock", threading.RLock())
    active_route = None
    party_peers = {}
    local = None
    peer_on_map = False
    handoff = None
    logged = {}
    terminal = {"coop_session_inactive", "unknown_coop_session", "coop_incompatible_rom", "coop_3ds_paused", "identity",
                "coop_session_closed", "coop_guest_pending"}

    def report(channel, error):
        reason = str(error)
        if reason != logged.get(channel) and STATE is not None:
            STATE.log(f"[Coop] {reason}")
        logged[channel] = reason
        return reason in terminal

    def sync_story(local_wins):
        state = story.sync_story(local_wins)
        if soul is not None:
            try:
                soul.pulse(state)
            except (SocialError, OSError, ValueError) as error:
                report("soul link", error)
        return state

    with ThreadPoolExecutor(max_workers=1, thread_name_prefix="pklab-coop-story") as relay:
        while CURRENT_EMULATOR_PROC is proc and proc.poll() is None:
            request = _COOP_HUNT
            if request is not None and request.process is proc:
                handoff = request
                break
            now = time.monotonic()
            if story_call is not None and story_call.done():
                try:
                    state = story_call.result()
                    if group is not None:
                        direct.configure(state)
                    if direct.host or direct.connected():
                        with frame_lock:
                            story.apply_received_story(state)
                except (SocialError, RuntimeError, ValueError, *MEMORY_ACCESS_ERRORS) as error:
                    if report("story", error):
                        break
                else:
                    logged.pop("story", None)
                story_call = None
            if story_call is None and now >= next_story and (group is not None or direct.host or direct.connected()):
                next_story = now + 0.5
                try:
                    local_wins = story.local_wins() if direct.host or direct.connected() else ()
                except (RuntimeError, ValueError, *MEMORY_ACCESS_ERRORS) as error:
                    report("story", error)
                    local_wins = ()
                story_call = relay.submit(sync_story, local_wins)

            cap = getattr(getattr(story, "client", None), "coop_cap", 0)
            if now >= next_render or now >= next_packet:
                marker = spectator.battle() if spectator else None
                in_battle = spectator is not None and spectator.fighting() is not None
                local = story.field.reader.read_coop_pose() if not in_battle else None
                if soul is not None:
                    soul.field_visible = local is not None
                samples.observe({**local, "cap": cap} if local is not None and cap else local, now)
            if now >= next_packet:
                next_packet = now + (0.06 if CURRENT_SPEED > 1 else 0.075)
                if spectator:
                    spectator.sync(now, marker)
                local_pose = samples.packet(now, battle=in_battle)
                try:
                    if group is not None:
                        peer = direct.exchange(sequence, local_pose, battle=in_battle,
                                               watching=spectator.watched_peer() if spectator is not None else None)
                    else:
                        peer = direct.exchange(sequence, local_pose)
                except OSError as error:
                    report("movement", error)
                    peer = direct.last_pose(local_pose)
                else:
                    logged.pop("movement", None)
                sequence += 1
                if group is not None:
                    if spectator is not None:
                        spectator.live_battles = direct.live_battles()
                        spectator.live_players = direct.live_players()
                    party_peers = {person: pose for person, pose in peer.items()
                                   if person != direct.client.me and direct.members.get(person, {}).get("joined")}
                    group.receive(direct.members, peer, now, CURRENT_SPEED, direct.client.me)
                    has_peer = any(value is not None for value in peer.values())
                else:
                    track.receive(peer, now, CURRENT_SPEED)
                    has_peer = peer is not None
                route = direct.route()
                if route != active_route:
                    active_route = route
                    if STATE is not None:
                        STATE.log(f"[Coop] Liaison {route} établie." if route else "[Coop] Liaison interrompue.")
                if has_peer != peer_on_map:
                    peer_on_map = has_peer
                    if STATE is not None:
                        STATE.log("[Coop] Partenaire sur la carte." if peer_on_map else "[Coop] Partenaire hors de la carte.")

            now = time.monotonic()
            if now >= next_render:
                next_render = now + 1 / 60
                pose = track.at(now)
                if group is not None:
                    try:
                        with frame_lock:
                            group.render(now, OWN_HWND, CURRENT_CANVAS_HWND,
                                         EMBED_DESIRED_VISIBLE and _SOCIAL_GAME_LAYOUT is None and local is not None, cap,
                                         labels=dialogue is None or dialogue.menu.active is None,
                                         invitations=dialogue.menu.invitations if dialogue else ())
                    except (RuntimeError, ValueError, OSError) as error:
                        report("display", error)
                elif pose != shown or now >= next_refresh:
                    try:
                        with frame_lock:
                            applied = story.field.update(pose)
                    except (RuntimeError, ValueError) as error:
                        report("display", error)
                    else:
                        logged.pop("display", None)
                        if applied:
                            shown = pose
                            next_refresh = now + 0.25
                if dialogue is not None:
                    try:
                        participants = {peer: member["nickname"] for peer, member in direct.members.items()
                                        if peer != direct.client.me and member.get("joined") and member.get("nickname")}
                        dialogue.step(now, OWN_HWND, CURRENT_CANVAS_HWND,
                                      EMBED_DESIRED_VISIBLE and _SOCIAL_GAME_LAYOUT is None and not shiny4.active(),
                                      local, party_peers, participants, group.heads,
                                      inbox=direct.client.chat_inbox, spectate=group.on_spectate,
                                      in_battle=in_battle or local is None)
                    except Exception as error:
                        report("trade dialogue", error)
                        dialogue.close()
                        group.on_talk = _COOP_TALK.append
                        dialogue = None
                if battle_toast is not None:
                    try:
                        visible = in_battle and EMBED_DESIRED_VISIBLE and _SOCIAL_GAME_LAYOUT is None
                        battle_toast.show_pending(now, OWN_HWND, CURRENT_CANVAS_HWND,
                                                  spectator.notices if visible else None,
                                                  dialogue.reply_in_battle if dialogue is not None else None,
                                                  group=visible and spectator.room_chat_available())
                    except Exception as error:
                        report("battle message", error)
                if soul is not None and soul.toast is not None:
                    try:
                        visible = not in_battle and EMBED_DESIRED_VISIBLE and _SOCIAL_GAME_LAYOUT is None
                        soul.toast.show_pending(now, OWN_HWND, CURRENT_CANVAS_HWND, soul.notices if visible else None)
                    except Exception as error:
                        report("soul message", error)
                if nameplate is not None:
                    try:
                        field = story.field
                        if (shown is not None and pose is not None and field.scene and field.actor
                                and field.scene[1] == pose["zone"] and story.partner_name
                                and EMBED_DESIRED_VISIBLE and _SOCIAL_GAME_LAYOUT is None and not in_battle):
                            try:
                                head = project_partner(field._read, field.scene[0], field.actor)
                            except (RuntimeError, ValueError):
                                head = None
                            nameplate.show(OWN_HWND, CURRENT_CANVAS_HWND, head, story.partner_name,
                                           pose.get("cap", 0), pose["facing"], plain_name=True)
                        else:
                            nameplate.hide()
                    except Exception as error:
                        report("nameplate", error)
                        nameplate.close()
                        nameplate = None
            remaining = min(next_packet, next_render) - time.monotonic()
            if remaining > 0:
                time.sleep(remaining)
    if CURRENT_EMULATOR_PROC is proc and proc.poll() is None:
        try:
            with frame_lock:
                if handoff is not None and story._view() is None:
                    raise RuntimeError("Reviens sur la carte avant de lancer le ×4 en coop")
                if group is not None:
                    group.remove()
                    if handoff is not None and any(avatar.actor.actor is not None for avatar in group.avatars.values()):
                        raise RuntimeError("Impossible de retirer les avatars avant la chasse")
                else:
                    story.field.update(None)
                    story.field._clear_frame()
        except (RuntimeError, ValueError, *MEMORY_ACCESS_ERRORS) as error:
            if handoff is not None:
                handoff.error = str(error)
            else:
                _log_ignored()
    return handoff


def _generic_coop_partners():
    active = _GENERIC_COOP
    if active is None or active[0] is not CURRENT_EMULATOR_PROC:
        return None
    return active[2].snapshot()


def _run_generic_coop(proc, exe, rom_path, session, direct, game):
    global _GENERIC_COOP, _COOP_SPECTATOR, _COOP_SOUL_LINK, _COOP_DS_KEYS
    spectator = soul = overlay = None
    talk_box = {"dialogue": None, "lock": None}
    ds_keys = {"keys": None, "retry": 0.0}
    field_marker = object()
    try:
        def battle_marker():
            state = STATE
            if (state and CURRENT_EMULATOR_PROC is proc and proc.poll() is None
                    and getattr(state, "cur_battle_proc", None) is proc
                    and getattr(state, "cur_battle", None) in ("wild", "trainer")
                    and time.time() - state.cur_battle_t < 1.0):
                return state.battle_marker
            return None

        def view_marker():
            return field_marker if CURRENT_EMULATOR_PROC is proc and proc.poll() is None else None

        def battle_team():
            state = STATE
            snapshot = state.last_output_json if state and battle_marker() else None
            return battle_team_snapshot(json.loads(snapshot) if snapshot else None)

        def ds_place():
            state = STATE
            if (state is None or getattr(state, "minimap_game_key", None) != game or state.mem is None
                    or state.nds is None or state.nds_party_addr is None):
                return None
            loc = state.nds.read_location(state.nds_party_addr)
            return (state.nds, (loc["x"], loc["y"], loc["zone"])) if loc else None

        coop_gen = coop_any.gen_of(game)

        def ds_collide(partners):
            global _COOP_DS_KEYS
            if not IS_WIN or coop_gen not in (4, 5):
                return
            bits = frozenset()
            if (coop_collision.enabled(BASE_DIR) and battle_marker() is None and proc not in _MELONDS_INPUT_LOCKS
                    and _SOCIAL_GAME_LAYOUT is None):
                found = ds_place()
                if found is not None:
                    bits = coop_collision.blocked(found[1][:2], partners)
            keys = ds_keys["keys"]
            if keys is None:
                now = time.monotonic()
                if not bits or now < ds_keys["retry"]:
                    return
                ds_keys["retry"] = now + 30
                keys = _coop_melon_keys(proc)
                if keys is None:
                    return
                ds_keys["keys"] = keys
                _COOP_DS_KEYS = proc, keys
            try:
                keys.apply(bits)
            except Exception:
                _log_ignored()

        talk_state = {"edge": coop_talk.Edge(), "pad": None, "vk": None, "vk_at": 0.0, "ds_face": None}

        def ds_held():
            global _COOP_DS_KEYS
            keys = ds_keys["keys"]
            if keys is None:
                now = time.monotonic()
                if now < ds_keys["retry"]:
                    return None
                ds_keys["retry"] = now + 30
                keys = _coop_melon_keys(proc)
                if keys is None:
                    return None
                ds_keys["keys"] = keys
                _COOP_DS_KEYS = proc, keys
            return keys.held()

        def ctr_a_down():
            if coop_talk.focus_pid() != proc.pid:
                return False
            now = time.monotonic()
            if now >= talk_state["vk_at"]:
                talk_state["vk_at"] = now + 5
                talk_state["vk"] = coop_talk.azahar_a_key(exe)
            if coop_talk.key_down(talk_state["vk"]):
                return True
            if talk_state["pad"] is None:
                try:
                    from coop_trade_dialogue import Gamepad
                    talk_state["pad"] = Gamepad()
                except Exception:
                    talk_state["pad"] = False
            if talk_state["pad"]:
                try:
                    return "a" in talk_state["pad"].commands()
                except Exception:
                    return False
            return False

        def talk_check(partners, overlay):
            if talk_box["dialogue"] is not None and talk_box["dialogue"].menu.active is not None:
                return
            walker_shown = getattr(getattr(getattr(overlay, "walker", None), "field", None), "shown", None)
            if not IS_WIN or battle_marker() is not None or _SOCIAL_GAME_LAYOUT is not None:
                talk_state["edge"].press(False)
                return
            if not any(p.get("here") and not p.get("battle") for p in partners):
                talk_state["edge"].press(False)
                return
            peer = None
            if coop_gen in (4, 5):
                if proc in _MELONDS_INPUT_LOCKS:
                    return
                held = ds_held()
                if held is None:
                    return
                for bit, face in ((4, (1, 0)), (5, (-1, 0)), (6, (0, -1)), (7, (0, 1))):
                    if not held & (1 << bit):
                        talk_state["ds_face"] = face
                if not talk_state["edge"].press(not held & 1) or walker_shown is False:
                    return
                found = ds_place()
                if found is None:
                    return
                face = talk_state["ds_face"] or coop_talk.FACES.get(getattr(STATE, "ds_face", 1))
                peer = coop_talk.facing_partner(found[1][:2], face, partners, 1.6, 1.05)
            elif coop_gen in (6, 7):
                if not talk_state["edge"].press(ctr_a_down()) or walker_shown is False:
                    return
                place = ctr_state["place"]
                if place is None:
                    return
                x, y, _ = ctr_field.encode(place)
                yaw = place["yaw"]
                reach = ctr_field.TILE[coop_gen] * 1.8 / ctr_field.UNIT[coop_gen]
                peer = coop_talk.facing_partner((x, y), coop_talk.yaw_vector(yaw), partners, reach)
            if peer is not None:
                talk_to(peer)

        def talk_to(peer):
            dialogue = talk_box["dialogue"]
            if dialogue is None or not EMBED_DESIRED_VISIBLE or _SOCIAL_GAME_LAYOUT is not None:
                _COOP_TALK.append(peer)
            elif dialogue.menu.active is None:
                dialogue.click(peer)

        def dialogue_step(partners):
            dialogue = talk_box["dialogue"]
            if dialogue is None:
                return
            friends = {p["peer"]: p.get("nickname") or "?" for p in partners if p.get("peer")}
            heads = getattr(getattr(overlay, "walker", None), "heads", None)
            try:
                dialogue.step(time.monotonic(), OWN_HWND, CURRENT_CANVAS_HWND,
                              EMBED_DESIRED_VISIBLE and _SOCIAL_GAME_LAYOUT is None, None, {}, friends, heads,
                              inbox=getattr(getattr(direct, "client", None), "chat_inbox", None) or SOCIAL.chat_inbox,
                              spectate=lambda peer: _COOP_WATCH.append((session, peer)),
                              in_battle=battle_marker() is not None)
                if talk_box["lock"] is not None and dialogue.menu.active is not None:
                    talk_box["lock"].refresh()
            except Exception:
                _log_ignored()
                talk_box["dialogue"] = None
                try:
                    dialogue.close()
                except Exception:
                    _log_ignored()

        ctr_state = {"field": None, "reader": None, "place": None, "at": 0.0}

        def ctr_locate():
            state = STATE
            reader = getattr(state, "ctr", None) if state is not None else None
            if reader is None or reader.game is None or getattr(state, "ctr_game_key", None) != game:
                return None
            if ctr_state["reader"] is not reader:
                if ctr_state["field"] is not None:
                    ctr_state["field"].close()
                ctr_state["reader"], ctr_state["field"] = reader, ctr_field.Field(reader, game)
            now = time.monotonic()
            if now - ctr_state["at"] >= 0.03:
                ctr_state["at"] = now
                try:
                    place = ctr_state["field"].place(now)
                except Exception:
                    place = None
                if place is not None:
                    ctr_state["seen"] = now
                    ctr_state["place"] = place
                elif now - ctr_state.get("seen", 0.0) > 0.3:
                    ctr_state["place"] = None
            place = ctr_state["place"]
            return (None, place) if place is not None else None

        def read_place():
            state = STATE
            if coop_gen in (6, 7):
                found = ctr_locate()
                if found is None:
                    return None
                place = found[1]
                world = ctr_maps.world_of(game, place["zone"]) if coop_gen == 7 else None
                x, y, look = ctr_field.encode(place)
                return coop_any.map_code(game, ("world", world) if world is not None else place["zone"]), x, y, look
            if (state is None or getattr(state, "minimap_game_key", None) != game
                    or not state.minimap_pos or state.minimap_map_key is None):
                return None
            pos = state.minimap_pos
            key = state.minimap_map_key
            if coop_gen in (4, 5):
                key = coop_maps.ds_frame(game, key[1], pos.get("x"), pos.get("y"))
                look = getattr(state, "coop_look_ds", None)
            else:
                look = getattr(state, "coop_look", None)
            look = tuple(int(v) for v in look[:3]) if isinstance(look, (list, tuple)) and len(look) >= 3 else None
            return coop_any.map_code(game, key), pos.get("x"), pos.get("y"), look

        def map_links(place):
            state = STATE
            if coop_gen not in (2, 3) or state is None or state.minimap_map_key is None:
                return {}
            return {coop_any.code_key(coop_any.map_code(game, other)): offset
                    for other, offset in coop_maps.map_links(coop_gen, rom_path, state.minimap_map_key).items()}

        if IS_WIN:
            spectator = _COOP_SPECTATOR = BattleSpectator(
                proc, session, direct, SOCIAL, view_marker,
                lambda: capture_battle_window(CURRENT_CANVAS_HWND, proc.pid), battle_team, fighting=battle_marker)
        soul = SoulLink(SOCIAL, TRACKER, session, rom_path)
        _COOP_SOUL_LINK = proc, soul
        if IS_WIN:
            gen = coop_any.gen_of(game)
            engine = "mgba" if gen in (2, 3) else "melonds" if gen in (4, 5) else "azahar"
            try:
                drawer = walker = None
                if engine == "mgba":
                    try:
                        drawer = MgbaPartners(BASE_DIR, gen, rom_path)
                    except Exception:
                        _log_ignored()
                elif engine == "melonds":
                    try:
                        walker = DsWalk.create(exe, rom_path, os.path.join(BASE_DIR, "map_cache"))
                    except Exception:
                        _log_ignored()
                elif engine == "azahar":
                    try:
                        walker = CtrWalk.create(exe, game, rom_path)
                    except Exception:
                        _log_ignored()
                overlay = GenericOverlay(exe, engine, gen, talk_to,
                                         lambda peer: _COOP_WATCH.append((session, peer)), drawer, walker,
                                         (ds_place if engine == "melonds" else ctr_locate) if walker is not None else None)
                overlay.invited = lambda: talk_box["dialogue"].menu.invitations if talk_box["dialogue"] is not None else {}
                soul.toast = BattleChatToast(exe)
                soul.toast.duration = 9
            except Exception:
                _log_ignored()
                overlay = None

            def dialogue_request(kind, peer, **data):
                if kind.startswith("chat_"):
                    if peer == BATTLE_GROUP and spectator is not None:
                        return spectator.room_chat(data["body"] if kind == "chat_send" else None)
                    if row := getattr(direct, "links", {}).get(peer):
                        message = {"body": data["body"], "nonce": secrets.token_hex(16)} if kind == "chat_send" else {}
                        return SOCIAL.coop_battle_chat(row[0], **message)
                    snapshot = STATE.last_output_json if STATE else None
                    return SOCIAL.request({"action": "sync", "peer": peer},
                                          json.loads(snapshot) if snapshot else None, TRACKER.get(rom_path))
                return _coop_trade_menu({"action": "trade_" + kind, "session": session,
                                         "peer": peer, "rom": rom_path, **data})

            def dialogue_lock(address=None, *, needs_field=True):
                with _EMBED_LAYOUT_LOCK:
                    if _SOCIAL_GAME_LAYOUT is not None or not EMBED_DESIRED_VISIBLE:
                        return False
                    if needs_field and (battle_marker() is not None or read_place() is None):
                        return False
                    if engine == "melonds":
                        if proc in _MELONDS_INPUT_LOCKS:
                            return False
                        if _block_melonds_inputs(proc, address):
                            return True
                        _restore_melonds_inputs(proc)
                        return False
                    if talk_box["lock"] is not None:
                        return talk_box["lock"].hold()
                    return True

            def dialogue_unlock():
                with _EMBED_LAYOUT_LOCK:
                    if engine == "melonds":
                        if _SOCIAL_GAME_LAYOUT is None or proc.poll() is not None:
                            _restore_melonds_inputs(proc)
                    elif talk_box["lock"] is not None:
                        talk_box["lock"].clear()

            def dialogue_scan():
                if engine != "melonds":
                    return None
                addresses = _trade_input_reader(proc, exe)
                return (addresses[0], lambda: 0xFFF) if addresses else None

            try:
                talk_box["lock"] = MgbaInputLock(BASE_DIR) if engine == "mgba" else None
                talk_box["dialogue"] = GenericTradeRuntime(exe, engine, gen, dialogue_request, dialogue_lock,
                                                           dialogue_unlock, dialogue_scan)
            except Exception:
                _log_ignored()
                talk_box["dialogue"] = None
        runtime = coop_any.GenericCoop(SOCIAL, session, {"members": direct.members}, direct, read_place,
                                       battle_marker, spectator, soul, map_links)
        _GENERIC_COOP = proc, session, runtime
        failures = 0
        while CURRENT_EMULATOR_PROC is proc and proc.poll() is None:
            try:
                soul.field_visible = battle_marker() is None and read_place() is not None
                runtime.step(time.monotonic())
                failures = 0
                ds_collide(runtime.snapshot())
                try:
                    talk_check(runtime.snapshot(), overlay)
                except Exception:
                    _log_ignored()
                if overlay is not None:
                    try:
                        place = runtime.place
                        overlay.update(time.monotonic(), OWN_HWND, CURRENT_CANVAS_HWND, runtime.snapshot(),
                                       place[1:] if place else None,
                                       EMBED_DESIRED_VISIBLE and _SOCIAL_GAME_LAYOUT is None,
                                       battle_marker() is not None, spectator, soul,
                                       getattr(STATE, "minimap_map_key", None))
                    except Exception:
                        _log_ignored()
                        overlay.close()
                        overlay = None
                dialogue_step(runtime.snapshot())
                if overlay is not None and overlay.walker is not None:
                    shown = EMBED_DESIRED_VISIBLE and _SOCIAL_GAME_LAYOUT is None and battle_marker() is None
                    partners = runtime.snapshot()
                    for _ in range(4):
                        time.sleep(0.016)
                        try:
                            overlay.frame(time.monotonic(), OWN_HWND, CURRENT_CANVAS_HWND, partners, None, shown)
                            ds_collide(partners)
                            talk_check(partners, overlay)
                            dialogue_step(partners)
                            overlay.toast.win.PumpWaitingMessages()
                        except Exception:
                            _log_ignored()
                            break
                    continue
                if talk_box["dialogue"] is not None and talk_box["dialogue"].menu.active is not None:
                    partners = runtime.snapshot()
                    for _ in range(5):
                        time.sleep(0.016)
                        dialogue_step(partners)
                    continue
            except RuntimeError:
                break
            except (OSError, SocialError, ValueError, KeyError) as error:
                failures += 1
                if STATE is not None and failures == 1:
                    STATE.log(f"[Coop] {error}")
                if str(error) in ("coop_session_inactive", "unknown_coop_session", "coop_session_closed"):
                    break
                time.sleep(min(5.0, 0.5 * failures))
            time.sleep(0.08)
    except Exception:
        _log_ignored()
    finally:
        if talk_box["dialogue"] is not None:
            try:
                talk_box["dialogue"].close()
            except Exception:
                _log_ignored()
        if talk_box["lock"] is not None:
            talk_box["lock"].clear()
        if ds_keys["keys"] is not None:
            ds_keys["keys"].close()
            if _COOP_DS_KEYS is not None and _COOP_DS_KEYS[1] is ds_keys["keys"]:
                _COOP_DS_KEYS = None
        if overlay is not None:
            overlay.close()
        if soul is not None and soul.toast is not None:
            soul.toast.close()
            soul.toast = None
        if spectator is not None:
            spectator.close()
            if _COOP_SPECTATOR is spectator:
                _COOP_SPECTATOR = None
        if soul is not None:
            soul.close()
            if _COOP_SOUL_LINK == (proc, soul):
                _COOP_SOUL_LINK = None
        direct.close()
        if _GENERIC_COOP is not None and _GENERIC_COOP[0] is proc:
            _GENERIC_COOP = None


def _run_white2_coop(proc, exe, rom_path, session, direct):
    global _WHITE2_COOP_PROCESS, _COOP_HUNT, _COOP_SOUL_LINK
    try:
        while proc is CURRENT_EMULATOR_PROC and proc.poll() is None:
            handoff, story = _run_white2_coop_game(proc, exe, rom_path, session, direct)
            if handoff is None:
                break
            handoff.ready.set()
            soul = SoulLink(SOCIAL, TRACKER, session, rom_path, faint=soul_faint)
            _COOP_SOUL_LINK = handoff, soul
            try:
                target = _coop_hunt_standby(handoff, direct, story, soul)
                if target is None or target is not CURRENT_EMULATOR_PROC or target.poll() is not None:
                    break
                proc, exe = target, target.args[0]
                _WHITE2_COOP_PROCESS = proc, session
            finally:
                soul.close()
                _x4_soul_forget()
                if _COOP_SOUL_LINK == (handoff, soul):
                    _COOP_SOUL_LINK = None
                if _COOP_HUNT is handoff:
                    _COOP_HUNT = None
    finally:
        request = _COOP_HUNT
        if request is not None and request.session == session:
            request.error = "La connexion coop a été interrompue"
            request.ready.set()
            _COOP_HUNT = None
        direct.close()
        if _WHITE2_COOP_PROCESS == (proc, session):
            _WHITE2_COOP_PROCESS = None


def _run_white2_coop_game(proc, exe, rom_path, session, direct):
    global _COOP_TRADE_LIVE, _COOP_SPECTATOR, _COOP_SOUL_LINK
    mem = NdsMemory(os.path.basename(exe), proc.pid, require_pid=True)
    nameplate = group = dialogue = spectator = battle_toast = soul = None
    try:
        if IS_WIN and not isinstance(direct, CoopPartyMovement):
            try:
                nameplate = PartnerNameplate(exe)
            except Exception:
                _log_ignored()
        while CURRENT_EMULATOR_PROC is proc and proc.poll() is None:
            try:
                if mem.pm is None and proc.pid in mem.candidates():
                    mem.attach()
                if mem.pm is not None:
                    base = NdsReader.find_main_ram(mem)
                    if base is not None:
                        client = SOCIAL
                        reader = NdsReader(mem, *base)
                        reader.coop_static = getattr(proc, "bw2_folder", None) is not None
                        story = BW2LiveStory(client, session, rom_path, reader)
                        if STATE is not None:
                            STATE.log("[Coop] Synchronisation des positions démarrée.")
                        if isinstance(direct, CoopPartyMovement):
                            talk = _COOP_TALK.append
                            if IS_WIN:
                                def request(kind, peer, **data):
                                    if kind.startswith("chat_"):
                                        if peer == BATTLE_GROUP:
                                            return spectator.room_chat(data["body"] if kind == "chat_send" else None)
                                        if row := direct.links.get(peer):
                                            message = {"body": data["body"], "nonce": secrets.token_hex(16)} if kind == "chat_send" else {}
                                            return client.coop_battle_chat(row[0], **message)
                                        snapshot = STATE.last_output_json if STATE else None
                                        return client.request({"action": "sync", "peer": peer},
                                                              json.loads(snapshot) if snapshot else None, TRACKER.get(rom_path))
                                    return _coop_trade_menu({"action": "trade_" + kind, "session": session,
                                                             "peer": peer, "rom": rom_path, **data})

                                def lock(address, *, needs_field=True):
                                    with _EMBED_LAYOUT_LOCK:
                                        if (proc in _MELONDS_INPUT_LOCKS or _SOCIAL_GAME_LAYOUT is not None
                                                or not EMBED_DESIRED_VISIBLE):
                                            return False
                                        try:
                                            with story.frame_lock:
                                                if needs_field and story._view() is None:
                                                    return False
                                        except (OSError, RuntimeError, ValueError, *MEMORY_ACCESS_ERRORS):
                                            _log_ignored()
                                            return False
                                        if _block_melonds_inputs(proc, address):
                                            return True
                                        _restore_melonds_inputs(proc)
                                        return False

                                def unlock():
                                    with _EMBED_LAYOUT_LOCK:
                                        if _SOCIAL_GAME_LAYOUT is None or proc.poll() is not None:
                                            _restore_melonds_inputs(proc)

                                def scan():
                                    addresses = _trade_input_reader(proc, exe)
                                    if addresses:
                                        mapping, mask = addresses
                                        return mapping, lambda: mem.pm.read_uint(mask)
                                    return None

                                try:
                                    dialogue = TradeRuntime(exe, request, lock, unlock, scan)
                                    talk = dialogue.click
                                except Exception:
                                    _log_ignored()
                            def watch_battle(peer):
                                _COOP_WATCH.append((session, peer))

                            group = BW2PartyDisplay(story.field.reader, rom_path, exe, on_talk=talk,
                                                    on_spectate=watch_battle)

                            def battle_marker():
                                state = STATE
                                if (state and CURRENT_EMULATOR_PROC is proc and proc.poll() is None
                                        and _COOP_HUNT is None and not shiny4.active()
                                        and getattr(state, "cur_battle_proc", None) is proc
                                        and getattr(state, "cur_battle", None) in ("wild", "trainer")
                                        and time.time() - state.cur_battle_t < 1.0):
                                    return state.battle_marker
                                return None

                            field_marker = object()

                            def view_marker():
                                state = STATE
                                if (state and CURRENT_EMULATOR_PROC is proc and proc.poll() is None
                                        and _COOP_HUNT is None and not shiny4.active()):
                                    return field_marker
                                return None

                            capture_battle = BattleWindowCapture(exe, lambda: CURRENT_CANVAS_HWND, proc.pid)

                            def battle_team():
                                state = STATE
                                snapshot = state.last_output_json if state and battle_marker() else None
                                return battle_team_snapshot(json.loads(snapshot) if snapshot else None)

                            spectator = _COOP_SPECTATOR = BattleSpectator(proc, session, direct, client,
                                                                          view_marker, capture_battle, battle_team,
                                                                          fighting=battle_marker)
                            if IS_WIN:
                                try:
                                    battle_toast = BattleChatToast(exe)
                                except Exception:
                                    _log_ignored()
                        _COOP_TRADE_LIVE = proc, rom_path, story
                        soul = SoulLink(client, TRACKER, session, rom_path, faint=soul_faint)
                        if IS_WIN:
                            try:
                                soul.toast = BattleChatToast(exe)
                                soul.toast.duration = 9
                            except Exception:
                                _log_ignored()
                        _COOP_SOUL_LINK = proc, soul
                        return _sync_bw2_coop(proc, story, direct, nameplate, group, dialogue, spectator, battle_toast, soul), story
            except NdsEmulatorNotFound:
                pass
            time.sleep(0.25)
    except Exception:
        _log_ignored()
    finally:
        if spectator is not None:
            spectator.close()
        if battle_toast is not None:
            battle_toast.close()
            if _COOP_SPECTATOR is spectator:
                _COOP_SPECTATOR = None
        if dialogue is not None:
            try:
                dialogue.close()
            except Exception:
                _log_ignored()
        if group is not None:
            try:
                group.close()
            except Exception:
                _log_ignored()
        if nameplate is not None:
            try:
                nameplate.close()
            except Exception:
                _log_ignored()
        if soul is not None:
            if soul.toast is not None:
                soul.toast.close()
            soul.close()
            if _COOP_SOUL_LINK == (proc, soul):
                _COOP_SOUL_LINK = None
        if _COOP_TRADE_LIVE is not None and _COOP_TRADE_LIVE[0] is proc:
            _COOP_TRADE_LIVE = None
        if mem.pm is not None:
            mem.pm.close_process()
    return None, None


def _emulators_running():
    try:
        if IS_WIN:
            import win32ts
            names = {cfg["exe_name"].lower() for cfg in EMULATOR_BUNDLES.values() if cfg.get("exe_name")}
            names |= {"retroarch.exe", "no$gba.exe"}
            running = [(proc[2] or "").lower() for proc in win32ts.WTSEnumerateProcesses()]
            return any(n in names or (n.startswith("desmume") and n.endswith(".exe")) for n in running)
        others = ("retroarch", "desmume", "desmume-gtk", "desmume-cli")
        return any(osdep.find_process(names) is not None for names in (*osdep.LINUX_EMU_NAMES.values(), others))
    except Exception:
        return True


def _melonds_running():
    if IS_WIN:
        import win32ts
        return any((proc[2] or "").lower() == "melonds.exe" for proc in win32ts.WTSEnumerateProcesses())
    return osdep.find_process(osdep.LINUX_EMU_NAMES["melonds"]) is not None


def launch_emulator(engine_key, rom_path, load_state=False, *, coop_session=None):
    with _SAVE_LAUNCH_LOCK:
        return _launch_emulator(engine_key, rom_path, load_state, coop_session=coop_session)


def _launch_emulator(engine_key, rom_path, load_state, *, coop_session=None, hunt=None):
    global _WHITE2_COOP_PROCESS
    cfg = EMULATOR_BUNDLES.get(engine_key)
    if not cfg:
        return False, "Moteur inconnu"
    if not rom_path or not os.path.isfile(rom_path):
        return False, "ROM introuvable"
    if not _path_in_test_library(rom_path):
        return False, "Choisis une copie de la ROM dans le dossier roms de PKLab Test."
    path = _battery_save_path(engine_key, rom_path)
    record = _TRADE_FILES.pending(path) if path else None
    if record:
        try:
            _coop_trade_resume(record)
        except (OSError, ValueError, SocialError) as error:
            return False, str(error)
        if _TRADE_FILES.pending(path):
            return False, "coop_trade_pending"
    coop_host = None
    coop_party = None
    coop_generic = None
    if coop_session is not None:
        if shiny4.active():
            return False, "Termine la chasse ×4 avant de lancer une autre partie coop"
        if not isinstance(coop_session, str) or not re.fullmatch(r"[a-f0-9]{32}", coop_session):
            return False, "Session coopérative invalide"
        if not IS_WIN:
            return False, "La coop exige Windows"
        try:
            coop_game, coop_engine = _coop_identity(rom_path)
        except SocialError as error:
            return False, str(error)
        if coop_engine != engine_key:
            return False, "coop_incompatible_rom"
        if coop_game not in BW2_REVISIONS:
            try:
                state = SOCIAL.coop_request("coop_state", session=coop_session)["session"]
            except (OSError, SocialError) as error:
                return False, str(error)
            if state.get("game") != coop_game or state.get("closed") or "links" not in state:
                return False, "coop_incompatible_rom"
            if not (state.get("members") or {}).get(SOCIAL.me, {}).get("joined"):
                return False, "coop_session_inactive"
            coop_host = state["host"] == SOCIAL.me
            coop_party = state
            coop_generic = coop_game
        else:
            try:
                story = BW2Story(SOCIAL, coop_session, rom_path)
                state = story._state()
                if not state.get("automatic_transport") or not isinstance(state.get("live_wins"), list):
                    return False, "coop_transport_unsupported"
                if "members" not in state or "links" not in state:
                    return False, "coop_transport_unsupported"
                if not state["members"].get(SOCIAL.me, {}).get("joined"):
                    return False, "coop_session_inactive"
                coop_host = state["host"] == SOCIAL.me
                coop_party = state
            except (OSError, SocialError) as error:
                return False, str(error)
    if IS_WIN and engine_key == "melonds" and not os.path.basename(rom_path).isascii() and _is_trade_rom(rom_path):
        compatible = run_trade_rom_tool({"path": rom_path}, legacy=True)
        if not compatible["ok"]:
            return False, compatible["error"]
        rom_path = compatible["out"]
    state = None
    if load_state:
        old_state = state1_path(engine_key, rom_path)
        state = _state1_for_resume(engine_key, rom_path)
        if engine_key == "melonds" and not state:
            return False, MELONDS_STATE_ERROR
        if engine_key != "melonds" and not (old_state and os.path.isfile(old_state)):
            return False, "Aucune sauvegarde dans le state 1 pour ce jeu"
    if not IS_WIN:
        local = AZAHAR_DIR if engine_key == "azahar" else os.path.join(BASE_DIR, engine_key)
        _install_bundled_linux_emulator(engine_key, local)
        exe = osdep.find_linux_emulator(engine_key, local)
        if not exe:
            return False, "AZAHAR_MISSING" if engine_key == "azahar" else osdep.install_hint(engine_key, local)
        if engine_key == "azahar":
            os.makedirs(os.path.join(AZAHAR_DIR, "user"), exist_ok=True)
    elif engine_key == "azahar":
        exe = os.path.join(AZAHAR_DIR, cfg["exe_name"])
        if not os.path.isfile(exe):
            return False, "AZAHAR_MISSING"
    else:
        exe = _ensure_bundled_extracted(engine_key)
    if not exe:
        return False, "Exécutable introuvable dans l'appli"
    direct = None
    try:
        if coop_party is not None:
            direct = CoopPartyMovement(SOCIAL, coop_party)
        if direct is not None and not coop_host and not direct.wait_for_host():
            return False, "coop_direct_unreachable"
        cwd = AZAHAR_DIR if engine_key == "azahar" else None
        folder = None
        rom_arg = rom_path
        if IS_WIN and engine_key == "melonds":
            bw2_coop = direct is not None and coop_generic is None
            folder = bw2_coop_patch.for_launch(rom_path, BASE_DIR, bw2_coop, state, _ml1_main_ram)
            if folder is not None:
                rom_arg = os.path.join(folder.name, os.path.basename(rom_path))
            elif bw2_coop and STATE:
                STATE.log("[Coop] ROM ou état sans crochet statique : JIT désactivé.")
        if IS_WIN and engine_key == "melonds" and not rom_arg.isascii() and os.path.basename(rom_arg).isascii():
            cwd, name = os.path.split(os.path.abspath(rom_arg))
            rom_arg = os.path.join(os.curdir, name)
        args = [exe, rom_arg]
        if cfg["needs_script"]:
            args += ["--script", _bridge_script(rom_path)]
        if state and engine_key == "mgba":
            args += ["-t", state]
        _kill_stale_emulator()
        _stop_emulator(keep_coop_hunt=hunt is not None)
        if STATE:
            STATE.request_redetect()
        global EMBED_DESIRED_VISIBLE, CURRENT_ENGINE_KEY, CURRENT_ROM_PATH, _EMBED_USER_VISIBLE
        _EMBED_USER_VISIBLE = True
        EMBED_DESIRED_VISIBLE = not _EMBED_OVERLAY
        CURRENT_ENGINE_KEY = engine_key
        CURRENT_ROM_PATH = rom_path
        if engine_key == "melonds":
            for key in gen4_maps.REPO_BY_GAME:
                gen4_maps.set_rom_path(key, rom_path)
            for key in gen5_maps.GAMES:
                gen5_maps.set_rom_path(key, rom_path)
        elif engine_key == "azahar":
            hit = rom_finder.identify(rom_path)
            if hit:
                ctr_maps.set_rom_path(hit[1], rom_path)
        elif rom_path.lower().endswith(GBC_EXTS):
            global GEN2_ROM_PATH
            GEN2_ROM_PATH = rom_path
        else:
            gen3_maps.set_rom_path(rom_path)
        load_rom_side_data(rom_path)
        if engine_key == "melonds":
            state_dir = melonds_states.slot(BASE_DIR, rom_path, create=True).parent
            config = os.path.dirname(exe) if IS_WIN else MELONDS_CONFIG_DIR
            jit = _melonds_jit(direct, coop_generic, hunt, folder is not None)
            save_dir = Path(rom_path).absolute().parent if folder is not None else None
            if not _ensure_melonds_keyboard_defaults(config, jit=jit, state_dir=state_dir, save_dir=save_dir):
                return False, "Impossible de préparer les états rapides de melonDS"
            path = _battery_save_path(engine_key, rom_path)
            if path:
                if _TRADE_FILES.pending(path):
                    return False, "coop_trade_pending"
                try:
                    report = STATE.log if STATE else print
                    if melonds_states.adopt_relocated_save(path, log=report, busy=_melonds_running):
                        report("[Sauvegarde] sauvegarde .mlN.sav récupérée dans " + os.path.basename(path))
                except OSError as error:
                    message = f"[Sauvegarde] Récupération interrompue : {error}"
                    if STATE:
                        STATE.log(message)
                    return False, message
        if engine_key == "mgba":
            _set_mgba_input_lock(False)
            _prepare_mgba_config()
        if engine_key == "azahar":
            _prepare_azahar_config()
        proc = osdep.popen_emulator(args, cwd=cwd)
        if folder is not None:
            proc.bw2_folder = folder
        global CURRENT_EMULATOR_PROC
        CURRENT_EMULATOR_PROC = proc
        _write_emulator_pid_file(proc.pid, os.path.basename(exe))
        try:
            _speed_log(f"lancement {cfg['label']} ({os.path.getsize(exe)} octets, PKLab {paths.APP_VERSION}, {os.cpu_count()} cœurs)")
        except OSError:
            pass
        if not IS_WIN:
            threading.Thread(target=_track_linux_window, args=(engine_key, proc), daemon=True).start()
            t0 = time.time()
            while time.time() - t0 < 15 and not LINUX_EMU_WID:
                if proc.poll() is not None:
                    CURRENT_EMULATOR_PROC = None
                    return False, osdep.emulator_failure()
                time.sleep(0.2)
        else:
            if cfg["needs_script"]:
                threading.Thread(target=_hide_window_by_title, args=(proc.pid, "Script"), daemon=True).start()
            threading.Thread(target=embed_emulator_window, args=(engine_key, proc.pid), daemon=True).start()
        if state and hunt is None and engine_key in ("melonds", "azahar"):
            threading.Thread(target=_load_state1_when_ready, args=(proc,), daemon=True).start()
        if direct is not None and coop_generic is not None:
            try:
                threading.Thread(target=_run_generic_coop, args=(proc, exe, rom_path, coop_session, direct, coop_generic),
                                 daemon=True).start()
            except RuntimeError:
                stop_emulator()
                return False, "coop_direct_unreachable"
            direct = None
        if direct is not None:
            _WHITE2_COOP_PROCESS = (proc, coop_session)
            try:
                threading.Thread(target=_run_white2_coop, args=(proc, exe, rom_path, coop_session, direct), daemon=True).start()
            except RuntimeError:
                _WHITE2_COOP_PROCESS = None
                stop_emulator()
                return False, "coop_direct_unreachable"
            direct = None
        return True, None
    except Exception as e:
        return False, str(e)
    finally:
        if direct is not None:
            direct.close()


GEN5_ITEM_POCKET = {1: "bag_items", 50: "bag_medicine"}
GEN5_CHEATS = {
    "master_ball": {"label": "Master Ball", "items": [(1, 999)]},
    "rare_candy": {"label": "Super Bonbon", "items": [(50, 999)]},
    "money": {"label": "Argent", "money": True},
    "heal": {"label": "Soigner l'équipe", "heal": True},
    "repel": {"label": "Repousse", "repel": True},
    "exp_share": {"label": "Multi Exp", "toggle": True},
}
BAG_SLOT_SIZE = 4
BAG_SCAN_SLOTS = 60
BAG_STACK_CAP = 99
MAX_MONEY = 999999


GEN3_CHEATS = {
    "master_ball": "Master Ball",
    "rare_candy": "Super Bonbon",
    "money": "Argent",
    "heal": "Soigner l'équipe",
    "repel": "Repousse",
    "exp_share": "Multi Exp",
}
GEN3_CHEAT_REQUEST_PATH = os.path.join(BASE_DIR, "gen3_cheat_request.txt")
GEN3_CHEAT_RESULT_PATH = os.path.join(BASE_DIR, "gen3_cheat_result.txt")
GEN3_CHEAT_TIMEOUT = 2.0


def _enrich_encounter(mon, hack_mode):
    data = engine.get_species_data(mon["species"], hack_mode)
    name = data[0] if data else "???"
    out = dict(mon)
    out["name"] = name
    return out


def give_cheat_item_gen3(cheat_key):
    if cheat_key not in GEN3_CHEATS:
        return False, "Triche inconnue"
    return _mgba_bridge_request(cheat_key)


EXP_ALL_PATH = os.path.join(BASE_DIR, "multi_exp.json")
_EXP_ALL_CACHE = None
_EXP_ALL_LOCK = threading.RLock()
BRIDGE_LOCK = threading.Lock()


def _exp_all_games():
    global _EXP_ALL_CACHE
    with _EXP_ALL_LOCK:
        if _EXP_ALL_CACHE is None:
            try:
                with open(EXP_ALL_PATH, encoding="utf-8") as f:
                    _EXP_ALL_CACHE = {k for k in json.load(f) if isinstance(k, str)}
            except Exception:
                _log_ignored()
                _EXP_ALL_CACHE = set()
        return set(_EXP_ALL_CACHE)


def _exp_all_key():
    raw = read_gen3_raw()
    if raw is not None:
        return gen3_game_key_from_code(raw.get("game"))
    return STATE.nds_game_key if STATE and STATE.mem and STATE.nds else None


def exp_all_on():
    if CURRENT_ENGINE_KEY == "azahar":
        return bool(STATE and STATE.ctr and STATE.ctr.exp_all())
    return _exp_all_key() in _exp_all_games()


def _remember_exp_all(key, on):
    global _EXP_ALL_CACHE
    with _EXP_ALL_LOCK:
        games = _exp_all_games()
        games = games | {key} if on else games - {key}
        tmp = EXP_ALL_PATH + ".tmp"
        with open(tmp, "w", encoding="utf-8") as f:
            json.dump(sorted(games), f)
        os.replace(tmp, EXP_ALL_PATH)
        _EXP_ALL_CACHE = games


def toggle_exp_all():
    if CURRENT_ENGINE_KEY == "azahar":
        reader = STATE.ctr if STATE else None
        if reader is None or not STATE.ctr_game_key or not STATE.last_player_entries:
            return False, "Partie du joueur non localisée (es-tu bien en jeu ?)"
        cur = reader.exp_all()
        if cur is None:
            return False, "Lecture mémoire impossible"
        ok, err = reader.set_exp_all(not cur)
        if ok:
            _remember_exp_all(STATE.ctr_game_key, not cur)
        return ok, err
    key = _exp_all_key()
    if not key:
        return False, "Aucun jeu détecté"
    on = key not in _exp_all_games()
    if read_gen3_raw() is not None:
        ok, err = _mgba_bridge_request("expall:1" if on else "expall:0")
        if not ok:
            return False, err
    _remember_exp_all(key, on)
    return True, None


def _exp_all_loop():
    retry = 0
    while True:
        time.sleep(0.25)
        try:
            if CURRENT_ENGINE_KEY == "azahar":
                reader = STATE.ctr if STATE else None
                if (time.time() < retry or reader is None or not STATE.last_player_entries
                        or STATE.ctr_game_key not in _exp_all_games()):
                    continue
                retry = time.time() + 3
                if reader.exp_synced:
                    reader.patch_exp_code(True)
                else:
                    reader.exp_synced = reader.set_exp_all(True)[0]
                continue
            raw = read_gen3_raw()
            if raw is not None:
                cur = raw.get("expAll")
                if cur is None or time.time() < retry:
                    continue
                want = exp_all_on()
                if cur != want:
                    retry = time.time() + 3
                    _mgba_bridge_request("expall:1" if want else "expall:0")
            elif STATE and STATE.mem and STATE.nds and STATE.nds_party_addr:
                STATE.nds.exp_all(exp_all_on(), STATE.nds_party_addr)
        except Exception:
            _log_ignored()
            time.sleep(1)


def _mgba_bridge_request(cheat_key):
    with BRIDGE_LOCK:
        return _mgba_bridge_send(cheat_key)


def _mgba_bridge_send(cheat_key):
    ask, answer = _bridge_file(GEN3_CHEAT_REQUEST_PATH), _bridge_file(GEN3_CHEAT_RESULT_PATH)
    for path in (ask, answer):
        try:
            os.remove(path)
        except FileNotFoundError:
            pass
    _atomic_write_text(ask, cheat_key)
    deadline = time.time() + GEN3_CHEAT_TIMEOUT
    while time.time() < deadline:
        try:
            with open(answer, "r", encoding="utf-8") as f:
                result = f.read().strip()
        except FileNotFoundError:
            time.sleep(0.05)
            continue
        try:
            os.remove(answer)
        except FileNotFoundError:
            pass
        if result == "ok" or result.startswith("ok:"):
            return True, None
        if result.startswith("error:"):
            return False, result[len("error:"):]
        return False, result or "Echec"
    return False, "Le script mGBA ne répond pas (vérifie qu'il est bien chargé)"


GEN4_ITEM_POCKET = {1: "bag_balls", 50: "bag_items"}


def _give_item_host(pm, pocket_host_addr, item_id, add_qty, cap=BAG_STACK_CAP):
    for i in range(BAG_SCAN_SLOTS):
        addr = pocket_host_addr + i * BAG_SLOT_SIZE
        try:
            slot_item = pm.read_ushort(addr)
            slot_qty = pm.read_ushort(addr + 2)
        except Exception:
            _log_ignored()
            return False
        if slot_item == item_id:
            pm.write_ushort(addr + 2, min(slot_qty + add_qty, cap))
            return True
        if slot_item == 0 and slot_qty == 0:
            pm.write_ushort(addr, item_id)
            pm.write_ushort(addr + 2, min(add_qty, cap))
            return True
    return False


def _nds_party_valid(reader, party):
    try:
        return bool(any(reader._party_at(party, empty) and reader._save_data_plausible(party, empty)
                        for empty in (False, True)))
    except Exception:
        _log_ignored()
        return False


def give_cheat_item_nds(cheat):
    reader, party_nds = STATE.nds, STATE.nds_party_addr
    if reader is None or party_nds is None or not _nds_party_valid(reader, party_nds):
        return False, "Partie du joueur non localisée (es-tu bien en jeu ?)"
    pm = STATE.mem.pm
    if cheat.get("repel"):
        addr = reader.save_addr(party_nds, "repel")
        if addr is None:
            return False, "Repousse non disponible pour ce jeu"
        try:
            pm.write_bytes(reader.host(addr), bytes([250]), 1)
        except Exception:
            _log_ignored()
            return False, "Écriture mémoire impossible"
        return True, None
    if cheat.get("money"):
        addr = reader.save_addr(party_nds, "money")
        if addr is None:
            return False, "Adresse argent non configurée pour ce jeu"
        try:
            if pm.read_uint(reader.host(addr)) > MAX_MONEY:
                return False, "Adresse argent non confirmée (valeur actuelle improbable)"
            pm.write_uint(reader.host(addr), MAX_MONEY)
        except Exception:
            _log_ignored()
            return False, "Lecture mémoire impossible"
        return True, None
    pockets = GEN4_ITEM_POCKET if reader.gen == 4 else GEN5_ITEM_POCKET
    for item_id, qty in cheat["items"]:
        addr = reader.save_addr(party_nds, pockets.get(item_id, ""))
        if addr is None:
            return False, "Objet non configuré"
        if not _give_item_host(pm, reader.host(addr), item_id, qty):
            return False, "Sac plein (aucun emplacement libre trouvé)"
    return True, None


def give_cheat_item_3ds(cheat_key):
    reader = STATE.ctr if STATE else None
    if reader is None or not STATE.ctr_game_key:
        return False, "Aucun jeu 3DS détecté"
    if cheat_key not in reader.cheats():
        return False, "Triche non disponible pour ce jeu"
    if not STATE.last_player_entries:
        return False, "Partie du joueur non localisée (es-tu bien en jeu ?)"
    cheat = GEN5_CHEATS[cheat_key]
    if cheat.get("repel"):
        return reader.set_repel()
    if cheat.get("money"):
        return reader.set_max_money()
    for item_id, qty in cheat["items"]:
        ok, err = reader.give_item(item_id, qty)
        if not ok:
            return False, err
    return True, None


def _in_battle():
    return bool(STATE and getattr(STATE, "cur_battle", None) and time.time() - STATE.cur_battle_t < 5)


_X4_SOUL_READERS = {}


def _x4_soul_reader(proc):
    reader = _X4_SOUL_READERS.get(proc.pid)
    if reader is None:
        mem = NdsMemory(os.path.basename(proc.args[0]), proc.pid, require_pid=True)
        try:
            mem.attach()
            found = NdsReader.find_main_ram(mem)
            reader = NdsReader.locate(mem, found) if found else None
        except Exception:
            mem.close()
            raise
        if reader is None:
            mem.close()
            return None
        _X4_SOUL_READERS[proc.pid] = reader
    return reader


def _x4_soul_forget(keep=()):
    for pid in [pid for pid in _X4_SOUL_READERS if pid not in keep]:
        try:
            _X4_SOUL_READERS.pop(pid).mem.close()
        except Exception:
            _log_ignored()


def _x4_soul_faint(identities):
    procs = [proc for proc in list(shiny4.S["procs"]) if proc.poll() is None]
    _x4_soul_forget({proc.pid for proc in procs})
    done = set()
    for proc in procs:
        try:
            reader = _x4_soul_reader(proc)
            snap = reader.snapshot() if reader is not None else None
            if not snap:
                _x4_soul_forget({pid for pid in _X4_SOUL_READERS if pid != proc.pid})
            elif not snap[3]:
                done |= reader.faint_party(snap[0], identities)
        except Exception:
            _x4_soul_forget({pid for pid in _X4_SOUL_READERS if pid != proc.pid})
            _log_ignored()
    return done


def soul_faint(identities):
    if shiny4.active():
        done = _x4_soul_faint(identities)
    else:
        _x4_soul_forget()
        if STATE is None or STATE.mem is None or STATE.nds is None or STATE.nds_party_addr is None or _in_battle():
            return set()
        try:
            done = STATE.nds.faint_party(STATE.nds_party_addr, identities)
        except Exception:
            _log_ignored()
            return set()
    if done and STATE is not None:
        STATE.log(f"[Soul Link] {len(done)} Pokémon d'un groupe perdu mis K.O.")
    return done


def heal_party():
    import save_editor
    if STATE is None:
        return False, "Aucun jeu détecté"
    if _in_battle():
        return False, "Pas pendant un combat"
    if CURRENT_ENGINE_KEY == "azahar":
        reader = STATE.ctr
        if reader is None or not STATE.ctr_game_key or not STATE.last_player_entries:
            return False, "Partie du joueur non localisée (es-tu bien en jeu ?)"
        gen = reader.gen()
        return reader.heal_party(lambda mv: save_editor._move_pp(gen, mv))
    raw = read_gen3_raw()
    if raw is not None:
        gen = 2 if str(raw.get("game") or "").startswith("GEN2:") else 3
        moves = sorted({mv for m in raw.get("player") or [] for mv in (m.get("moves") or []) if mv})
        arg = ",".join(f"{mv}={save_editor._move_pp(gen, mv)}" for mv in moves if save_editor._move_pp(gen, mv))
        return _mgba_bridge_request("heal:" + arg)
    if (STATE.mem is None or STATE.nds is None or STATE.nds_party_addr is None
            or not _nds_party_valid(STATE.nds, STATE.nds_party_addr)):
        return False, "Partie du joueur non localisée (es-tu bien en jeu ?)"
    gen = STATE.nds.gen
    try:
        return STATE.nds.heal_party(STATE.nds_party_addr, lambda mv: save_editor._move_pp(gen, mv))
    except Exception:
        _log_ignored()
        return False, "Écriture mémoire impossible"


def give_cheat_item(cheat_key):
    if cheat_key == "heal":
        return heal_party()
    if cheat_key == "exp_share":
        return toggle_exp_all()
    if CURRENT_ENGINE_KEY == "azahar":
        return give_cheat_item_3ds(cheat_key)
    if read_gen3_raw() is not None:
        return give_cheat_item_gen3(cheat_key)
    if STATE is None or STATE.mem is None or STATE.nds is None:
        return False, "Aucun jeu détecté"
    cheat = GEN5_CHEATS.get(cheat_key)
    if not cheat:
        return False, "Triche inconnue"
    return give_cheat_item_nds(cheat)


class State:
    def __init__(self):
        self.mem = None
        self.hack_mode = False
        self.tick = 0
        self.last_signature = ""
        self.last_write_time = 0
        self.last_output_json = None
        self.last_player_entries = []
        self.player_empty_streak = 0
        self.catch_ctx = None
        self.catch_read_t = 0
        self.catch_cache = (None, None)
        self.minimap_game_key = None
        self.minimap_map_key = None
        self.minimap_bundle = None
        self.minimap_pos = None
        self.minimap_pending = None
        self.nds = None
        self.nds_game_key = None
        self.nds_party_addr = None
        self.nds_last_locate = 0.0
        self.nds_lost_since = None
        self.nds_in_battle = False
        self.ctr = None
        self.ctr_game_key = None
        self.ctr_last_detect = 0.0

    def log(self, msg):
        try:
            print(f"[{time.strftime('%H:%M:%S')}] {msg}", flush=True)
        except Exception:
            pass
        if msg.startswith(("[NDS", "Erreur", "[Vitesse", "Boucle", "[State", "[Coop]", "[Shiny x4]")):
            try:
                with open(DETECTION_LOG_PATH, "a", encoding="utf-8") as f:
                    f.write(f"[{time.strftime('%H:%M:%S')}] {msg}\n")
                    big = f.tell() > 2_000_000
                if big:
                    os.replace(DETECTION_LOG_PATH, DETECTION_LOG_PATH + ".old")
            except Exception:
                pass

    def request_redetect(self):
        global _GEN3_LAST_RAW
        with STATE_LOCK:
            _GEN3_LAST_RAW = None
            try:
                os.remove(_bridge_file(GEN3_RAW_PATH))
            except OSError:
                pass
            self.last_output_json = None
            self.last_signature = ""
            self.last_player_entries = []
            self.minimap_game_key = None
            self.minimap_map_key = None
            self.minimap_bundle = None
            self.minimap_pos = None
            self.minimap_pending = None
            self.mem = None
            self.catch_ctx = None
            self.catch_read_t = 0
            self.catch_cache = (None, None)
            self.nds = None
            self.nds_game_key = None
            self.nds_party_addr = None
            self.nds_last_locate = 0.0
            self.nds_lost_since = None
            self.nds_in_battle = False
            if self.ctr is not None:
                self.ctr.close()
            self.ctr = None
            self.ctr_game_key = None
            self.ctr_last_detect = 0.0
    def tick_once_azahar(self):
        if time.time() < azahar_reader.PAUSE["until"]:
            return
        if self.ctr is None:
            self.ctr = azahar_reader.AzaharReader(_azahar_port(), pid=CURRENT_EMULATOR_PROC.pid if CURRENT_EMULATOR_PROC else None)
        now = time.time()
        if self.ctr_game_key is None:
            if now - self.ctr_last_detect < 1.0:
                return
            self.ctr_last_detect = now
            self.ctr_game_key = self.ctr.detect()
            if self.ctr_game_key is None:
                return
            self.log(f"[3DS] {self.ctr_game_key} détecté")
        party = self.ctr.party()
        if party is None:
            self.ctr_game_key = None
            return
        player_entries = []
        for slot, mon in enumerate(party):
            data = engine.get_species_data(mon["species"], engine.GEN6, mon.get("form") or 0)
            if data:
                name, t1, t2 = data
                player_entries.append({"label": str(slot + 1), "mon": mon, "name": name, "t1": t1, "t2": t2})
        opp = self.ctr.opponents(party, now)
        wild = self.ctr.is_wild(opp) if opp else None
        if opp and wild is not True:
            self.ctr.mark_active_foe(opp)
        if len(opp) == 1 and (wild is True or (wild is None and opp[0].get("active"))):
            entries, battle_type = [("Wild", opp[0])], "wild"
        elif wild:
            entries, battle_type = [(str(i + 1), m) for i, m in enumerate(opp)], "wild"
        elif opp:
            entries, battle_type = [(str(i + 1), m) for i, m in enumerate(opp)], "trainer"
        else:
            entries, battle_type = [], None
        if now - getattr(self, "catch_read_t", 0) >= 1.0:
            self.catch_read_t = now
            try:
                self.catch_cache = (self.ctr.balls(), self.ctr.owned())
                shift = self.ctr.clock_shift()
                if shift is not None:
                    ctr_maps.clock_shift[self.ctr_game_key] = shift
            except Exception:
                _log_ignored()
                self.catch_cache = (None, None)
        gen = 7 if self.ctr_game_key in ("POKEMON S", "POKEMON M", "POKEMON US", "POKEMON UM") else 6
        target = _catch_target(entries) if battle_type == "wild" else None
        self._store_catch_ctx(gen, *getattr(self, "catch_cache", (None, None)), player_entries,
                              entries[target][1].get("status") if target is not None else 0)
        self._write_output(self.ctr_game_key, entries, player_entries, battle_type, hack_mode=engine.GEN6)
        if entries and self.minimap_bundle and self.minimap_game_key == self.ctr_game_key:
            return
        pos = self.ctr.position()
        if pos is not None:
            pos = {"x": 0, "y": 0, "mapGroup": 0, "mapNum": pos["zone"]}
        self._update_minimap(self.ctr_game_key, pos,
                             fetch_bundle=lambda key, p: ctr_maps.get_zone_bundle(key, p["mapNum"]))

    def attach_emulator(self):
        if not IS_WIN and (CURRENT_ENGINE_KEY != "melonds" or CURRENT_EMULATOR_PROC is None):
            return False
        pid = _own_melon_pid() if IS_WIN else CURRENT_EMULATOR_PROC.pid
        if TEST_ROMS_DIR and pid is None:
            return False
        mem = NdsMemory("melonDS.exe", pid, require_pid=bool(TEST_ROMS_DIR))
        try:
            mem.attach()
        except NdsEmulatorNotFound:
            return False
        self.mem = mem
        self.log("melonDS détecté.")
        return True

    def tick_once_nds(self):
        if self.nds is not None and self.nds.mem is not self.mem:
            self.nds = None
        if self.nds is None:
            now = time.time()
            if now - self.nds_last_locate < NDS_LOCATE_INTERVAL:
                return self.nds_game_key is not None
            self.nds_last_locate = now
            found = NdsReader.find_main_ram(self.mem)
            if found is None:
                self.nds_game_key = None
                return False
            self.nds_game_key = found[1]
            self.nds = NdsReader.locate(self.mem, found)
            if self.nds is None:
                return True
            where = (f"pointeur de sauvegarde à 0x{self.nds.ptr_addr:08X}" if self.nds.ptr_addr is not None
                     else f"decalage {self.nds.delta:+#x}")
            self.log(f"[NDS] {found[1]} : {where}")

        try:
            snap = self.nds.snapshot()
        except Exception:
            _log_ignored()
            snap = None
        now = time.time()
        if snap is None:
            if self.nds_lost_since is None:
                self.nds_lost_since = now
            elif now - self.nds_lost_since > NDS_LOST_GRACE_S:
                self.log(f"[NDS] données illisibles depuis {NDS_LOST_GRACE_S:.0f}s, nouvelle localisation")
                self.nds = None
                self.nds_party_addr = None
                self.nds_lost_since = None
            return True
        self.nds_lost_since = None
        party_addr, party, opponents, in_battle = snap
        self.nds_party_addr = party_addr

        if in_battle != self.nds_in_battle:
            self.nds_in_battle = in_battle
            self.log("[NDS] début de combat" if in_battle else "[NDS] fin de combat")

        player_entries = []
        for slot, mon in enumerate(party):
            data = engine.get_species_data(mon["species"], self.hack_mode)
            if data:
                name, t1, t2 = data
                player_entries.append({"label": str(slot + 1), "mon": mon, "name": name, "t1": t1, "t2": t2})

        entries = []
        battle_type = None
        if in_battle and opponents:
            wild = self.nds.is_wild(opponents, party_addr)
            if wild is True or (wild is None and len(opponents) == 1 and opponents[0].get("active")
                                and "announced" not in opponents[0]):
                entries = [("Wild", opponents[0])] if len(opponents) == 1 else [(str(i + 1), m) for i, m in enumerate(opponents)]
                battle_type = "wild"
            else:
                entries = [(str(i + 1), m) for i, m in enumerate(opponents)]
                battle_type = "trainer"
        self._trainer_name5(battle_type, opponents, now)

        if now - getattr(self, "catch_read_t", 0) >= 1.0:
            self.catch_read_t = now
            self.catch_cache = self.nds.catch_info(party_addr)
        target = _catch_target(entries) if battle_type == "wild" else None
        self._store_catch_ctx(self.nds.gen, *getattr(self, "catch_cache", (None, None)), player_entries,
                              entries[target][1].get("status") if target is not None else 0)
        loc = self.nds.read_location(party_addr)
        zone = loc["zone"] if loc is not None and self.nds_game_key in ("POKEMON B2", "POKEMON W2") else None
        self.coop_look_ds = self._ds_look(loc, party_addr, now)
        self._write_output(self.nds_game_key, entries, player_entries, battle_type, soul_zone=zone,
                           box_source=(self.nds, party_addr))
        self.game_clock = self.nds.game_clock()
        month = self.game_clock[0] if self.game_clock and self.nds.gen == 5 else None
        chosen = _season5_choice(self.nds_game_key) if self.nds.gen == 5 else None
        if chosen is not None:
            month = chosen + 1
        if loc is not None:
            loc = {"x": loc["x"], "y": loc["y"], "mapGroup": month or 0, "mapNum": loc["zone"]}
        self._update_minimap(self.nds_game_key, loc,
                             fetch_bundle=lambda key, pos: gen5_maps.get_zone_bundle(
                                 key, pos["mapNum"], progress=self.log, scan_dirs=rom_scan_dirs(), month=pos["mapGroup"] or None,
                                 later=MAP_WORKER)
                             if key in gen5_maps.GAMES else gen4_maps.get_zone_bundle(
                                 key, pos["mapNum"], progress=self.log, scan_dirs=rom_scan_dirs(), later=MAP_WORKER))
        return True

    def _ds_look(self, loc, party_addr, now):
        if loc is None:
            return None
        if now - getattr(self, "ds_gender_t", 0) >= 2.0:
            self.ds_gender_t = now
            self.ds_gender = self.nds.player_gender(party_addr)
        steps = self.__dict__.setdefault("ds_steps", [])
        position = (loc["zone"], loc["x"], loc["y"])
        if not steps or steps[-1][1] != position:
            if steps:
                zone, x, y = steps[-1][1]
                dx, dy = position[1] - x, position[2] - y
                if zone == position[0] and 0 < abs(dx) + abs(dy) <= 8:
                    self.ds_face = (3 if dx < 0 else 4) if abs(dx) >= abs(dy) else (2 if dy < 0 else 1)
                else:
                    steps.clear()
            steps.append((now, position))
        while len(steps) > 1 and now - steps[1][0] > 0.6:
            steps.pop(0)
        gait = 0
        if len(steps) > 1 and now - steps[-1][0] < 0.4:
            moved = sum(abs(b[1][1] - a[1][1]) + abs(b[1][2] - a[1][2]) for a, b in zip(steps, steps[1:]))
            rate = moved / max(0.15, steps[-1][0] - steps[0][0])
            gait = 2 if rate >= 10.5 else 1 if rate >= 5.5 else 0
        gender = getattr(self, "ds_gender", None)
        return (2 if gender == 1 else 1, getattr(self, "ds_face", 1), gait)

    def _trainer_name5(self, battle_type, opponents, now):
        if battle_type != "trainer" or self.nds.gen != 5:
            self.hist_trainer, self.tr5_try = None, 0
            return
        if getattr(self, "hist_trainer", None) or now - getattr(self, "tr5_try", 0) < 2:
            return
        self.tr5_try = now
        try:
            self.hist_trainer = gen5_maps.trainer_lookup(self.nds_game_key, self.nds.trainer_candidates(),
                                                         [m["species"] for m in opponents if m])
        except Exception as e:
            self.log(f"[Dresseur] {e!r}")

    def tick_once_gen3_lua(self, raw):
        player_entries = []
        for i, raw_mon in enumerate(raw.get("player", [])):
            mon = gen3_engine.finalize_gen3_mon(raw_mon)
            data = engine.get_species_data(mon["species"], self.hack_mode)
            if data:
                name, t1, t2 = data
                player_entries.append({"label": str(i + 1), "mon": mon, "name": name, "t1": t1, "t2": t2})

        entries = []
        battle_type = None
        enemy_raw = raw.get("enemy") or []
        if enemy_raw:
            battle_type = "trainer" if raw.get("trainer") is True else "wild"
            foes = []
            for r in enemy_raw:
                mon = gen3_engine.finalize_gen3_mon(r)
                mon["active"] = r.get("active") is True
                if r.get("announced") is True:
                    mon["announced"] = True
                foes.append(mon)
            if battle_type == "trainer":
                entries = [(str(i + 1), m) for i, m in enumerate(foes)]
            else:
                entries.append(("Wild", foes[0]))

        self._set_catch_ctx(3, raw, 98, 386, player_entries, enemy_raw)
        active_key = gen3_game_key_from_code(raw.get("game")) or "EMERALD"
        self.coop_look = raw.get("look")
        try:
            self.hist_foes = [gen3_engine.finalize_gen3_mon(m) for m in enemy_raw]
        except Exception:
            _log_ignored()
            self.hist_foes = None
        self._write_output(active_key, entries, player_entries, battle_type)
        self.hist_foes = None
        self._update_minimap(active_key, raw.get("pos"))

    def _set_catch_ctx(self, gen, raw, hexlen, maxdex, player_entries, enemy_raw):
        owned = None
        hx = raw.get("owned")
        if isinstance(hx, str) and len(hx) == hexlen:
            try:
                bits = bytes.fromhex(hx)
                owned = {n for n in range(1, maxdex + 1) if bits[(n - 1) >> 3] >> ((n - 1) & 7) & 1}
            except ValueError:
                owned = None
            sp = {pe["mon"]["species"] for pe in player_entries}
            if owned is not None and sp and 2 * len(sp & owned) < len(sp):
                owned = None
        self.catch_ctx = {"t": time.time(), "gen": gen, "balls": raw.get("balls") if isinstance(raw.get("balls"), list) else None,
                          "owned": owned, "status": (enemy_raw[0].get("status") if enemy_raw else 0) or 0,
                          "fish": raw.get("fish"), "contest": raw.get("contest") is True, "safari": raw.get("safari") is True}

    def _catch_shown(self, ctx, *args):
        odds = self._catch_odds(ctx, *args)
        if odds and not odds["balls"]:
            ref = self._catch_odds({**ctx, "balls": [[5 if ctx["gen"] == 2 else 4, 1]]}, *args)
            return ref and {**ref, "noBall": "unread" if ctx["balls"] is None else "none"}
        return odds

    def _catch_odds(self, ctx, key, foe, player_entries, status):
        status = status if isinstance(status, int) else 0
        gen, rom = ctx["gen"], CURRENT_ROM_PATH
        bundle = self.minimap_bundle or {}
        now = time.localtime()
        turns, active = TRACKER.fight(foe.get("ability") == PRESSURE, any(pe["mon"].get("ability") == PRESSURE for pe in player_entries))
        mine = [pe["mon"] for pe in player_entries]
        lead = next((m for m in mine if active and tracker.mon_key(m) == active), None) or next((m for m in mine if (m.get("hpCur") or 0) > 0), None)
        species, level = foe["species"], foe.get("level") or 1
        hp, hpmax = foe.get("hpCur") or 0, foe.get("hpMax") or 0

        def gender(m):
            if gen == 2:
                return capture.gen2_gender(rom, m["species"], m.get("ivs"))
            if gen >= 6:
                return m.get("gender")
            info = capture.modern_species(rom, key, m["species"]) if gen > 3 else None
            return capture.pid_gender(m.get("pid"), info[4]) if info else None

        env = {"turns": turns, "level": level, "gender": gender(foe), "form": foe.get("form") or 0,
               "lead": {"species": lead["species"], "level": lead.get("level"), "gender": gender(lead)} if lead else None}
        if gen == 2:
            env.update(fish=ctx.get("fish"), contest=ctx.get("contest"))
            return capture.gen2_odds(rom, species, hp, hpmax, status, ctx["balls"], env)
        if gen == 3:
            env.update(underwater=bundle.get("underwater"), safari=ctx.get("safari"))
            return capture.gen3_odds(rom, species, level, hp, hpmax, status, ctx["balls"], ctx["owned"], env)
        enc = bundle.get("encounters")
        if bundle.get("gen4Raw"):
            enc = gen4_maps.build_encounters(key, bundle["gen4Raw"], _game_hour())
        env.update(met=capture.where_met(species, level, enc), cave=bundle.get("cave"),
                   night=capture.is_night(gen, _game_hour() if gen in (4, 5) else ctr_maps.game_hour(key), _game_month() if gen == 5 else now.tm_mon))
        return capture.modern_odds(gen, rom, key, species, level, hp, hpmax, status, ctx["balls"], ctx["owned"], env)

    def _store_catch_ctx(self, gen, balls, owned, player_entries, status):
        sp = {pe["mon"]["species"] for pe in player_entries}
        if owned is not None and sp and 2 * len(sp & owned) < len(sp):
            owned = None
        self.catch_ctx = {"t": time.time(), "gen": gen, "balls": balls if isinstance(balls, list) else None,
                          "owned": owned, "status": status or 0}

    def tick_once_gen2(self, raw):
        player_entries = []
        for i, r in enumerate(raw.get("player") or []):
            mon = finalize_gen2_mon(r)
            data = engine.get_species_data(mon["species"], self.hack_mode)
            if data:
                name, t1, t2 = data
                player_entries.append({"label": str(i + 1), "mon": mon, "name": name, "t1": t1, "t2": t2})
        enemy = [finalize_gen2_mon(r) for r in raw.get("enemy") or []]
        kind = raw.get("battle") if enemy else None
        if kind == "trainer":
            entries = [(str(i + 1), m) for i, m in enumerate(enemy)]
        elif kind:
            entries, kind = [("Wild", enemy[0])], "wild"
        else:
            entries = []
        key = gen3_game_key_from_code(raw.get("game")) or "CRYSTAL"
        self.coop_look = raw.get("look")
        self._set_catch_ctx(2, raw, 64, 251, player_entries, raw.get("enemy") or [])
        self._write_output(key, entries, player_entries, kind)
        tod = raw.get("tod")
        tod = {0: 0, 1: 1, 2: 2}.get(tod, 1)
        if tod != getattr(self, "gen2_tod", None):
            self.gen2_tod = tod
            if self.minimap_game_key == key:
                self.minimap_map_key = None
        names = lambda sp: (engine.get_species_data(sp, False) or (f"#{sp}",))[0]
        self._update_minimap(key, raw.get("pos"), fetch_bundle=lambda k, pos: gen2_maps.get_map_bundle(
            gen2_rom_for(k), pos["mapGroup"], pos["mapNum"], tod, names))

    def _update_minimap(self, game_key, pos, fetch_bundle=None):
        if pos is None:
            self.minimap_pos = None
            self.minimap_pending = None
            return
        if game_key != self.minimap_game_key:
            self.minimap_game_key = game_key
            self.minimap_map_key = None
            self.minimap_bundle = None
        map_key = (pos["mapGroup"], pos["mapNum"])

        candidate = (pos["x"], pos["y"], map_key)
        if candidate != self.minimap_pending:
            self.minimap_pending = candidate
            return
        if map_key == self.minimap_map_key and self.minimap_bundle:
            w = self.minimap_bundle.get("width")
            h = self.minimap_bundle.get("height")
            ox = self.minimap_bundle.get("originX", 0)
            oy = self.minimap_bundle.get("originY", 0)
            if w and h and not (0 <= pos["x"] - ox < w and 0 <= pos["y"] - oy < h):
                return
        self.minimap_pos = pos
        if map_key == self.minimap_map_key:
            return
        self.minimap_map_key = map_key
        try:
            if fetch_bundle is not None:
                self.minimap_bundle = fetch_bundle(game_key, pos)
            else:
                self.minimap_bundle = gen3_maps.get_map_bundle(game_key, pos["mapGroup"], pos["mapNum"], progress=self.log,
                                                               scan_dirs=rom_scan_dirs(), later=MAP_WORKER)
        except Exception as e:
            self.log(f"Erreur rendu minimap: {e}")
            self.minimap_bundle = None

    def _write_output(self, active_key, entries, player_entries, battle_type, hack_mode=None, *, soul_zone=None, box_source=None):
        if battle_type and not getattr(self, "cur_battle", None):
            self.battle_marker = object()
        self.cur_battle, self.cur_battle_t, self.cur_battle_proc = battle_type, time.time(), CURRENT_EMULATOR_PROC
        hack_mode = self.hack_mode if hack_mode is None else hack_mode
        player_entries = [pe for pe in player_entries if (pe["mon"]["hpMax"] or 0) > 1]
        visible = _visible_foes(entries, battle_type)
        try:
            b = self.minimap_bundle or {}
            soul = _COOP_SOUL_LINK
            field_visible = bool(soul and soul[0] is CURRENT_EMULATOR_PROC and soul[1].field_visible)
            TRACKER.update(CURRENT_ROM_PATH, entries, player_entries, battle_type, b.get("displayName") or b.get("name"), active_key,
                           getattr(self, "hist_foes", None), getattr(self, "hist_trainer", None) if battle_type == "trainer" else None,
                           visible=visible, soul_zone=soul_zone if soul_zone is not None else _soul_area(b),
                           soul_field=field_visible, box_source=box_source,
                           soul_label=(b.get("displayName") if b.get("name") == f"G5_ZONE_{soul_zone}" else None)
                           if soul_zone is not None else b.get("displayName"))
        except Exception as e:
            self.log(f"[Journal] {e!r}")

        if player_entries:
            self.last_player_entries = player_entries
            self.player_empty_streak = 0
        else:
            self.player_empty_streak += 1
            if self.player_empty_streak < PLAYER_EMPTY_STREAK_TO_CLEAR:
                player_entries = self.last_player_entries
            else:
                self.last_player_entries = []

        me = TRACKER.fight()[1] if battle_type else None
        foes_in, mine_in = _active_slots(visible, player_entries, battle_type, me)
        seen = TRACKER.seen_foes() if battle_type == "trainer" else []
        bench = [(label, m) for label, m in entries if tracker.mon_key(m) in seen and not any(m is v for _, v in visible)]
        unseen = max(0, min(len(entries), 6) - len(visible) - len(bench))
        entries = visible
        signature = ",".join(f'{l}:{m["species"]}:{m.get("hpCur")}:{m.get("status")}' for l, m in entries) + f"|{(self.catch_ctx or {}).get('status')}|{(self.catch_ctx or {}).get('balls')}|" + ",".join(f'{pe["mon"]["species"]}:{pe["mon"].get("hpCur")}:{pe["mon"].get("status")}' for pe in player_entries)

        if battle_type and active_key in ("POKEMON B2", "POKEMON W2"):
            signature += repr([(item["mon"].get("moves"), item["mon"].get("pp")) for item in player_entries])
        signature += f"|{active_key}|{battle_type}|{TRACKER.fight() if battle_type == 'wild' else None}|{(self.minimap_bundle or {}).get('name')}"

        signature += repr((foes_in, mine_in, unseen, [(m["species"], m.get("hpCur")) for _, m in bench],
                           [(e["mon"]["species"], e["mon"].get("hpCur"), e["mon"].get("status")) for e in player_entries]))

        now = time.time()
        if signature != self.last_signature or (now - self.last_write_time) >= HEARTBEAT_INTERVAL:
            self.last_write_time = now
            self.tick += 1
            mons_json = [engine.serialize_mon(label, mon, hack_mode, player_entries) for label, mon in entries]
            ctx = self.catch_ctx
            targets = _catch_targets(entries) if battle_type == "wild" else []
            for target in targets:
                if mons_json[target] and ctx and now - ctx["t"] < 3:
                    foe = entries[target][1]
                    status = ctx["status"] if len(targets) == 1 else foe.get("rawStatus", foe.get("status"))
                    try:
                        mons_json[target]["catch"] = self._catch_shown(ctx, active_key, foe, player_entries, status)
                    except Exception as e:
                        self.log(f"[Capture] {e!r}")
            player_json = [engine.serialize_mon(pe["label"], pe["mon"], hack_mode, None) for pe in player_entries]
            for rows, inside in ((mons_json, foes_in), (player_json, mine_in)):
                for i in inside:
                    if rows[i]:
                        rows[i]["active"] = True
            data = {
                "game": active_key,
                "romFiche": os.path.basename(ROM_SIDE_PATH) if ROM_SIDE_PATH else None,
                "updated": int(time.time()),
                "tick": self.tick,
                "battleType": battle_type,
                "mons": [m for m in mons_json if m],
                "playerMons": [m for m in player_json if m],
                "foeBench": [m for m in (engine.serialize_mon(label, mon, hack_mode, None) for label, mon in bench) if m],
                "foeUnseen": unseen,
                "gameRatio": round(_game_ratio(active_key), 4),
            }
            self.last_output_json = json.dumps(data, ensure_ascii=False).encode("utf-8")

        self.last_signature = signature


PRESSURE = "Pression"
SHINY_ATK_DV = {2, 3, 6, 7, 10, 11, 14, 15}


def _game_clock():
    c = getattr(STATE, "game_clock", None) if STATE and CURRENT_ENGINE_KEY == "melonds" else None
    return c if c else (time.localtime().tm_mon, time.localtime().tm_hour)


def _game_hour():
    return _game_clock()[1]


SEASON5_PATH = os.path.join(BASE_DIR, "saison5.json")
_SEASON5_CACHE = None
_SEASON5_LOCK = threading.RLock()


def _season5_choices():
    global _SEASON5_CACHE
    with _SEASON5_LOCK:
        if _SEASON5_CACHE is None:
            try:
                with open(SEASON5_PATH, encoding="utf-8") as f:
                    data = json.load(f)
                _SEASON5_CACHE = data if isinstance(data, dict) else {}
            except (OSError, ValueError):
                _SEASON5_CACHE = {}
        return dict(_SEASON5_CACHE)


def _season5_choice(game_key):
    value = _season5_choices().get(game_key)
    return value if type(value) is int and 0 <= value <= 3 else None


def _set_season5(game_key, season):
    global _SEASON5_CACHE
    with _SEASON5_LOCK:
        data = _season5_choices()
        if season is None:
            data.pop(game_key, None)
        else:
            data[game_key] = season
        tmp = SEASON5_PATH + ".tmp"
        with open(tmp, "w", encoding="utf-8") as f:
            json.dump(data, f)
        os.replace(tmp, SEASON5_PATH)
        _SEASON5_CACHE = data


def _game_month():
    return _game_clock()[0]


_DS_RATIO = [None, 0, 2 / 3]


def _ds_ratio(settings):
    found = melon_screens.screen_matrices(100000, 384, settings)
    if found is None:
        return {2: 8 / 3, 3: 2.0}.get(settings.get("ScreenLayout", 0), 2 / 3)
    rects = [melon_screens.matrix_rect(m) for m in found if m is not None]
    return (max(r[0] + r[2] for r in rects) - min(r[0] for r in rects)) / 384


def _game_ratio(game_key):
    if CURRENT_ENGINE_KEY == "azahar":
        return 5 / 6
    if CURRENT_ENGINE_KEY != "melonds":
        return 10 / 9 if game_key in ("GOLD", "SILVER", "CRYSTAL") else 1.5
    kept = shiny4.kept()
    if kept and kept.get("ratio") and kept["proc"] is CURRENT_EMULATOR_PROC:
        return kept["ratio"]
    try:
        path = os.path.join(os.path.dirname(CURRENT_EMULATOR_PROC.args[0]), "melonDS.toml")
        stamp = os.stat(path).st_mtime_ns
        if _DS_RATIO[:2] != [path, stamp]:
            with open(path, "rb") as file:
                settings = tomllib.load(file).get("Instance0", {}).get("Window0", {})
            _DS_RATIO[:] = path, stamp, _ds_ratio(settings)
    except (AttributeError, IndexError, TypeError, ValueError, OSError):
        pass
    return _DS_RATIO[2]


def _active_slots(visible, player_entries, battle_type, me):
    if not battle_type:
        return set(), set()
    alive = [(i, m) for i, (_, m) in enumerate(visible) if (m.get("hpCur") or 0) > 0]
    mine = [(i, e["mon"]) for i, e in enumerate(player_entries) if (e["mon"].get("hpCur") or 0) > 0]
    foes = {i for i, m in alive if m.get("active")} or {i for i, _ in alive}
    return foes, {i for i, m in mine if m.get("active")} or {i for i, m in mine if me is not None and tracker.mon_key(m) == me}


def _visible_foes(entries, battle_type):
    alive = [(label, mon) for label, mon in entries if not (mon.get("hpMax") and (mon.get("hpCur") or 0) <= 0)]
    if battle_type == "trainer":
        return [(label, mon) for label, mon in alive if mon.get("announced", mon.get("active")) is True]
    return alive if len(entries) > 1 and alive else entries


def _catch_targets(entries):
    if len(entries) == 1:
        return [0]
    return [i for i, (_, m) in enumerate(entries) if (m.get("hpCur") or 0) > 0]


def _catch_target(entries):
    if len(entries) == 1:
        return 0
    alive = [i for i, (_, m) in enumerate(entries) if (m.get("hpCur") or 0) > 0]
    return alive[0] if len(alive) == 1 else None


def finalize_gen2_mon(r):
    dv = r.get("dv") or {}
    atk, df, spe, spc = (int(dv.get(k, 0)) for k in ("atk", "def", "spe", "spc"))
    hp = (atk & 1) << 3 | (df & 1) << 2 | (spe & 1) << 1 | (spc & 1)
    return {"species": r["species"], "hpCur": r["hpCur"], "hpMax": r["hpMax"], "level": r["level"],
            "ability": None, "nature": None, "pid": None,
            "ivs": {"hp": hp, "atk": atk, "def": df, "spa": spc, "spd": spc, "spe": spe, "dv": True}, "active": r.get("active") is True,
            "shiny": df == 10 and spe == 10 and spc == 10 and atk in SHINY_ATK_DV,
            "rawStatus": r.get("status") or 0, "moves": r.get("moves"), "pp": r.get("pp"), "stages": r.get("stages")}


def _ui_assets_loop(state):
    last_shot = 0.0
    while True:
        time.sleep(5)
        if not IS_WIN or time.time() - last_shot < 20:
            continue
        hwnd, rom = CURRENT_CANVAS_HWND, CURRENT_ROM_PATH
        if not hwnd or not rom or not state.last_player_entries:
            continue
        try:
            if not ctypes.windll.user32.IsWindowVisible(hwnd):
                continue
            img = ui_backgrounds.capture_hwnd(hwnd)
            data = ui_backgrounds.screen_png(img, CURRENT_ENGINE_KEY) if img is not None else None
            if data:
                out = ui_backgrounds.screen_path(BASE_DIR, rom)
                os.makedirs(os.path.dirname(out), exist_ok=True)
                with open(out + ".tmp", "wb") as f:
                    f.write(data)
                os.replace(out + ".tmp", out)
                last_shot = time.time()
        except Exception as e:
            state.log(f"[Capture] {e!r}")
            last_shot = time.time()


def state_shot_path(rom):
    return ui_backgrounds.screen_path(BASE_DIR, rom)[:-4] + "_state1.png"


def _state_shot_loop(state):
    seen, cache = {}, {}
    while True:
        time.sleep(0.4)
        engine_key, rom, hwnd = CURRENT_ENGINE_KEY, CURRENT_ROM_PATH, CURRENT_CANVAS_HWND
        proc = CURRENT_EMULATOR_PROC
        if not IS_WIN or engine_key not in ("melonds", "azahar") or not rom or not hwnd or proc is None or proc.poll() is not None:
            continue
        key = (engine_key, rom)
        try:
            if key not in cache:
                cache[key] = state1_path(engine_key, rom)
            st = cache[key]
            t = os.path.getmtime(st) if st and os.path.isfile(st) else None
        except Exception:
            _log_ignored()
            continue
        if key not in seen:
            seen[key] = t
            continue
        if t is None or t == seen[key]:
            continue
        seen[key] = t
        try:
            img = ui_backgrounds.capture_hwnd(hwnd)
            data = ui_backgrounds.screen_png(img, engine_key) if img is not None else None
            if data:
                out = state_shot_path(rom)
                os.makedirs(os.path.dirname(out), exist_ok=True)
                with open(out + ".tmp", "wb") as f:
                    f.write(data)
                os.replace(out + ".tmp", out)
        except Exception as e:
            state.log(f"[Capture state] {e!r}")


STATE_LOCK = threading.RLock()

def poll_loop(state):
    while True:
        delay = POLL_INTERVAL
        t_iter = time.time()
        try:
            with STATE_LOCK:
                keep_emulator_speed()
                gen3_raw = read_gen3_raw()
                if gen3_raw is not None and gen3_raw.get("gen") == 2:
                    state.tick_once_gen2(gen3_raw)
                elif gen3_raw is not None:
                    state.tick_once_gen3_lua(gen3_raw)
                elif CURRENT_ENGINE_KEY == "azahar" and CURRENT_EMULATOR_PROC is not None and CURRENT_EMULATOR_PROC.poll() is None:
                    state.tick_once_azahar()
                elif (state.mem is not None and state.mem.process_alive() and _same_melon(state.mem)) or state.attach_emulator():
                    if not state.tick_once_nds():
                        delay = NDS_LOCATE_INTERVAL
                else:
                    state.mem = None
                    delay = 0.5
        except Exception as e:
            alive = False
            try:
                alive = state.mem is not None and state.mem.process_alive()
            except Exception:
                _log_ignored()
            state.log(f"Erreur boucle principale ({'émulateur toujours actif' if alive else 'émulateur fermé'}): {e!r}")
            if not alive:
                state.mem = None
            delay = POLL_INTERVAL if alive else 2
        _refresh_mgba_input_lock()
        took = time.time() - t_iter
        if took > 3:
            state.log(f"Boucle principale lente : {took:.1f} s (vitesse x{CURRENT_SPEED})")
        time.sleep(delay)


STATE = None
SOCIAL = SocialClient()
CRASHES = crash_report.Reporter(BASE_DIR, SOCIAL, lambda: APP_VERSION)


class Handler(http.server.SimpleHTTPRequestHandler):
    def __init__(self, *args, **kwargs):
        super().__init__(*args, directory=BASE_DIR, **kwargs)

    def translate_path(self, path):
        p = super().translate_path(path)
        if not os.path.exists(p) and paths.BUNDLED:
            rel = os.path.relpath(p, self.directory)
            if not rel.startswith(".."):
                return os.path.join(paths.RES_DIR, rel)
        return p

    def _local(self):
        hosts = (f"localhost:{PORT}", f"127.0.0.1:{PORT}")
        origin = self.headers.get("Origin")
        site = self.headers.get("Sec-Fetch-Site")
        if (self.headers.get("Host", "") in hosts and (origin is None or origin in tuple("http://" + h for h in hosts))
                and site in (None, "same-origin", "none")):
            return True
        self.send_response(403)
        self.send_header("Content-Length", "0")
        self.end_headers()
        return False

    def end_headers(self):
        self.send_header("X-Frame-Options", "DENY")
        self.send_header("Content-Security-Policy", "frame-ancestors 'none'")
        self.send_header("X-Content-Type-Options", "nosniff")
        super().end_headers()

    def _send_png(self, path):
        try:
            with open(path, "rb") as f:
                body = f.read()
        except OSError:
            self.send_error(404)
            return
        self.send_response(200)
        self.send_header("Content-Type", "image/png")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(body)

    def _send_json(self, obj):
        body = json.dumps(obj).encode("utf-8")
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def _guarded(self, fn):
        if not self._local():
            return
        try:
            fn()
        except (BrokenPipeError, ConnectionResetError, ConnectionAbortedError):
            pass
        except Exception as e:
            print(f"Erreur {self.command} {self.path.split('?')[0]} : {e!r}")
            try:
                body = json.dumps({"ok": False, "error": "Requête invalide"}).encode("utf-8")
                self.send_response(500)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)
            except Exception:
                _log_ignored()

    def do_GET(self):
        self._guarded(self._get)

    def _get(self):
        if self.path == "/api/crash-setting":
            self._send_json({"ok": True, "enabled": CRASHES.enabled})
            return
        if self.path.split("?")[0] == "/pokemon_battle_data.json":
            body = (STATE.last_output_json if STATE and STATE.last_output_json is not None
                    else b'{"game":null,"tick":0,"battleType":null,"mons":[],"playerMons":[]}')
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
            return
        if self.path == "/api/emulators":
            self._send_json({
                "embed": IS_WIN,
                "engines": [{"key": k, "label": v["label"], "romExt": v["rom_ext"], "romExts": v.get("rom_exts", [v["rom_ext"]])} for k, v in EMULATOR_BUNDLES.items()],
            })
            return
        if self.path.startswith("/api/roms"):
            from urllib.parse import urlparse, parse_qs
            qs = parse_qs(urlparse(self.path).query)
            engine_key = (qs.get("engine") or [""])[0]
            if (qs.get("rescan") or [""])[0] == "1":
                ROM_INDEX.start(force=True)
            found = ROM_INDEX.roms(engine_key) if engine_key in EMULATOR_BUNDLES else []
            self._send_json({"roms": [r["path"] for r in found], "found": found, "scanning": ROM_INDEX.scanning})
            return
        if self.path.startswith("/api/state1"):
            from urllib.parse import urlparse, parse_qs
            qs = parse_qs(urlparse(self.path).query)
            st = _state1_for_resume((qs.get("engine") or [""])[0], (qs.get("rom") or [""])[0])
            self._send_json({"exists": bool(st)})
            return
        if self.path.startswith("/api/battles"):
            from urllib.parse import urlparse, parse_qs
            rom = (parse_qs(urlparse(self.path).query).get("rom") or [""])[0] or CURRENT_ROM_PATH
            bs = TRACKER.battles(rom) if rom else []
            if (parse_qs(urlparse(self.path).query).get("count") or [""])[0]:
                self._send_json({"n": len(bs or [])})
                return
            self._send_json({"battles": bs, "live": rom == CURRENT_ROM_PATH})
            return
        if self.path.startswith("/api/journal"):
            from urllib.parse import urlparse, parse_qs
            rom = (parse_qs(urlparse(self.path).query).get("rom") or [""])[0] or CURRENT_ROM_PATH
            self._send_json({"journal": TRACKER.get(rom) if rom else None})
            return
        if self.path.startswith("/api/state-screen"):
            from urllib.parse import urlparse, parse_qs
            qs = parse_qs(urlparse(self.path).query)
            engine_key, rom = (qs.get("engine") or [""])[0], (qs.get("rom") or [""])[0]
            st = state1_path(engine_key, rom) if engine_key and rom else None
            if not st or not os.path.isfile(st):
                self.send_error(404)
                return
            try:
                with open(st, "rb") as f:
                    if f.read(4) == b"\x89PNG":
                        self._send_png(st)
                        return
            except OSError:
                pass
            shot = state_shot_path(rom)
            try:
                if os.path.getmtime(shot) + 5 >= os.path.getmtime(st):
                    ui_backgrounds.recrop_file(shot, engine_key)
                    self._send_png(shot)
                    return
            except OSError:
                pass
            self.send_error(404)
            return
        if self.path.startswith("/api/last-screen"):
            from urllib.parse import urlparse, parse_qs
            qs = parse_qs(urlparse(self.path).query)
            rom, engine_key = (qs.get("rom") or [""])[0], (qs.get("engine") or [""])[0]
            if not rom:
                self.send_error(404)
                return
            shot = ui_backgrounds.screen_path(BASE_DIR, rom)
            ui_backgrounds.recrop_file(shot, engine_key or None)
            self._send_png(shot)
            return
        if self.path == "/api/rom-fiche":
            side = ROM_SIDE_PATH
            if not side or not os.path.isfile(side):
                self._send_json({"ok": False})
                return
            with open(side, "rb") as f:
                body = f.read()
            self.send_response(200)
            self.send_header("Content-Type", "application/json; charset=utf-8")
            self.send_header("Content-Length", str(len(body)))
            self.send_header("Cache-Control", "no-store")
            self.end_headers()
            self.wfile.write(body)
            return
        if self.path == "/api/saves":
            self._send_json({"saves": save_files()})
            return
        if self.path == "/api/rando-roms":
            self._send_json({"roms": rando_roms()})
            return
        if self.path == "/api/shiny4-status":
            self._send_json(shiny4_status())
            return
        if self.path == "/api/shiny-roms":
            self._send_json({"roms": shiny_roms()})
            return
        if self.path == "/api/created-roms":
            self._send_json({"roms": created_roms()})
            return
        if self.path == "/api/update-progress":
            self._send_json(dict(updater.PROGRESS))
            return
        if self.path.startswith("/api/check-update"):
            self._send_json({"ok": True, "version": APP_VERSION, "configured": bool(UPDATE_REPO)}
                            if "local=1" in self.path else check_update())
            return
        if self.path == "/api/embedded-menu":
            self._send_json({"menu": get_embedded_menu()})
            return
        if self.path == "/api/cheats":
            available = []
            gen3_raw = read_gen3_raw()
            if CURRENT_ENGINE_KEY == "azahar":
                if STATE and STATE.ctr and STATE.ctr_game_key:
                    available = [{"key": k, "label": GEN5_CHEATS[k]["label"]} for k in STATE.ctr.cheats() + ["heal"]]
            elif gen3_raw is not None:
                if gen3_game_key_from_code(gen3_raw.get("game")):
                    available = [{"key": k, "label": v} for k, v in GEN3_CHEATS.items()]
            elif STATE and STATE.mem and STATE.nds_game_key in GAMES:
                game = GAMES[STATE.nds_game_key]
                has_money = "money" in game.get("live_offsets", {}) or "money" in game.get("addrs", {})
                has_repel = "repel" in game.get("live_offsets", {}) or "repel" in game.get("addrs", {})
                available = [{"key": k, "label": v["label"]} for k, v in GEN5_CHEATS.items()
                             if (not v.get("money") or has_money) and (not v.get("repel") or has_repel)]
            for c in available:
                if c["key"] == "exp_share":
                    c["on"] = exp_all_on()
            if _in_battle():
                for c in available:
                    if c["key"] == "heal":
                        c["off"] = True
            self._send_json({"cheats": available})
            return
        if self.path == "/api/detect-status":
            gen3_raw = read_gen3_raw()
            if gen3_raw is not None:
                key = gen3_game_key_from_code(gen3_raw.get("game"))
                self._send_json({"detected": key is not None and bool(gen3_raw.get("player")), "game": key})
                return
            if STATE and STATE.ctr_game_key and CURRENT_ENGINE_KEY == "azahar":
                self._send_json({"detected": bool(STATE.last_player_entries), "game": STATE.ctr_game_key})
                return
            nds = STATE.nds if STATE and STATE.mem else None
            self._send_json({"detected": nds is not None, "game": nds.key if nds else None})
            return
        if self.path == "/api/azahar-install":
            st = azahar_setup.status()
            st["installed"] = azahar_setup.installed(AZAHAR_DIR)
            self._send_json(st)
            return
        if self.path == "/api/volume":
            vol = _emulator_audio_session() or _shiny4_audio_session()
            if vol is None:
                self._send_json({"available": False, "volume": None, "muted": None})
                return
            try:
                self._send_json({
                    "available": True,
                    "volume": round(vol.GetMasterVolume() * 100),
                    "muted": bool(vol.GetMute()),
                })
            except Exception:
                _log_ignored()
                self._send_json({"available": False, "volume": None, "muted": None})
            return
        if self.path == "/api/fast-forward":
            self._send_json({"available": _speed_available(), "speed": CURRENT_SPEED, "speeds": list(SPEED_STEPS), "fps": emulator_fps(),
                             "autoReset": _take_auto_reset()})
            return
        if self.path == "/api/minimap":
            source, pos = (STATE.minimap_bundle, STATE.minimap_pos) if STATE else (None, None)
            if source and pos:
                bundle = dict(source)
                if bundle.pop("pending", False):
                    bundle["name"] += "_"
                bundle["playerX"] = pos["x"]
                bundle["playerY"] = pos["y"]
                hack_mode = STATE.hack_mode
                partners = _generic_coop_partners()
                if partners is not None:
                    ox, oy = bundle.get("originX", 0), bundle.get("originY", 0)
                    bundle["partners"] = [{**p, "x": None, "y": None} if "dotX" in bundle or p["x"] is None
                                          else {**p, "x": p["x"] - ox, "y": p["y"] - oy} for p in partners]
                if "originX" in bundle:
                    bundle["playerX"] -= bundle.pop("originX")
                    bundle["playerY"] -= bundle.pop("originY")
                if "dotX" in bundle:
                    bundle["playerX"] = bundle.pop("dotX")
                    bundle["playerY"] = bundle.pop("dotY")
                if "season" in bundle and STATE.nds_game_key in gen5_maps.GAMES:
                    bundle["seasonChosen"] = _season5_choice(STATE.nds_game_key) is not None
                bundle.pop("soulArea", None)
                if "gen4Game" in bundle:
                    hour = _game_hour()
                    bundle["encounters"] = gen4_maps.build_encounters(bundle.pop("gen4Game"), bundle.pop("gen4Raw"), hour)
                    bundle["timeOfDay"] = gen4_maps.TIME_OF_DAY_LABELS[gen4_maps.time_of_day(hour)]
                enc = bundle.get("encounters")
                if enc:
                    bundle["encounters"] = {
                        cat: [_enrich_encounter(mon, hack_mode) for mon in mons]
                        for cat, mons in enc.items()
                    }
                    ctx = STATE.catch_ctx
                    if ctx and ctx.get("owned") is not None and time.time() - ctx["t"] < 5:
                        sp = {m.get("species") for mons in bundle["encounters"].values() for m in mons}
                        bundle["owned"] = sorted(x for x in sp if x in ctx["owned"])
                        bundle["ownedTotal"] = len(sp)
                self._send_json(bundle)
            else:
                self._send_json({})
            return
        super().do_GET()

    def _read_json_body(self):
        try:
            length = int(self.headers.get("Content-Length", 0) or 0)
        except ValueError:
            return {}
        if not 0 <= length <= 32 << 20:
            return {}
        body = self.rfile.read(length) if length else b""
        try:
            data = json.loads(body.decode("utf-8")) if body else {}
            return data if isinstance(data, dict) else {}
        except Exception:
            _log_ignored()
            return {}

    def do_HEAD(self):
        if self._local():
            super().do_HEAD()

    def list_directory(self, path):
        self.send_error(404)

    def do_POST(self):
        self._guarded(self._post)

    def _battle_feed(self, data):
        if data.get("session") is None:
            try:
                viewer = _open_solo_viewer(data.get("peer"))
            except (SocialError, OSError):
                self.send_error(404)
                return
            self._stream_viewer(viewer, lambda: False)
            return
        spectator = _COOP_SPECTATOR
        if (spectator is None or spectator.process is not CURRENT_EMULATOR_PROC or _COOP_HUNT is not None
                or data.get("session") != spectator.session):
            self.send_error(404)
            return
        try:
            viewer = spectator.open_viewer(data.get("peer"), data.get("order"))
        except SocialError:
            self.send_error(404)
            return
        self._stream_viewer(viewer, lambda: spectator.closed)

    def _stream_viewer(self, viewer, stopped):
        try:
            self.close_connection = True
            self.connection.settimeout(1.0)
            self.send_response(200)
            self.send_header("Content-Type", "application/octet-stream")
            self.send_header("Cache-Control", "no-store")
            self.send_header("Connection", "close")
            self.end_headers()
            sequence = -1
            while not stopped():
                sequence, frame, ended = viewer.pull(sequence)
                if ended:
                    self.wfile.write(b"\xff\xff\xff\xff")
                    break
                self.wfile.write(struct.pack("!I", len(frame) if frame else 0) + (frame or b""))
        except (ConnectionError, OSError):
            pass
        finally:
            viewer.close()

    def _post(self):
        if self.path in ("/api/crash-setting", "/api/crash"):
            setting = self.path == "/api/crash-setting"
            if (self.headers.get_content_type() != "application/json"
                    or not 0 < int(self.headers.get("Content-Length", 0)) <= (128 if setting else 65536)):
                self.send_error(400)
                return
            data = self._read_json_body()
            if setting:
                try:
                    CRASHES.set_enabled(data.get("enabled"))
                except (ValueError, OSError):
                    self._send_json({"ok": False, "enabled": CRASHES.enabled})
                    return
                self._send_json({"ok": True, "enabled": CRASHES.enabled})
            elif data.get("kind") == "js" and all(isinstance(data.get(k), str) for k in ("message", "stack")):
                CRASHES.submit("js", data["message"], data["stack"])
                self._send_json({"ok": True})
            else:
                self.send_error(400)
            return
        if self.path == "/api/season5":
            data = self._read_json_body()
            season = data.get("season") if isinstance(data, dict) else None
            key = STATE.nds_game_key if STATE else None
            if key not in gen5_maps.GAMES or not (season is None or (type(season) is int and 0 <= season <= 3)):
                self._send_json({"ok": False})
                return
            _set_season5(key, season)
            STATE.minimap_map_key = None
            self._send_json({"ok": True})
            return
        if self.path == "/api/coop/battle-video":
            if (self.headers.get_content_type() != "application/json"
                    or not 0 < int(self.headers.get("Content-Length", 0)) <= 8192):
                self.send_error(400)
                return
            self._battle_feed(self._read_json_body())
            return
        if self.path == "/api/coop":
            if (self.headers.get_content_type() != "application/json"
                    or not 0 < int(self.headers.get("Content-Length", 0)) <= 8192):
                self.send_error(400)
                return
            data = self._read_json_body()
            try:
                result = {"ok": True, **white2_coop_menu(data)}
            except (SocialError, OSError, ValueError) as error:
                result = {"ok": False, "error": str(error)}
            self._send_json(result)
            return
        if self.path == "/api/social":
            if (self.headers.get_content_type() != "application/json"
                    or not 0 < int(self.headers.get("Content-Length", 0)) <= 8192):
                self.send_error(400)
                return
            data = self._read_json_body()
            snapshot = STATE.last_output_json if STATE else None
            try:
                result = SOCIAL.request(data, json.loads(snapshot) if snapshot else None,
                                        TRACKER.get(CURRENT_ROM_PATH) if CURRENT_ROM_PATH else None)
                species = set(result.get("avatarChoices", []))
                species.update(choice["pokemon"]["id"] for choice in result.get("shinies", []))
                species.update(message["shiny"]["id"] for message in result.get("messages", []) if message.get("shiny"))
                for friend in result.get("friends", []):
                    species.update(mon["id"] for mon in friend.get("team") or [])
                if species:
                    result["names"] = {mon: TRACKER._name(mon) for mon in species}
            except SocialError as error:
                result = {"ok": False, "error": str(error)}
            self._send_json(result)
            return
        if self.path == "/api/lang":
            i18n.set_lang(str(self._read_json_body().get("lang", "")))
            self._send_json({"ok": True, "lang": i18n.LANG})
            return
        if self.path == "/api/redetect":
            if STATE:
                STATE.request_redetect()
            self._send_json({"ok": True})
            return
        if self.path == "/api/give-cheat":
            data = self._read_json_body()
            ok, err = give_cheat_item(str(data.get("cheat", "")).strip())
            self._send_json({"ok": ok, "error": err})
            return
        if self.path == "/api/volume":
            data = self._read_json_body()
            if data.get("volume") is not None:
                try:
                    VOLUME_PREF["volume"] = max(0, min(100, int(data["volume"])))
                except (TypeError, ValueError):
                    pass
            if data.get("muted") is not None:
                VOLUME_PREF["muted"] = bool(data["muted"])
            vol = _emulator_audio_session() or _shiny4_audio_session()
            if vol is not None and shiny4.active() and shiny4.S["procs"]:
                _shiny4_audio(shiny4.S["procs"][0].pid)
            ok = False
            if vol is not None:
                try:
                    if "volume" in data and data["volume"] is not None:
                        v = max(0, min(100, int(data["volume"])))
                        vol.SetMasterVolume(v / 100.0, None)
                    if "muted" in data and data["muted"] is not None:
                        vol.SetMute(bool(data["muted"]), None)
                    ok = True
                except Exception:
                    _log_ignored()
                    ok = False
            self._send_json({"ok": ok, "available": vol is not None})
            return
        if self.path == "/api/fast-forward":
            data = self._read_json_body()
            try:
                speed = int(data.get("speed", 1))
            except (TypeError, ValueError):
                speed = 1
            applied = set_emulator_speed(speed)
            self._send_json({"ok": applied, "speed": CURRENT_SPEED})
            return
        if self.path == "/api/embed-visibility":
            data = self._read_json_body()
            self._send_json({"ok": set_embed_visibility(data.get("visible"), data.get("overlay"))})
            return
        if self.path == "/api/social-game-layout":
            data = self._read_json_body()
            fraction = data.get("drawer")
            if data.get("spectating") is True and CURRENT_ENGINE_KEY == "melonds":
                set_social_game_layout(_SOCIAL_SPECTATE_LAYOUT)
            elif fraction is None:
                set_social_game_layout(None)
            elif type(fraction) in (float, int) and 0 < fraction <= 0.75:
                set_social_game_layout((fraction, data.get("compact") is True))
            else:
                self.send_error(400)
                return
            self._send_json({"ok": True})
            return
        if self.path == "/api/confirm-quit-to-library":
            choice = ask_save_state_choice()
            if choice == "save":
                send_save_state_hotkey()
            self._send_json({"choice": choice})
            return
        if self.path == "/api/state1-batch":
            out = []
            for it in (self._read_json_body().get("items") or [])[:200]:
                st = None
                try:
                    st = _state1_for_resume(str(it.get("engine", "")), str(it.get("rom", "")))
                    t = os.path.getmtime(st) if st else None
                except Exception:
                    _log_ignored()
                    t = None
                out.append({"exists": t is not None, "mtime": t})
            self._send_json({"items": out})
            return
        if self.path == "/api/launch":
            data = self._read_json_body()
            engine_key = str(data.get("engine", "")).strip()
            rom_path = str(data.get("rom", "")).strip()
            load_state = bool(data.get("loadState"))
            coop_session = data.get("coopSession")
            with _SAVE_LAUNCH_LOCK:
                proc = CURRENT_EMULATOR_PROC
                if (coop_session is not None and proc is not None and proc.poll() is None
                        and data.get("coopReplace") is not True):
                    self._send_json({"ok": False, "error": "coop_game_open"})
                    return
                ok, err = launch_emulator(engine_key, rom_path, load_state, coop_session=coop_session)
            if ok and STATE:
                STATE.request_redetect()
            launched_rom = CURRENT_ROM_PATH if ok else rom_path
            new_game = ok and not load_state and not rom_has_save(launched_rom)
            self._send_json({"ok": ok, "error": err, "newGame": new_game, "rom": launched_rom})
            return
        if self.path == "/api/save-load":
            self._send_json(save_load(self._read_json_body()))
            return
        if self.path == "/api/save-reveal":
            path = (self._read_json_body() or {}).get("path")
            ok = False
            if isinstance(path, str) and _allowed_save(path):
                try:
                    ok = osdep.reveal(path)
                except OSError:
                    pass
            self._send_json({"ok": ok})
            return
        if self.path == "/api/save-write":
            self._send_json(_save_editor_mutation(save_write, self._read_json_body()))
            return
        if self.path == "/api/save-export-mon":
            self._send_json(save_export_mon(self._read_json_body()))
            return
        if self.path == "/api/save-import-mon":
            self._send_json(_save_editor_mutation(save_import_mon, self._read_json_body()))
            return
        if self.path == "/api/save-create-mon":
            self._send_json(_save_editor_mutation(save_create_mon, self._read_json_body()))
            return
        if self.path == "/api/save-remove-mon":
            self._send_json(_save_editor_mutation(save_remove_mon, self._read_json_body()))
            return
        if self.path == "/api/save-restore":
            self._send_json(_save_editor_mutation(save_restore, self._read_json_body()))
            return
        if self.path == "/api/save-diagnose":
            self._send_json(save_diagnose(self._read_json_body() or {}))
            return
        if self.path == "/api/save-repair":
            self._send_json(_save_editor_mutation(save_repair_request, self._read_json_body() or {}))
            return
        if self.path == "/api/save-size":
            self._send_json(save_size_check(self._read_json_body() or {}))
            return
        if self.path == "/api/save-convert":
            self._send_json(save_size_convert(self._read_json_body() or {}))
            return
        if self.path == "/api/save-copies":
            self._send_json(save_copies_list(self._read_json_body() or {}))
            return
        if self.path == "/api/save-copy-restore":
            self._send_json(_save_editor_mutation(save_copy_restore, self._read_json_body() or {}))
            return
        if self.path == "/api/save-pick":
            path = pick_save_dialog()
            if path and path not in SAVE_PICKED:
                SAVE_PICKED.append(path)
            self._send_json({"ok": bool(path), "path": path})
            return
        if self.path == "/api/rando-pick":
            self._send_json(rando_pick_rom())
            return
        if self.path == "/api/pick-rom":
            self._send_json({"path": pick_rom_dialog()})
            return
        if self.path == "/api/trade-rom":
            self._send_json(run_trade_rom_tool(self._read_json_body() or {}))
            return
        if self.path == "/api/randomize":
            body = self._read_json_body()
            result = run_randomizer(body)
            if result.get("ok") and body.get("nuzlocke") and result.get("out"):
                TRACKER.edit(result["out"], nuzlocke=True)
            if result.get("ok") and result.get("out") and result["out"] not in SHINY_PICKED:
                SHINY_PICKED.append(result["out"])
            self._send_json(result)
            return
        if self.path == "/api/battles/clear":
            data = self._read_json_body()
            rom = data.get("rom") or CURRENT_ROM_PATH
            self._send_json({"ok": bool(rom) and TRACKER.clear_battles(rom)})
            return
        if self.path == "/api/journal":
            data = self._read_json_body()
            rom = data.get("rom") or CURRENT_ROM_PATH
            ok = bool(rom) and TRACKER.edit(rom, nuzlocke=data.get("nuzlocke"), route=data.get("route"),
                                            status=data.get("status"))
            self._send_json({"ok": ok, "journal": TRACKER.get(rom) if ok else None})
            return
        if self.path == "/api/attention":
            self._send_json({"ok": flash_main_window()})
            return
        if self.path == "/api/notify":
            data = self._read_json_body()
            shown = win_notify.show(OWN_HWND, data.get("title"), data.get("body")) if IS_WIN else False
            if IS_WIN:
                _shiny4_flash()
            self._send_json({"ok": shown})
            return
        if self.path == "/api/shiny-pick":
            self._send_json(shiny_pick_rom())
            return
        if self.path == "/api/shiny-make":
            self._send_json(run_shiny_tool(self._read_json_body()))
            return
        if self.path == "/api/created-rom-delete":
            self._send_json(created_rom_delete(self._read_json_body()))
            return
        if self.path == "/api/created-rom-action":
            self._send_json(created_rom_action(self._read_json_body()))
            return
        if self.path == "/api/open-link":
            key = (self._read_json_body() or {}).get("key")
            url = ABOUT_LINKS.get(key)
            if url:
                webbrowser.open(url)
            self._send_json({"ok": bool(url)})
            return
        if self.path == "/api/apply-update":
            self._send_json(apply_update())
            return
        if self.path == "/api/update-ok":
            self._send_json(update_ok())
            return
        if self.path == "/api/update-reloading":
            self._send_json(update_reloading())
            return
        if self.path == "/api/open-update":
            if UPDATE_INFO.get("url"):
                webbrowser.open(UPDATE_INFO["url"])
            self._send_json({"ok": bool(UPDATE_INFO.get("url"))})
            return
        if self.path == "/api/open-report":
            data = self._read_json_body()
            rep = data.get("path") or ""
            if rep.endswith(".txt") and os.path.isfile(rep) and any(
                    os.path.dirname(r["path"]) == os.path.dirname(rep) for r in rando_roms()):
                osdep.open_file(rep)
                self._send_json({"ok": True})
            else:
                self._send_json({"ok": False})
            return
        if self.path == "/api/azahar-install":
            if not azahar_setup.installed(AZAHAR_DIR):
                azahar_setup.start(AZAHAR_DIR)
            self._send_json(azahar_setup.status())
            return
        if self.path == "/api/shiny4-start":
            self._send_json(shiny4_start())
            return
        if self.path == "/api/shiny4-quit":
            self._send_json(shiny4_quit())
            return
        if self.path == "/api/shiny4-reset":
            threading.Thread(target=shiny4.load_all, daemon=True).start()
            self._send_json({"ok": True})
            return
        if self.path == "/api/shiny4-keep":
            try:
                i = int(self._read_json_body().get("i", -1))
            except (TypeError, ValueError):
                i = -1
            self._send_json(shiny4_keep(i))
            return
        if self.path == "/api/stop":
            stop_emulator()
            if STATE:
                STATE.request_redetect()
            self._send_json({"ok": True})
            return
        if self.path == "/api/sidebar":
            data = self._read_json_body()
            set_sidebar_collapsed(bool(data.get("collapsed", False)), data.get("band", 0))
            self._send_json({"ok": True})
            return
        if self.path == "/api/nds-quick-state":
            data = self._read_json_body() or {}
            action = data.get("action")
            with _SAVE_LAUNCH_LOCK:
                if CURRENT_ENGINE_KEY != "melonds" or action not in ("save", "load"):
                    self._send_json({"ok": False})
                    return
                ok = send_save_state_hotkey(load=action == "load")
                error = MELONDS_STATE_ERROR if action == "load" else "Impossible de créer l’état rapide dans PKLab."
                self._send_json({"ok": ok, "error": None if ok else error})
            return
        if self.path == "/api/embedded-menu-command":
            data = self._read_json_body()
            item_id = data.get("id")
            ok = send_embedded_menu_command(item_id if isinstance(item_id, int) and not isinstance(item_id, bool) else 0)
            self._send_json({"ok": ok})
            return
        self.send_response(404)
        self.end_headers()

    def log_message(self, format, *args):
        pass


class _Server(http.server.ThreadingHTTPServer):
    allow_reuse_address = not IS_WIN
    daemon_threads = True


def run_server(httpd=None):
    with httpd or _Server(("127.0.0.1", PORT), Handler) as h:
        h.serve_forever()


def ask_save_state_choice():
    if CURRENT_EMULATOR_PROC is None or CURRENT_EMULATOR_PROC.poll() is not None:
        return "nosave"
    if not IS_WIN:
        if not LINUX_EMU_WID and CURRENT_ENGINE_KEY != "mgba":
            return "nosave"
        r = osdep.ask_yes_no_cancel(i18n.tr("Sauvegarder en Save State 1 avant de quitter ?"),
                                    i18n.tr("Oui"), i18n.tr("Non"), i18n.tr("Annuler"))
        return {"yes": "save", "no": "nosave"}.get(r, "cancel")
    user32 = _user32()
    MB_YESNOCANCEL = 0x00000003
    MB_ICONQUESTION = 0x00000020
    IDYES, IDCANCEL = 6, 2
    result = user32.MessageBoxW(
        OWN_HWND,
        i18n.tr("Sauvegarder en Save State 1 avant de quitter ?"),
        "PKLab",
        MB_YESNOCANCEL | MB_ICONQUESTION,
    )
    if result == IDCANCEL:
        return "cancel"
    if result == IDYES:
        return "save"
    return "nosave"


def on_window_closing():
    choice = ask_save_state_choice()
    if choice == "cancel":
        return False
    if choice == "save":
        send_save_state_hotkey()
    stop_emulator()
    return True


def _watch_exit_signals():
    import signal
    sigs = {signal.SIGTERM, signal.SIGHUP, signal.SIGINT}
    signal.pthread_sigmask(signal.SIG_BLOCK, sigs)

    def wait():
        signal.sigwait(sigs)
        stop_emulator()
        os._exit(0)
    threading.Thread(target=wait, daemon=True).start()


def main():
    global STATE
    if "--update-guard" in sys.argv:
        i = sys.argv.index("--update-guard")
        args = sys.argv[i + 1:i + 3]
        if len(args) == 2 and args[0].isdigit():
            updater.run_guard(int(args[0]), args[1])
        return
    CRASHES.install()
    if not IS_WIN:
        _watch_exit_signals()
    if "--wait-pid" in sys.argv:
        i = sys.argv.index("--wait-pid")
        updater.cleanup_old_exe(sys.argv[i + 1] if i + 1 < len(sys.argv) and sys.argv[i + 1].isdigit() else None)
    else:
        updater.cleanup_old_exe()
    try:
        httpd = _Server(("127.0.0.1", PORT), Handler)
    except OSError:
        osdep.message_box(i18n.tr("PKLab est déjà ouvert."))
        return
    updater.recover()
    _kill_stale_emulator()
    try:
        _set_mgba_input_lock(False)
    except OSError:
        _log_ignored()
    state = State()
    STATE = state
    threading.Thread(target=poll_loop, args=(state,), daemon=True).start()
    threading.Thread(target=_ui_assets_loop, args=(state,), daemon=True).start()
    threading.Thread(target=_state_shot_loop, args=(state,), daemon=True).start()
    threading.Thread(target=run_server, args=(httpd,), daemon=True).start()
    threading.Thread(target=_focus_guard_loop, daemon=True).start()
    threading.Thread(target=_speed_watchdog_loop, daemon=True).start()
    threading.Thread(target=_exp_all_loop, daemon=True).start()
    threading.Thread(target=_pad_hotplug_loop, daemon=True).start()
    if IS_WIN:
        threading.Thread(target=_solo_watch_loop, daemon=True).start()
    ROM_INDEX.start()

    atexit.register(stop_emulator)
    if not TEST_ROMS_DIR:
        atexit.register(discord_presence.start())

    try:
        site_version = int(os.path.getmtime(res("pklab.html")))
    except OSError:
        site_version = int(time.time())
    site_url = f"http://localhost:{PORT}/pklab.html?v={site_version}"

    try:
        import webview
        window = webview.create_window(
            "PKLab test 8732" if TEST_ROMS_DIR else "PKLab",
            site_url,
            width=1180, height=820, min_size=(760, 560),
            maximized=IS_WIN,
        )
        window.events.closing += on_window_closing
        window.events.resized += lambda *a, **kw: resize_embedded_canvas()
        webview.start(
            icon=res("app", "assets", "app_icon.ico") if IS_WIN else res("favicon.png"),
            private_mode=False,
            storage_path=os.path.join(BASE_DIR, "webview_data"),
        )
    except Exception as e:
        print(f"Impossible d'ouvrir la fenêtre intégrée ({e}), ouverture dans le navigateur...")
        webbrowser.open(site_url)
        print("Laisse cette fenêtre de console ouverte - la fermer arrête l'appli.")
        while True:
            time.sleep(3600)


if __name__ == "__main__":
    main()
