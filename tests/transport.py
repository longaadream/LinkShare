"""Transport checks. Only loopback is exposed. Set LIVE=1 to check real destinations."""
import os,subprocess,unittest,socket,ssl,contextlib,base64,struct,threading,json,time
from pathlib import Path
exe=Path(os.getenv("CARGO_TARGET_DIR","target"))/os.getenv("LINKSHARE_TEST_PROFILE","debug")/"examples"/("verify.exe" if os.name=="nt" else "verify")
L="127.0.0.1"
def exact(c,n):
    d=b""
    while len(d)<n:
        b=c.recv(n-len(d))
        if not b: raise EOFError
        d+=b
    return d
def header(c):
    d=b""
    while not d.endswith(b"\r\n\r\n") and len(d)<32000:d+=exact(c,1)
    return d
def conn(p):return socket.create_connection((L,p),timeout=14)
def negotiate(c):
    c.sendall(bytes([5,1,0]));assert exact(c,2)==bytes([5,0])
def socks(c,request=b"\x01\x08\x08\x08\x08\x01\xbb",cmd=1):
    negotiate(c);c.sendall(bytes([5,cmd,0])+request);return exact(c,10)
def dns_packet():
    return b"\0\0\0\1\1\1\1\1\0\x35"+struct.pack("!6H",1874,256,1,0,0,0)+b"\x07example\x03com\0\0\1\0\1"
@contextlib.contextmanager
def server():
    with socket.socket() as ls:
        ls.bind((L,0));ls.listen();ls.settimeout(6);yield ls
@contextlib.contextmanager
def relay(kind,port=7890,auth=False,udp="follow"):
    assert exe.is_file(),"Rust relay is not available yet"
    p=subprocess.Popen([str(exe),kind,str(port),str(int(auth)),udp],stdin=subprocess.PIPE,stdout=subprocess.PIPE,encoding="utf8")
    try:
        line=p.stdout.readline()
        assert line.startswith("OK "),line
        yield int(line.split()[1])
    finally:
        p.communicate("stop\n",timeout=5)
        assert p.returncode==0
def accept(s):
    a=s.accept()[0];a.settimeout(5);return a
class Test(unittest.TestCase):
    def test_HTTP_basic_works_for_non_game_TCP(self):
        with server() as h,relay('http',h.getsockname()[1],True) as r,conn(r) as c:
            c.sendall(b"CONNECT www.example.com:8443 HTTP/1.1\r\nHost: www.example.com:8443\r\n\r\nhello")
            with accept(h) as a:
                req=header(a)
                self.assertIn(b'CONNECT www.example.com:8443 ',req)
                self.assertIn(b"Proxy-Authorization: Basic "+base64.b64encode(b"alice:session"),req)
                a.sendall(b"HTTP/1.1 200 OK\r\n\r\nworld")
                self.assertIn(b" 200 ",header(c))
                self.assertEqual(exact(c,5),b"world");self.assertEqual(exact(a,5),b"hello")
    def test_socks_auth_converts_web_request(self):
        with server() as h,relay('socks5',h.getsockname()[1],True) as r,conn(r) as c:
            c.sendall(b"POST http://example.org:8080/test?q=yes HTTP/1.1\r\nHost: example.org:8080\r\nProxy-Authorization: hidden\r\nContent-Length: 3\r\n\r\nxyz")
            with accept(h) as a:
                self.assertEqual(exact(a,3),b"\5\1\2");a.sendall(b"\5\2")
                self.assertEqual(exact(a,15),b"\1\5alice\7session");a.sendall(b"\1\0")
                self.assertEqual(exact(a,18),b"\5\1\0\3\x0bexample.org\x1f\x90")
                a.sendall(b"\x05"+b"\0\0\1"+bytes(6))
                req=header(a)
                self.assertTrue(req.startswith(b"POST /test?q=yes HTTP/1.1\r\n"))
                self.assertNotIn(b"hidden",req)
                self.assertEqual(exact(a,3),b"xyz")
                a.sendall(b"HTTP/1.1 201 Created\r\nContent-Length: 0\r\n\r\n")
                self.assertIn(b"201",header(c))
    def test_unauthorized_http_does_not_fall_back_to_direct(self):
        with server() as h,relay('http',h.getsockname()[1]) as r,conn(r) as c:
            negotiate(c);c.sendall(b"\5\1\0\1"+socket.inet_aton("1.1.1.1")+b"\1\xbb")
            with accept(h) as a:
                self.assertIn(b"1.1.1.1:443",header(a))
                a.sendall(b"HTTP/1.1 407 Auth Required\r\n\r\n")
                self.assertNotEqual(exact(c,2)[1],0)
    def test_tls_proxy_denies_untrusted_plain_response(self):
        with server() as h,relay("https",h.getsockname()[1],True) as r,conn(r) as c:
            c.sendall(b"CONNECT example.com:443 HTTP/1.1\r\nHost: example.com:443\r\n\r\n")
            with accept(h) as upstream:
                hello=upstream.recv(8192)
                self.assertEqual(hello[:1],b"\x16")
                self.assertNotIn(b"Proxy-Authorization",hello)
                self.assertNotIn(base64.b64encode(b"alice:session"),hello)
                upstream.sendall(b"HTTP/1.0 200 OK\r\n\r\n")
            self.assertIn(b" 502 ",header(c))
    def test_invalid_inputs_do_not_open_upstream(self):
        with server() as h,relay('socks5',h.getsockname()[1]) as r:
            for request in [b"CONNECT 127.0.0.1:80 HTTP/1.1\r\n\r\n",b"GET http://example.com/ HTTP/1.1\r\nHost: 10.0.0.1\r\n\r\n"]:
                with conn(r) as c:
                    c.sendall(request);self.assertIn(b" 403 ",header(c))
            with conn(r) as c:self.assertNotEqual(socks(c,b"\1\x7f\0\0\1\1\xbb")[1],0)
            h.settimeout(.25)
            with self.assertRaises(TimeoutError):h.accept()
    def test_udp_datagrams_roundtrip_and_control_close(self):
        with socket.socket(2,2) as h,server() as m,relay('socks5',m.getsockname()[1]) as r,conn(r) as c,socket.socket(2,2) as u:
            h.bind((L,0));h.settimeout(3)
            negotiate(c);c.sendall(b"\5\3\0\1"+bytes(6))
            with accept(m) as a:
                self.assertEqual(exact(a,3),b"\5\1\0");a.sendall(b"\5\0")
                self.assertEqual(exact(a,10)[:4],b"\5\3\0\1")
                a.sendall(b"\5\0\0\1"+bytes(4)+struct.pack("!H",h.getsockname()[1]))
                b=exact(c,10);self.assertEqual(b[:4],b"\5\0\0\1")
                u.settimeout(3);addr=(L,int.from_bytes(b[-2:],"big"))
                msg=b"\0\0\0\1"+socket.inet_aton("8.8.8.8")+struct.pack("!H",3074)+b"udp"
                u.sendto(msg,addr);data,remote=h.recvfrom(1024);self.assertEqual(data,msg)
                h.sendto(data+b"reply",remote);self.assertEqual(u.recv(1024),msg+b"reply")
                c.close();a.settimeout(4);self.assertEqual(a.recv(1),b"")
    def test_http_dns_mode_no_udp_bypass(self):
        with server() as h,relay("http",h.getsockname()[1]) as r,conn(r) as c,socket.socket(2,2) as u:
            a=socks(c,b"\1"+bytes(6),3);self.assertEqual(a[1],0)
            addr=(L,int.from_bytes(a[-2:],"big"))
            u.sendto(b"\0\0\0\1\1\1\1\1\1\xbbnotdns",addr)
            h.settimeout(.3)
            with self.assertRaises(TimeoutError):h.accept()
            h.settimeout(4);u.sendto(dns_packet(),addr)
            with accept(h) as upstream:self.assertIn(b"CONNECT cloudflare-dns.com:443",header(upstream))
    @unittest.skipUnless(os.getenv("LIVE"),'live network')
    def test_real_proxy_protocols(self):
        for kind,udp in [('auto','follow'),('socks5','follow'),('http','follow'),('direct','follow')]:
            with self.subTest(kind=kind),relay(kind,udp=udp) as r,conn(r) as c:
                host='example.com' if kind!='direct' else 'www.microsoft.com'
                c.sendall(f"CONNECT {host}:443 HTTP/1.1\r\nHost: {host}:443\r\n\r\n".encode())
                self.assertIn(b" 200 ",header(c))
                with ssl.create_default_context().wrap_socket(c,server_hostname=host) as tls:
                    tls.sendall(f'GET / HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n'.encode())
                    self.assertTrue(header(tls).startswith(b"HTTP/"))
            if kind!='direct':
                with self.subTest(kind=kind,mode="DNS"),relay(kind,udp=udp) as r,conn(r) as c,socket.socket(2,2) as u:
                    a=socks(c,b"\1"+bytes(6),3); self.assertEqual(a[1],0)
                    u.settimeout(14);u.sendto(dns_packet(),(L,int.from_bytes(a[-2:],"big")))
                    resp=u.recv(4096); self.assertEqual(resp[10:12],dns_packet()[10:12]);self.assertGreater(int.from_bytes(resp[16:18],"big"),0)
if __name__=="__main__": unittest.main(verbosity=2)
