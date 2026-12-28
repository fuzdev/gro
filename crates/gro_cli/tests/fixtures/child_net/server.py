# The server `cases.js` starts, for the binary's tests: `server.js` in Python, which a program's
# box runs as it is.
import http.server, os, socket, sys, time, json, urllib.parse

host, port, wait = sys.argv[1], int(sys.argv[2]), float(sys.argv[3])


class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        path, _, query = self.path.partition('?')
        body = b''
        if path == '/to':
            self.send_response(302)
            self.send_header('Location', urllib.parse.unquote(query))
        else:
            self.send_response(200)
            if path == '/pid':
                body = str(os.getpid()).encode()
            elif path == '/seen':
                body = json.dumps({
                    name: self.headers.get(name) for name in ['host', 'referer', 'user-agent']
                }).encode()
            else:
                body = b'answered'
        self.send_header('Content-Length', str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *args):
        pass


class Server(http.server.ThreadingHTTPServer):
    address_family = socket.AF_INET6 if ':' in host else socket.AF_INET

    def server_bind(self):
        # `HTTPServer`'s looks the host's name up
        self.socket.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        self.socket.bind(self.server_address)
        self.server_address = self.socket.getsockname()


if wait:
    print(port, flush=True)
    time.sleep(wait)
server = Server((host, port), Handler)
print(server.server_address[1], flush=True)
server.serve_forever()
