import io
import json
import subprocess
import unittest
from pathlib import Path
from types import SimpleNamespace

from build import ROOT
from serve import LIMIT, binary_path, create_handler

PAGE = b"<!doctype html><title>editor</title>"
TOKEN = "session-secret"
HOST = "127.0.0.1:4321"
DATABASE = "postgres://operator:hunter2@127.0.0.1/mu"


class Connection:
    def __init__(self, request):
        self.input = io.BytesIO(request)
        self.output = bytearray()

    def makefile(self, *args, **kwargs):
        return self.input

    def sendall(self, data):
        self.output += data

    def settimeout(self, value):
        pass


class Process:
    def __init__(self, stdout=b'{"revision":2}', returncode=0, error=None):
        self.result = SimpleNamespace(stdout=stdout, returncode=returncode)
        self.error = error
        self.calls = []

    def __call__(self, command, **options):
        self.calls.append((command, options))
        if self.error:
            raise self.error
        return self.result


class Bridge(unittest.TestCase):
    def send(self, method="POST", path="/catalog", body=b'{"action":"read"}', process=None, **changes):
        headers = {"Host": HOST, "Origin": f"http://{HOST}", "X-Editor-Token": TOKEN,
                   "Content-Type": "application/json", "Content-Length": str(len(body))}
        for name, value in changes.items():
            headers[name.replace("_", "-")] = value
        head = "".join(f"{name}: {value}\r\n" for name, value in headers.items() if value is not None)
        request = f"{method} {path} HTTP/1.1\r\n{head}\r\n".encode("latin-1") + body
        self.process = process or Process()
        connection = Connection(request)
        handler = create_handler(PAGE, TOKEN, Path("/bin/spot_editor"), run=self.process)
        handler(connection, ("127.0.0.1", 50000), SimpleNamespace(server_port=4321))
        response_head, _, content = bytes(connection.output).partition(b"\r\n\r\n")
        self.headers = response_head.decode("latin-1").lower()
        return int(response_head.split()[1]), content

    def assert_refused(self, expected, **request):
        status, content = self.send(**request)
        self.assertEqual(status, expected)
        self.assertEqual(list(json.loads(content)), ["error"])
        self.assertEqual(self.process.calls, [])

    def test_page_is_served_uncached_without_secrets(self):
        status, content = self.send("GET", "/", body=b"")
        self.assertEqual((status, content), (200, PAGE))
        self.assertIn("cache-control: no-store", self.headers)
        self.assertNotIn(TOKEN, self.headers)
        self.assertEqual(self.process.calls, [])

    def test_only_the_page_and_catalog_exist(self):
        self.assert_refused(404, method="GET", path="/catalog", body=b"")
        self.assert_refused(404, path="/")

    def test_foreign_host_cannot_read_the_page(self):
        self.assert_refused(403, method="GET", path="/", body=b"", Host="evil.example:4321")

    def test_catalog_request_reaches_the_process_without_a_shell(self):
        status, content = self.send()
        self.assertEqual((status, content), (200, b'{"revision":2}'))
        self.assertNotIn("access-control", self.headers)
        self.assertIn("cache-control: no-store", self.headers)
        command, options = self.process.calls[0]
        self.assertEqual(command, ["/bin/spot_editor"])
        self.assertEqual(options["input"], b'{"action":"read"}')
        self.assertEqual(options["cwd"], ROOT)
        self.assertGreater(options["timeout"], 0)
        self.assertFalse(options.get("shell", False))

    def test_requests_from_elsewhere_are_refused(self):
        for changes in ({"Host": "localhost:4321"}, {"Host": None}, {"Origin": None},
                        {"Origin": "http://evil.example"}, {"Origin": f"http://{HOST}/"},
                        {"X_Editor_Token": None}, {"X_Editor_Token": "guess"},
                        {"X_Editor_Token": "sesión"}):
            with self.subTest(changes=changes):
                self.assert_refused(403, **changes)

    def test_other_content_types_are_refused(self):
        for kind in (None, "text/plain", "application/x-www-form-urlencoded"):
            with self.subTest(kind=kind):
                self.assert_refused(415, Content_Type=kind)

    def test_bad_lengths_and_bodies_are_refused(self):
        cases = [(411, {"Content_Length": None}), (400, {"Content_Length": "-1"}),
                 (400, {"Content_Length": "many"}), (400, {"Content_Length": "900"}),
                 (413, {"Content_Length": str(LIMIT + 1)}),
                 (400, {"Transfer_Encoding": "chunked"}),
                 (400, {"body": b"{broken"}), (400, {"body": b"[1]"}),
                 (400, {"body": b'{"a":NaN}'}), (400, {"body": b"\xff"}),
                 (400, {"body": b"[" * 100_000})]
        for expected, request in cases:
            with self.subTest(expected=expected, request=list(request)):
                self.assert_refused(expected, **request)

    def test_process_failures_do_not_leak_details(self):
        failures = [Process(f"panic at {DATABASE}".encode(), returncode=101),
                    Process(f"trace {DATABASE}".encode()),
                    Process(error=OSError(DATABASE)),
                    Process(error=subprocess.TimeoutExpired(DATABASE, 30))]
        for process in failures:
            with self.subTest(process=process.result, error=process.error):
                status, content = self.send(process=process)
                self.assertIn(status, (502, 504))
                self.assertEqual(list(json.loads(content)), ["error"])
                self.assertNotIn(b"hunter2", content)

    def test_parser_errors_are_json_too(self):
        self.assert_refused(501, method="OPTIONS")


class Binary(unittest.TestCase):
    def test_default_target_is_inside_the_repository(self):
        self.assertEqual(binary_path({}), ROOT / "target/debug/examples/spot_editor")

    def test_cargo_target_dir_is_honoured(self):
        self.assertEqual(binary_path({"CARGO_TARGET_DIR": "/cache"}),
                         Path("/cache/debug/examples/spot_editor"))
        self.assertEqual(binary_path({"CARGO_TARGET_DIR": "out"}),
                         ROOT / "out/debug/examples/spot_editor")


if __name__ == "__main__":
    unittest.main()
