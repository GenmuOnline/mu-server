import json
import re
import unittest
from pathlib import Path

from tempfile import TemporaryDirectory

from build import CONTENT, bundle, render, terrain, script_data


class Bundle(unittest.TestCase):
    def test_season_one_includes_both_maps(self):
        document = render()
        payload = re.search(r'id="data" type="application/json">(.+?)</script>', document)[1]
        data = json.loads(payload)
        self.assertEqual([len(data["monsters"]), len(data["rows"])], [18, 26])
        self.assertEqual([len(m["terrain"]) for m in data["maps"]], [65536, 65536])
        self.assertEqual(data["maps"][1]["terrain"][43*256 + 63], "2")
        self.assertNotIn("script src=", document)
        self.assertNotIn("export function", document)
        self.assertNotIn("{{", document)

    def test_connected_page_never_needs_monster_files(self):
        with TemporaryDirectory() as temp:
            folder = Path(temp)
            for name in ("maps.toml", "maps", "npcs.toml"):
                (folder / name).symlink_to(CONTENT / name)
            data = bundle(folder, True)
            self.assertTrue(data["connected"])
            self.assertEqual(data["monsters"], [])
            self.assertEqual(data["rows"], [])
            self.assertEqual(len(data["maps"]), 2)

    def test_dangerous_text_is_only_data(self):
        payload = {"name": "</script><script>throw 1</script>"}
        encoded = script_data(payload)
        self.assertNotIn("<", encoded)
        self.assertEqual(json.loads(encoded), payload)

    def test_invalid_terrain_is_rejected(self):
        for unsafe in ("../maps/noria.cells", "/tmp/noria.cells", "maps.toml"):
            with self.assertRaises(ValueError):
                terrain(Path("."), unsafe)
