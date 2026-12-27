# Copyright 2026 Open Rattle contributors
# SPDX-License-Identifier: Apache-2.0
"""Run the same requests with curl and Chrome, directly and through nginx."""

from contextlib import closing, contextmanager
from functools import partial
from http.client import parse_headers
from io import BytesIO
import json
import os
from pathlib import Path
import shutil
import socket
import subprocess
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
STACK = HERE.parents[1]
sys.path.insert(0, str(STACK))
from chrome import Chrome  # noqa: E402


def check(client, request):
    def expect(method, path, status, text, *, allow=None, body=None):
        # HEAD keeps the length of the handler's text, in bytes, but not the text.
        want = [status, "" if method == "HEAD" else text, str(len(text.encode())), allow]
        got = request(method, path, body)
        if got != want:
            raise SystemExit(f"FAIL {client} {method} {path} (status, body, Content-Length, Allow): "
                             f"got {got!r}, expected {want!r}")

    expect("GET", "/bin/%D1%91%20A", 200, "ё A")
    expect("GET", "/docs/a/b%20c", 200, "a/b c")
    expect("HEAD", "/bin/42", 200, "42")
    expect("HEAD", "/status", 200, "up")
    expect("GET", "/status", 405, "method not allowed", allow="HEAD")
    expect("PATCH", "/bin/12", 405, "method not allowed", allow="GET, POST, HEAD")
    expect("PUT", "/docs/intro", 405, "method not allowed", allow="GET, HEAD")
    expect("GET", "/missing", 404, "not found")
    expect("POST", "/bin/12", 201, "ok", body="ok")
    print(f"ok {client}")


def curl(origin, method, path, body, *, h2=False):
    args = ["curl", "-q", "-sS", "--noproxy", "*", "--max-time", "10", "--include",
            "--http2-prior-knowledge" if h2 else "--http1.1"]
    args += ["--head"] if method == "HEAD" else ["-X", method]
    if body is not None:
        args += ["--data-binary", body]
    response = BytesIO(subprocess.check_output([*args, origin + path]))
    version, status, *_ = response.readline().split()
    if version != (b"HTTP/2" if h2 else b"HTTP/1.1"):
        raise SystemExit(f"FAIL curl {method} {path}: unexpected protocol {version!r}")
    headers = parse_headers(response)
    return [int(status), response.read().decode(), headers.get("Content-Length"), headers.get("Allow")]


def fetch(chrome, method, path, body):
    options = {"method": method, "body": body, "cache": "no-store", "redirect": "error"}
    return chrome.evaluate(f"""fetch({json.dumps(path)}, {json.dumps(options)})
        .then(async r => [r.status, await r.text(), r.headers.get('Content-Length'), r.headers.get('Allow')])
        .catch(String)""")


def both(chrome, origin, where):
    check(f"curl {where}", partial(curl, origin))
    chrome.page("Page.navigate", {"url": origin + "/"})
    chrome.wait("[location.origin, document.body?.textContent]", [origin, "home"], f"opening {origin}")
    check(f"Chrome {where}", partial(fetch, chrome))


@contextmanager
def running(command, **options):
    with subprocess.Popen(command, **options) as process:
        try:
            yield process
        finally:
            process.terminate()


def through_nginx(work, chrome, origin):
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    # Keep even a system nginx's logs, pid and temporary files out of system directories.
    config = work / "nginx.conf"
    config.write_text(f"""daemon off;
master_process off;
pid nginx.pid;
error_log stderr;
events {{}}
http {{
    access_log off;
    client_body_temp_path body;
    proxy_temp_path proxy;
    fastcgi_temp_path fastcgi;
    uwsgi_temp_path uwsgi;
    scgi_temp_path scgi;
    server {{
        listen 127.0.0.1:{port};
        location / {{ proxy_http_version 1.1; proxy_pass {origin}; }}
    }}
}}
""", encoding="ascii")
    with running(["nginx", "-e", "stderr", "-p", work, "-c", config]) as proxy:
        for _ in range(100):
            if proxy.poll() is not None:
                raise SystemExit("nginx failed to start")
            if (work / "nginx.pid").exists():
                both(chrome, f"http://127.0.0.1:{port}", "through nginx")
                return
            time.sleep(0.05)
        raise SystemExit("timed out starting nginx")


def main(work):
    env = {**os.environ, "STACK_OUT": str(work), "STACK_BUILD_ONLY": "1"}
    subprocess.run([STACK / "test.sh", "server"], env=env, check=True)
    program = work / "routes"
    subprocess.run(["rustc", "--edition", "2024", "-D", "warnings", "-L", work,
                    "--extern", "http", "--extern", "server", HERE / "routes.rs", "-o", program], check=True)
    with running([program], stdout=subprocess.PIPE) as server, closing(Chrome(work / "profile")) as chrome:
        origin = f"http://127.0.0.1:{int(server.stdout.readline())}"
        both(chrome, origin, "direct")
        if b"HTTP2" in subprocess.check_output(["curl", "-q", "--version"]):
            check("curl HTTP/2 direct", partial(curl, origin, h2=True))
        else:
            print("skipped HTTP/2: curl has no HTTP/2")
        if shutil.which("nginx"):
            through_nginx(work, chrome, origin)
        else:
            print("skipped proxy: nginx not on PATH")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as folder:
        main(Path(folder))
