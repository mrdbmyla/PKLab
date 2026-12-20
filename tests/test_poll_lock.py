import ast
import unittest
from pathlib import Path


def poll_nodes():
    source = Path(__file__).resolve().parents[1] / "app" / "app.py"
    tree = ast.parse(source.read_bytes())
    state = next(node for node in tree.body if isinstance(node, ast.ClassDef) and node.name == "State")
    redetect = next(node for node in state.body
                    if isinstance(node, ast.FunctionDef) and node.name == "request_redetect")
    poll = next(node for node in tree.body if isinstance(node, ast.FunctionDef) and node.name == "poll_loop")
    return redetect, poll


def locked(node):
    return any(isinstance(child, ast.With) and any(
        isinstance(item.context_expr, ast.Name) and item.context_expr.id == "STATE_LOCK"
        for item in child.items) for child in ast.walk(node))


class PollLockTests(unittest.TestCase):
    def test_redetect_and_poll_iteration_share_the_state_lock(self):
        redetect, poll = poll_nodes()
        self.assertTrue(locked(redetect))
        self.assertTrue(locked(poll))


if __name__ == "__main__":
    unittest.main()
