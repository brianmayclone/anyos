#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""HTTP peer for windows_winhttp.c, windows_internet.c and windows_soap.c. Run on the host: winhttp_server.py [PORT]"""
import gzip, re, sys, time, zlib
from xml.etree import ElementTree
from xml.sax.saxutils import escape
from threading import Event
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    left = b"no"
    gzip_closed = Event()

    def log_message(self, *args):
        pass

    def answer(self, status, body=b"", **fields):
        self.send_response(status)
        for key, value in fields.items():
            for item in value if isinstance(value, list) else [value]:
                self.send_header(key.replace("_", "-"), item)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(body)

    def soap(self, body):
        """Echo of a string and a number; the text "fault" returns a fault."""
        new = self.path == "/soap12"
        ns = "http://www.w3.org/2003/05/soap-envelope" if new else "http://schemas.xmlsoap.org/soap/envelope/"
        kind = self.headers.get("Content-Type", "")
        action = re.search(r'action="([^"]*)"', kind) if new else re.search('"(.*)"', self.headers.get("SOAPAction", ""))
        tree = ElementTree.fromstring(body)
        call = tree.find(f"{{{ns}}}Body/{{urn:echo}}Echo")
        text, number = call.findtext("{urn:echo}text"), int(call.findtext("{urn:echo}number"))
        good = action and action[1] == "urn:echo/Echo" and kind.startswith("application/soap+xml" if new else "text/xml")
        extra = tree.findtext(f"{{{ns}}}Header/{{urn:echo}}Token", "-")
        address = "{http://www.w3.org/2005/08/addressing}"
        if new:
            good = good and tree.findtext(f"{{{ns}}}Header/{address}Action") == "urn:echo/Echo"
            good = good and tree.findtext(f"{{{ns}}}Header/{address}MessageID", "").startswith("urn:uuid:")
        status = 200
        if not good:
            text, status = "bad request", 400
        if text == "fault":
            status, detail = 500, "<e:Problem xmlns:e='urn:echo'><e:number>7</e:number></e:Problem>"
            answer = (f"<s:Fault><s:Code><s:Value>s:Sender</s:Value><s:Subcode><s:Value xmlns:q='urn:q'>q:Deep</s:Value></s:Subcode></s:Code>"
                      f"<s:Reason><s:Text xml:lang='de'>Nein</s:Text></s:Reason><s:Detail>{detail}</s:Detail></s:Fault>" if new else
                      f"<s:Fault><faultcode>s:Client</faultcode><faultstring>Nein</faultstring><detail>{detail}</detail></s:Fault>")
        else:
            probe = self.headers.get("X-Probe", "-")
            answer = (f"<EchoResponse xmlns='urn:echo'><text>{escape(f"{text}|{extra}|{probe}")}</text>"
                      f"<number>{number + 1}</number></EchoResponse>")
        self.answer(status, (f"<?xml version='1.0' encoding='utf-8'?><s:Envelope xmlns:s='{ns}'><s:Header><Seen xmlns='urn:echo'/></s:Header>"
                             f"<s:Body>{answer}</s:Body></s:Envelope>").encode(), X_Answer="42")

    def handle_any(self):
        body = self.rfile.read(int(self.headers.get("Content-Length", 0)))
        path = self.path
        echo = f"{self.command} {path} {self.headers.get('X-Probe', '-')} ".encode() + body
        if path in ("/soap", "/soap12"):
            self.soap(body)
        elif path in ("/coding/gzip", "/coding/deflate", "/coding/gzip/truncated", "/coding/gzip/corrupt",
                     "/coding/gzip/members", "/coding/gzip/members/corrupt",
                     "/coding/gzip/members/truncated", "/coding/deflate/members",
                     "/coding/gzip/no-transform", "/coding/gzip/range", "/coding/gzip/forced"):
            coding = path.split("/")[2]
            if not path.endswith("/forced") and coding not in self.headers.get("Accept-Encoding", "").lower():
                self.answer(406)
                return
            data = bytes(i % 251 for i in range(32769))
            encoded = gzip.compress(data, mtime=0) if coding == "gzip" else zlib.compress(data)
            if "/members" in path:
                # An empty middle member must not signal end of the response.
                if coding == "gzip":
                    encoded = b"".join(gzip.compress(part, mtime=0)
                                       for part in (data[:8192], b"", data[8192:]))
                else:
                    encoded = zlib.compress(data[:8192]) + zlib.compress(data[8192:])
            # Keep Content-Length accurate so only the decoder sees the failure.
            if path.endswith("/truncated"):
                encoded = encoded[:-8]
            elif path.endswith("/corrupt"):
                encoded = encoded[:-8] + bytes([encoded[-8] ^ 1]) + encoded[-7:]
            fields = {}
            if path.endswith("/no-transform"):
                fields["Cache_Control"] = "private, no-transform"
            elif path.endswith("/range"):
                fields["Content_Range"] = f"bytes 0-{len(encoded)-1}/{len(encoded)}"
            self.answer(200, encoded, Content_Encoding=coding, **fields)
        elif path == "/moved":
            self.answer(302, Location="/dir/page?x=1#part")
        elif path == "/dir/page?x=1":
            self.answer(301, Location="other")
        elif path == "/repeat":
            self.answer(307, Location="//%s/echo" % self.headers["Host"])
        elif path == "/loop":
            self.answer(302, Location="/loop")
        elif path == "/passport":
            self.answer(302, Location="/echo", WWW_Authenticate="Passport1.4 ct=1")
        elif path == "/private":
            if self.headers.get("Authorization") == "Basic dXNlcjpwYXNz":
                self.answer(200, b"open")
            else:
                self.answer(401, WWW_Authenticate=['Digest realm="a, Basic b"', 'Negotiate, Basic realm="x"'])
        elif path == "/cookies/set":
            self.answer(302, Location="/cookies/show", Set_Cookie=[
                "sid=1; Path=/cookies; HttpOnly", "root=2; Path=/", "gone=3; Max-Age=0",
                "late=4; Expires=Sunday, 09-Nov-94 08:49:37 GMT", "safe=5; Secure", "alien=6; Domain=example.com"])
        elif path == "/cookies/show" or path == "/show":
            self.answer(200, self.headers.get("Cookie", "none").encode())
        elif path == "/slow":
            time.sleep(1)
            self.answer(200, b"late")
        elif path == "/long":
            # Longer than the limit of 30 seconds that programs have by default.
            self.send_response(200)
            self.send_header("Content-Length", "45")
            self.end_headers()
            for _ in range(45):
                self.wfile.write(b".")
                time.sleep(1)
        elif path in ("/drip", "/stall"):
            # Pieces with pauses, or one piece and then nothing.
            self.send_response(200)
            self.send_header("Content-Length", "6")
            self.end_headers()
            for n in range(6):
                self.wfile.write(b"%d" % n)
                time.sleep(1.2 if path == "/drip" else 15)
        elif path == "/peer":
            self.answer(200, str(self.client_address[1]).encode())
        elif path == "/hangup":
            # The end of the connection comes without notice.
            self.answer(200, str(self.client_address[1]).encode())
            self.close_connection = True
        elif path in ("/leave", "/coding/gzip/leave"):
            # Hold back the end until the client abandons the request.
            compressed = path != "/leave"
            if compressed:
                Handler.gzip_closed.clear()
                data = gzip.compress(bytes(i % 251 for i in range(32769)), mtime=0)
            else:
                Handler.left = b"no"
            self.send_response(200)
            if compressed:
                self.send_header("Content-Encoding", "gzip")
            self.send_header("Content-Length", str(len(data)) if compressed else "9")
            self.end_headers()
            self.wfile.write(data[:-8] if compressed else b"0")
            self.connection.settimeout(20)
            try:
                closed = not self.connection.recv(1)
            except ConnectionError:
                closed = True
            except TimeoutError:
                closed = False
            if closed:
                if compressed:
                    Handler.gzip_closed.set()
                else:
                    Handler.left = b"yes"
            self.close_connection = True
        elif path == "/coding/gzip/left":
            self.answer(200, b"closed" if Handler.gzip_closed.wait(5) else b"open")
        elif path == "/left":
            self.answer(200, Handler.left)
        elif path == "/large":
            self.answer(200, bytes(i % 251 for i in range(300000)))
        else:
            self.answer(200, echo, Set_Cookie=["a=1", "b=2"])

    do_GET = do_POST = do_PUT = do_HEAD = handle_any


ThreadingHTTPServer(("127.0.0.1", int(sys.argv[1]) if len(sys.argv) > 1 else 8791), Handler).serve_forever()
