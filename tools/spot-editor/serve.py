"""Serve the connected spawn editor to the local operator, apart from the game server."""
from functools import partial
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import secrets
import subprocess

from build import ROOT, render

LIMIT = 2 * 1024 * 1024
PROCESS_TIMEOUT = 30


def binary_path(environment):
    target = environment.get("CARGO_TARGET_DIR") or "target"
    return ROOT / target / "debug/examples/spot_editor"


def reject_constant(name):
    raise ValueError(f"{name} is not JSON")


def parse(data):
    return json.loads(data.decode("utf-8"), parse_constant=reject_constant)


class Refusal(Exception):
    def __init__(self, status, message):
        super().__init__(message)
        self.status = status


class Bridge(BaseHTTPRequestHandler):
    timeout = 10

    def __init__(self, *request, page, token, binary, run):
        self.page, self.token, self.binary, self.run = page, token, binary, run
        super().__init__(*request)

    def do_GET(self):
        self.answer(self.editor_page, "text/html; charset=utf-8")

    def do_POST(self):
        self.answer(self.catalog, "application/json")

    def answer(self, action, kind):
        try:
            self.reply(200, kind, action())
        except Refusal as refusal:
            self.send_error(refusal.status, str(refusal))

    def authority(self):
        return f"127.0.0.1:{self.server.server_port}"

    def require_host(self):
        if self.headers.get_all("Host") != [self.authority()]:
            raise Refusal(403, "Forbidden")

    def editor_page(self):
        self.require_host()
        if self.path != "/":
            raise Refusal(404, "Not found")
        return self.page

    def catalog(self):
        self.require_host()
        if self.path != "/catalog":
            raise Refusal(404, "Not found")
        self.require_session()
        return self.delegate(self.body())

    def require_session(self):
        token = self.headers.get("X-Editor-Token", "").encode("utf-8")
        same_origin = self.headers.get_all("Origin") == [f"http://{self.authority()}"]
        if not same_origin or not secrets.compare_digest(token, self.token.encode("utf-8")):
            raise Refusal(403, "Forbidden")

    def body_length(self):
        if self.headers.get_content_type() != "application/json":
            raise Refusal(415, "Expected application/json")
        if "Transfer-Encoding" in self.headers:
            raise Refusal(400, "Transfer encoding is not supported")
        length = self.headers.get("Content-Length")
        if length is None:
            raise Refusal(411, "Content-Length is required")
        if not (length.isascii() and length.isdigit()):
            raise Refusal(400, "Invalid Content-Length")
        if len(length) > 10 or int(length) > LIMIT:
            raise Refusal(413, "Request is too large")
        return int(length)

    def body(self):
        length = self.body_length()
        try:
            data = self.rfile.read(length)
            if len(data) != length or not isinstance(parse(data), dict):
                raise ValueError("Incomplete body or not an object")
        except (OSError, ValueError, RecursionError):
            raise Refusal(400, "Expected a JSON object") from None
        return data

    def delegate(self, data):
        try:
            result = self.run([str(self.binary)], input=data, cwd=ROOT, timeout=PROCESS_TIMEOUT,
                              stdout=subprocess.PIPE, stderr=None, check=False)
            if result.returncode != 0:
                raise ValueError("The catalog process failed")
            parse(result.stdout)
        except subprocess.TimeoutExpired:
            raise Refusal(504, "The catalog process timed out") from None
        except (OSError, ValueError, RecursionError):
            raise Refusal(502, "The catalog process failed") from None
        return result.stdout

    def send_error(self, code, message=None, explain=None):
        reason = message or self.responses[code][0]
        self.reply(code, "application/json", json.dumps({"error": reason}).encode("utf-8"))

    def reply(self, status, kind, content):
        self.close_connection = True
        self.send_response(status)
        for name, value in (("Content-Type", kind), ("Content-Length", str(len(content))),
                            ("Cache-Control", "no-store"), ("X-Content-Type-Options", "nosniff"),
                            ("X-Frame-Options", "DENY"), ("Referrer-Policy", "no-referrer")):
            self.send_header(name, value)
        self.end_headers()
        self.wfile.write(content)

    def log_message(self, format, *args):
        pass


def create_handler(page, token, binary, run=subprocess.run):
    return partial(Bridge, page=page, token=token, binary=binary, run=run)


def main():
    if not os.environ.get("DATABASE_URL"):
        raise SystemExit("Set DATABASE_URL to the local PostgreSQL database")
    if os.getenv("MU_GENERATION_DIR"):
        os.environ["MU_GENERATION_DIR"] = str(Path(os.environ["MU_GENERATION_DIR"]).resolve())
    binary = binary_path(os.environ)
    if not binary.is_file():
        raise SystemExit(f"Build the spot_editor example first, missing {binary}")
    token = secrets.token_urlsafe(32)
    handler = create_handler(render(connected=True).encode("utf-8"), token, binary)
    with ThreadingHTTPServer(("127.0.0.1", 0), handler) as server:
        print(f"http://127.0.0.1:{server.server_port}/#token={token}", flush=True)
        try:
            server.serve_forever()
        except KeyboardInterrupt:
            pass


if __name__ == "__main__":
    main()
