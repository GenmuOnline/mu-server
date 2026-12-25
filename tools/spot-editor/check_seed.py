"""Compare the first publication with the ordered repack conversion through the operator API."""
import json
import os
import subprocess
import unittest

from build import CONTENT, bundle
from serve import binary_path


# Migration 0012 appends these to the catalog; the repack conversion places none of them on a map.
SUMMONED = [10, 20, 21, 150, 151]


class Repack(unittest.TestCase):
    def test_first_revision_preserves_every_species_and_area(self):
        converted = bundle(CONTENT, False)
        placed = [monster for monster in converted["monsters"] if monster["number"] not in SUMMONED]
        self.assert_publishes(1, placed, converted["rows"])

    def test_second_revision_adds_only_the_summonable_species(self):
        converted = bundle(CONTENT, False)
        added = [monster["number"] for monster in converted["monsters"][-len(SUMMONED):]]
        self.assertEqual(added, SUMMONED)
        self.assert_publishes(2, converted["monsters"], converted["rows"])

    def assert_publishes(self, revision, monsters, rows):
        request = json.dumps({"action": "read", "revision": revision}).encode()
        published = json.loads(subprocess.check_output([binary_path(os.environ)], input=request))
        self.assertEqual(published["revision"], revision)
        self.assertEqual(published["monsters"], monsters)
        expected = [dict(row, id=f"spot_{index:03d}") for index, row in enumerate(rows, 1)]
        self.assertEqual(published["rows"], expected)


if __name__ == "__main__":
    unittest.main()
