"""Build a self-contained map editor from the checked-in Season 1 data."""
import json
import os
from pathlib import Path
import re
import tomllib

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
CONTENT = ROOT / "generations/season-1/content"


def terrain(folder, name):
    if not re.fullmatch(r"[A-Za-z0-9_-]+\.cells", name):
        raise ValueError(f"Invalid terrain name {name}")
    path = folder / "maps" / name
    lines = path.read_text(encoding="ascii").splitlines()
    if len(lines) != 256 or not all(re.fullmatch("[0-9a-fA-F]{256}", row) for row in lines):
        raise ValueError(f"Expected 256 rows of 256 hex cells in {path}")
    return "".join(lines).lower()


def script_data(data):
    return json.dumps(data, separators=(",", ":"), allow_nan=False).replace("<", r"\u003c")


def bundle(folder, connected):
    def read(name, key):
        with (folder / f"{name}.toml").open("rb") as stream:
            return tomllib.load(stream).get(key, [])

    maps = read("maps", "map")
    for game_map in maps:
        game_map["terrain"] = terrain(folder, game_map["terrain"])
    return dict(maps=maps, connected=connected, monsters=[] if connected else read("monsters", "monster"),
                rows=[] if connected else read("spawns", "spawn"), npcCount=len(read("npcs", "npc")))


def render(connected=False):
    folder = CONTENT
    if connected and os.getenv("MU_GENERATION_DIR"):
        folder = Path(os.environ["MU_GENERATION_DIR"]).resolve() / "content"
    def source(name):
        return (HERE / name).read_text(encoding="utf-8")

    modules = ["catalog.mjs", "geometry.mjs", "state.mjs", "scene.js", "editor.js"]
    code = "\n".join(re.sub(r"^export (?=(function|class) )", "", source(filename), flags=re.M)
                     for filename in modules)
    parts = dict(data=script_data(bundle(folder, connected)), css=source("editor.css"), js=code)
    return re.sub(r"\{\{(\w+)\}\}", lambda match: parts[match[1]], source("index.html"))


if __name__ == "__main__":
    page = ROOT / "target" / "mu-spot-editor.html"
    page.parent.mkdir(exist_ok=True)
    page.write_text(render(), encoding="utf-8")
    print(page)
