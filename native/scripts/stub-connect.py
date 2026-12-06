#!/usr/bin/env python3
"""Stand-in for the server's GET /native/connect, for testing the app's sign-in without it.

The real page signs the Viewer in with Google, mints a device-scoped sl_ token and redirects to
the app's loopback callback. This stub skips Google and redirects straight back with the token
you give it (for local dev: the test token docs/api-v1.md inserts into local D1).

    STUB_TOKEN=sl_… python3 native/scripts/stub-connect.py 3001
    SPORTSLINE_CONNECT_URL=http://127.0.0.1:3001 cargo run --release
"""

import os
import sys
from http.server import BaseHTTPRequestHandler, HTTPServer
from urllib.parse import parse_qs, quote, urlparse

TOKEN = os.environ["STUB_TOKEN"]


class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        url = urlparse(self.path)
        q = parse_qs(url.query)
        redirect = q.get("redirect", [""])[0]
        state = q.get("state", [""])[0]
        target = urlparse(redirect)
        ok = (
            url.path == "/native/connect"
            and target.scheme == "http"
            and target.hostname == "127.0.0.1"
            and target.path == "/callback"
            and state
        )
        if not ok:
            self.send_response(400)
            self.end_headers()
            self.wfile.write(b"bad /native/connect request")
            return
        self.send_response(302)
        self.send_header("Location", f"{redirect}?token={quote(TOKEN)}&state={quote(state)}")
        self.end_headers()


HTTPServer(("127.0.0.1", int(sys.argv[1]) if len(sys.argv) > 1 else 3001), Handler).serve_forever()
