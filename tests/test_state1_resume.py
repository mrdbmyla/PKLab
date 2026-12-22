import ast
import unittest
from pathlib import Path
from threading import RLock
from types import SimpleNamespace
from unittest.mock import Mock


SOURCE = Path(__file__).resolve().parents[1] / "app" / "app.py"


class State1ResumeTests(unittest.TestCase):
    def setUp(self):
        self.proc = Mock()
        self.proc.poll.return_value = None
        self.messages = []
        self.elapsed = 0.0
        self.state1 = Mock(return_value="white.ml1")
        self.send = Mock()
        self.namespace = {
            "time": SimpleNamespace(time=lambda: self.elapsed, sleep=self.advance_time),
            "CURRENT_EMULATOR_PROC": self.proc,
            "CURRENT_CANVAS_HWND": 1,
            "LINUX_EMU_WID": None,
            "CURRENT_ENGINE_KEY": "melonds",
            "CURRENT_ROM_PATH": "white.nds",
            "STATE": SimpleNamespace(log=self.messages.append),
            "_state1_for_resume": self.state1,
            "_game_ready": Mock(return_value=True),
            "_state_loaded_probe": Mock(return_value=None),
            "_SAVE_LAUNCH_LOCK": RLock(),
            "_send_load_state1": self.send,
        }
        name = "_load_state1_when_ready"
        tree = ast.parse(SOURCE.read_bytes())
        node = next(n for n in tree.body if isinstance(n, ast.FunctionDef) and n.name == name)
        exec(compile(ast.Module(body=[node], type_ignores=[]), str(SOURCE), "exec"), self.namespace)
        self.load = self.namespace[name]

    def advance_time(self, seconds):
        self.elapsed += seconds

    def assert_abandon(self, reason):
        self.load(self.proc)
        self.send.assert_not_called()
        self.assertEqual(self.messages, [f"[State 1] abandon : {reason}"])

    def test_an_unverifiable_state_is_loaded_only_once(self):
        self.load(self.proc)
        self.send.assert_called_once()

    def test_logs_window_timeout(self):
        self.namespace["CURRENT_CANVAS_HWND"] = None
        self.assert_abandon("fenêtre de l’émulateur non détectée après 40 s")

    def test_logs_process_exit_while_waiting_for_window(self):
        self.namespace["CURRENT_CANVAS_HWND"] = None
        self.proc.poll.return_value = 1
        self.assert_abandon("émulateur fermé pendant l’attente de la fenêtre")

    def test_logs_when_no_resumable_state_exists(self):
        self.state1.return_value = None
        self.assert_abandon("aucun état 1 utilisable")

    def test_logs_when_emulator_is_replaced_before_sending(self):
        def replace_emulator(engine_key):
            self.namespace["CURRENT_EMULATOR_PROC"] = object()
            return True

        self.namespace["_game_ready"].side_effect = replace_emulator
        self.assert_abandon("émulateur fermé ou remplacé avant l’envoi")

    def test_logs_when_state_becomes_unusable_before_sending(self):
        self.state1.side_effect = ["white.ml1", None]
        self.assert_abandon("état 1 devenu inutilisable avant l’envoi")
