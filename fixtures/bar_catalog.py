"""Manual, no-key setup test on a disposable profile. No POST is expected."""
import http.server, threading, subprocess, os, tempfile, time, sys
import bar_windows as f
from bar_windows import H,u,child,label,msg,wait,click,write
from bar_provider import Handler
calls=[]
class Catalog(Handler):
    def do_POST(self):
        calls.append("POST")
        self.send_error(400)
    def do_GET(self):
        assert self.path=="/v1/models" and not self.headers.get("Authorization")
        calls.append("GET")
        if len(calls)==1:
            self.send_error(401,"SENSITIVE FIXTURE ERROR")
        elif len(calls)==2:
            self.reply({"data":[{"id":"local-a","display_name":"Indigo"},{"id":"local-b","display_name":"Pear"}]})
        elif len(calls)==3:
            self.reply({"data":[{"id":"local-c","display_name":"Citrus"}]})
        else:
            time.sleep(1.3)
            self.reply({"data":[{"id":"late"}]})
def test():
    f.app=subprocess.Popen([os.environ['ORBIT_TEST_EXE']],env={**os.environ,'LOCALAPPDATA':tempfile.mkdtemp(prefix="OrbitCatalog-")})
    w=wait(lambda:next((w for w in f.visible(f.app) if label(w)=="Orbit · Model Setup"),None))
    f.focus(w)
    def select(index):
        p=child(w,120)
        assert msg(p,334,index)==index
        msg(w,273,120+(1<<16),p)
        time.sleep(.3)
    def fetch():
        time.sleep(.6)
        click(w,216)
    status=child(w,107)
    combo=child(w,121)
    select(3)
    fetch()
    wait(lambda:"denied" in label(status))
    assert "SENSITIVE" not in label(status)
    print("401 classified without echo",label(status))
    fetch()
    wait(lambda:msg(combo,326)==2)
    # Type into the editable child of the real combo.
    edit=u.FindWindowExW(H(combo),None,"Edit",None)
    assert edit and f.pid(edit)==f.app.pid
    for ch in "pear":
        msg(edit,258,ord(ch),1)
        time.sleep(.12)
    print("filtered",label(combo),msg(combo,326))
    assert msg(combo,326)==1
    msg(combo,335,0,0)
    assert msg(combo,334,0)==0 and label(combo).startswith("local-b")
    fetch()
    wait(lambda:"1 models" in label(status))
    assert msg(combo,334,0)==0 and label(combo).startswith("local-c")
    select(0)
    assert not u.IsWindowVisible(H(child(w,216))) and msg(combo,326)==0
    select(3)
    fetch()
    wait(lambda:"Fetching" in label(status))
    click(w,102)
    time.sleep(1.6)
    assert msg(combo,326)==0
    write(w,121,"manual-model")
    click(w,101)
    click(w,104)
    assert calls==["GET"]*4 and "declined" in label(status)
    print("PASS refresh, invalidation, cancelled late result, manual ID, decline",calls)
with http.server.ThreadingHTTPServer(("127.0.0.1",11434),Catalog) as server:
    threading.Thread(target=server.serve_forever,daemon=True).start()
    try:test()
    finally:f.close();server.shutdown()
