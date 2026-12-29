#!/usr/bin/env python3
"""Tiny local imgbb mock used for QA of the real upload path.

Usage:
    python qa/mock_imgbb.py --port 8791 --log qa/selftest/mock_e2e.log

Accepts POST /1/upload (application/x-www-form-urlencoded with `key` and a
base64 `image`) and answers with the same JSON shape imgbb returns.
"""
import argparse
import json
import sys
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs


class Handler(BaseHTTPRequestHandler):
    log_path = None

    def log_message(self, fmt, *args):  # keep stderr quiet
        pass

    def _record(self, line):
        if self.log_path:
            with open(self.log_path, "a", encoding="utf-8") as f:
                f.write(line + "\n")

    def do_POST(self):
        length = int(self.headers.get("Content-Length", "0"))
        body = self.rfile.read(length).decode("utf-8", "replace")
        form = parse_qs(body)
        key = form.get("key", [""])[0]
        image = form.get("image", [""])[0]
        name = form.get("name", ["yoink"])[0]
        ok = len(key) >= 8 and image.startswith("iVBOR") or image.startswith("/9j/")
        self._record(
            json.dumps(
                {
                    "path": self.path,
                    "content_type": self.headers.get("Content-Type"),
                    "content_length": length,
                    "key_len": len(key),
                    "image_b64_len": len(image),
                    "image_magic": image[:8],
                    "name": name,
                    "time": time.strftime("%Y-%m-%d %H:%M:%S"),
                }
            )
        )
        if ok:
            payload = {
                "data": {
                    "id": "mock123",
                    "url": "https://i.ibb.co/mock123/yoink-e2e.png",
                    "display_url": "https://i.ibb.co/mock123/yoink-e2e.png",
                    "url_viewer": "https://ibb.co/mock123",
                    "delete_url": "https://ibb.co/delete/mock123",
                },
                "success": True,
                "status": 200,
            }
            code = 200
        else:
            payload = {
                "status_code": 400,
                "error": {"message": "Invalid API v1 key", "code": 100},
                "status_txt": "Bad Request",
                "success": False,
            }
            code = 400
        raw = json.dumps(payload).encode("utf-8")
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(raw)))
        self.end_headers()
        self.wfile.write(raw)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--port", type=int, default=8791)
    ap.add_argument("--log", default=None)
    args = ap.parse_args()
    Handler.log_path = args.log
    server = ThreadingHTTPServer(("127.0.0.1", args.port), Handler)
    print(f"mock imgbb listening on http://127.0.0.1:{args.port}/1/upload", flush=True)
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass
    return 0


if __name__ == "__main__":
    sys.exit(main())
