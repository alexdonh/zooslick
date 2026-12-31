"""Stands in for Google: gives access tokens, and writes each message to a file."""

import json
import sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer


class Handler(BaseHTTPRequestHandler):
    def do_POST(self):
        body = self.rfile.read(int(self.headers["Content-Length"]))
        answer = {"access_token": "fake", "expires_in": 3600}
        if self.path != "/token":
            with open(sys.argv[1], "a") as delivered:
                delivered.write(json.dumps(json.loads(body)["message"]) + "\n")
            answer = {"name": "fake"}
        self.send_response(200)
        self.end_headers()
        self.wfile.write(json.dumps(answer).encode())


ThreadingHTTPServer(("127.0.0.1", 18081), Handler).serve_forever()
