"""Compare the first publication with the ordered repack conversion through the operator API."""
import json
import os
import subprocess
import unittest

from build import CONTENT, bundle
from serve import binary_path


class Repack(unittest.TestCase):
    def test_first_revision_preserves_every_species_and_area(self):
        converted = bundle(CONTENT, False)
        raw = subprocess.check_output(
            [binary_path(os.environ)], input=b'{"action":"read","revision":1}'
        )
        published = json.loads(raw)
        self.assertEqual(published["revision"], 1)
        self.assertEqual(published["monsters"], converted["monsters"])
        expected = [dict(row, id=f"spot_{index:03d}") for index, row in enumerate(converted["rows"], 1)]
        self.assertEqual(published["rows"], expected)


if __name__ == "__main__":
    unittest.main()
