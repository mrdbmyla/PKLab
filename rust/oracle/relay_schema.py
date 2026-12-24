import ast
import os

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
APP = os.path.join(os.path.dirname(ROOT), "app")
OUT = os.path.join(ROOT, "crates", "pklab-relay", "src", "sql")
SOURCES = {"social_relay": ("SocialStore", "relay"), "social_progress": (None, "progress"),
           "social_messages": (None, "messages"), "social_coop": (None, "coop"), "social_crash": (None, "crash"),
           "coop_soul_link": (None, "soul"), "coop_trade_store": (None, "trade")}


def main():
    os.makedirs(OUT, exist_ok=True)
    for module, (owner, name) in SOURCES.items():
        with open(os.path.join(APP, module + ".py"), encoding="utf-8") as file:
            tree = ast.parse(file.read())
        if owner:
            tree = next(node for node in tree.body if isinstance(node, ast.ClassDef) and node.name == owner)
        wanted = "__init__" if owner else "install"
        install = next(node for node in tree.body if isinstance(node, ast.FunctionDef) and node.name == wanted)
        texts = [node.args[0].value for node in ast.walk(install)
                 if isinstance(node, ast.Call) and isinstance(node.func, ast.Attribute)
                 and node.func.attr in ("execute", "executescript") and isinstance(node.args[0], ast.Constant)
                 and "CREATE" in node.args[0].value]
        for index, text in enumerate(texts):
            target = os.path.join(OUT, name + (f"_{index}" if index else "") + ".sql")
            with open(target, "w", encoding="utf-8", newline="\n") as file:
                file.write(text)
            print(os.path.basename(target), len(text))


main()
