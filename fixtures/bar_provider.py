"""Standalone, no-key loopback mock. Bind the Ollama port before launching.
Only opt-in disposable editor frames. Never run alongside a real local model.
"""
import base64,io,json,re,threading,time,http.server,sys,subprocess
from PIL import Image
import bar_windows as f
from bar_windows import H,u,msg,wait,child,click,write,label,enter,card,done
model='orbit-disposable'
calls=[]
readiness_only='--readiness' in sys.argv
scroll_lines=[]
posts=[]
delayed=threading.Event()
class Handler(http.server.BaseHTTPRequestHandler):
    def log_message(self,*a):pass
    def reply(self,v):
        b=json.dumps(v).encode()
        self.send_response(200)
        self.send_header("Content-Type","application/json")
        self.send_header("Content-Length",str(len(b)))
        self.end_headers()
        try:self.wfile.write(b)
        except (ConnectionError,OSError):pass
    def do_GET(self):
        assert self.path=='/v1/models'
        calls.append('metadata')
        if readiness_only and calls.count('metadata')==1:
            delayed.set()
            time.sleep(1.8)
        self.reply({'data':[{'id':model}]})
    def do_POST(self):
        posts.append(time.monotonic())
        body=json.loads(self.rfile.read(int(self.headers['Content-Length'])))
        assert body["model"]==model and not self.headers.get("Authorization")
        parts=body["messages"][1]["content"]
        text=parts[0]['text']
        if len(parts)==1 and body.get("tools"):
            schema=body["tools"][0]["function"]["parameters"]['properties']
            step={k:schema[k]['enum'][0] for k in ('version','job','target','observation','precondition')}
            assert step["target"]=="dry-run"
            calls.append("action")
            step.update(x=int(re.search(r'x=(\d+)',text)[1]),y=80,end_x=0,end_y=0,operation="scroll",text="down",evidence="changed")
            response={'tool_calls':[{'type':'function','function':{'name':'orbit_step','arguments':json.dumps(step)}}]}
        elif len(parts)==1:
            calls.append('text')
            match=re.search(r'ORBIT-[A-F0-9]+',text)
            response={'content':match.group() if match else 'Received '+text}
        else:
            im=Image.open(io.BytesIO(base64.b64decode(parts[1]["image_url"]["url"].split(",")[1]))).convert("RGB")
            schema=body["tools"][0]["function"]["parameters"]['properties']
            step={k:schema[k]['enum'][0] for k in ('version','job','target','observation','precondition')}
            step.update(x=0,y=0,end_x=0,end_y=0,operation="answer",evidence="answer")
            if step['target']=='synthetic':
                calls.append('challenge')
                colors={(255,0,0):"R",(0,255,0):"G",(0,0,255):"B",(255,255,0):"Y"}
                step.update(text=''.join(colors[im.getpixel((32+i*64,40))] for i in range(6)))
            elif 'Scroll down three pages' in text:
                assert im.getpixel((70,22))==(0,0,0)
                scroll_lines.append(msg(scroll_editor,0xce))
                calls.append("scroll snapshot")
                if len(scroll_lines)<=3:
                    step.update(operation="scroll",x=200,y=200,text="down",evidence="changed")
                else:
                    step.update(text="End of requested page sequence")
            elif 'slow draft' in text:
                calls.append("delayed type")
                delayed.set()
                time.sleep(2.5)
                step.update(operation="type",text="slow draft",evidence="exact_text")
            elif "write the following" in text:
                calls.append("reviewed edit")
                payload=text.split("write the following: ",1)[1].split("\nImage",1)[0]
                step.update(operation="type",text=payload,evidence="exact_text")
            else:
                assert im.size==(660,400) and im.getpixel((70,22))==(0,0,0)
                calls.append('masked')
                if step["observation"]==1:step.update(operation="wait",text="",evidence="refresh")
                else:step.update(text="Masked sample observed")
            if readiness_only:step.update(text="wrong challenge")
            response={'tool_calls':[{'type':'function','function':{'name':'orbit_step','arguments':json.dumps(step)}}]}
        self.reply({'choices':[{'message':response,'finish_reason':'stop'}],'usage':{'prompt_tokens':7,'completion_tokens':3,'total_tokens':10}})
def configure(w):
    combo=child(w,120)
    msg(w,273,120+(1<<16),combo) if msg(combo,334,3)==3 else sys.exit(2)
    time.sleep(.25)
    write(w,121,model)
    click(w,101)
    wait(lambda:u.IsWindowVisible(H(child(w,104))))
    click(w,104)
    assert not calls
    click(w,101)
    wait(lambda:u.IsWindowVisible(H(child(w,103))))
    click(w,103)
    if readiness_only:
        assert delayed.wait(3)
        click(w,102)
        wait(lambda:'cancelled' in label(child(w,107)).lower())
        time.sleep(2)
        assert calls==['metadata'] and f.visible(f.app)==[w]
        print("Cancelled metadata and rejected late response")
        click(w,101)
        click(w,103)
        wait(lambda:u.IsWindowVisible(H(child(w,101))))
        print("failed PNG",label(child(w,107)))
        assert calls==['metadata','metadata','text','challenge'] and f.visible(f.app)==[w]
        click(w,203)
        assert msg(child(w,203),240)==1
        click(w,101)
        click(w,103)
    time.sleep(.5)
    print("preflight",calls,label(child(w,107)))
def ask_window():
    assert 'local observation' in card()
    click(f.bar,103)
    wait(lambda:'image once' in label(child(f.bar,143)) or u.IsWindowVisible(H(child(f.bar,110))))
    assert "image once" in card()
def samples(b):
    time.sleep(.25)
    x,y,_,_=f.rect(b)
    for a,d,button in [(35,252,2),(110,285,4)]:
        pt=f.wt.POINT(x+a,y+d)
        assert u.WindowFromPoint(pt)==b
        u.SetCursorPos(pt.x,pt.y)
        u.mouse_event(button,0,0,0,0)
        time.sleep(.15)
    click(b,210)
def test():
    global scroll_editor
    f.launch(configure)
    b=f.bar
    if readiness_only:
        assert calls[-2:]==['metadata','text'] and len(posts)==3
        enter(b,"Inspect this window")
        assert 'Text only' in done() and len(posts)==3
        enter(b,"Explain fractions")
        assert 'composer text' in card()
        click(b,103)
        assert 'Received Explain fractions' in done() and len(posts)==4
        print("explicit text only, visual request blocked, text verified")
        f.close()
        assert f.app.poll()==0
        count=len(calls)
        f.app=subprocess.Popen(f.app.args,env={**f.os.environ,'LOCALAPPDATA':f.profile})
        w=wait(lambda:next((w for w in f.visible(f.app) if label(w)=="Orbit · Model Setup"),None))
        time.sleep(.7)
        assert msg(child(w,120),327)==3 and label(child(w,121))==model
        assert msg(child(w,203),240)==1 and f.visible(f.app)==[w] and len(calls)==count
        print("restarted in Setup with model and text-only preference, no new mock request")
        return
    assert calls==['metadata','text','challenge','action']
    f.fixture=subprocess.Popen([sys.executable,f.__file__,'editor'])
    w=wait(lambda:next(iter(f.visible(f.fixture)),None))
    e=child(w,301)
    f.focus(w)
    time.sleep(.7)
    enter(b,"Inspect this window")
    ask_window()
    samples(b)
    assert 'Masked sample observed' in done() and calls.count('masked')==2
    for stop in (False,True)*(10 if '--stress' in sys.argv else 1):
        delayed.clear()
        enter(b,"Please type: slow draft")
        ask_window()
        click(b,103)
        assert delayed.wait(4),label(child(b,143))
        if stop:
            click(b,102)
            assert 'Stopped' in done()
        else:
            enter(b,"Actually, what is two plus two?")
            time.sleep(.3)
            assert 'composer text' in card()
            click(b,103)
            assert 'Received' in done()
        time.sleep(2.7)
        assert not label(e) and f.rect(b)[3]==42
        print('no stale effect',stop)
    expected="UI contract 527 สวัสดี"
    enter(b,"Please write the following: "+expected)
    ask_window()
    click(b,103)
    assert expected in card()
    click(b,103)
    assert "Verified" in done() and label(e)==expected
    print("model proposal and editor verified")
    if "--stress" in sys.argv: return  # respect the default session budget
    before=len(posts)
    enter(b,"Inspect this window")
    ask_window()
    assert f.pid(w)==f.fixture.pid
    def set_document(value):
        assert f.pid(e)==f.fixture.pid
        s=f.c.create_unicode_buffer(value)
        assert msg(e,12,0,f.c.addressof(s)) and label(e)==value
    set_document("New content after preview")
    click(b,103)
    assert 'changed before send' in done() and len(posts)==before
    print("stale pixels blocked before send")
    scroll_editor=e
    data="\r\n".join(f"Line {n:03d} in this disposable document" for n in range(105))
    set_document(data)
    msg(e,0xb1,0,0)
    msg(e,0x115,6)
    time.sleep(.5)
    enter(b,"Scroll down three pages")
    ask_window()
    samples(b)
    for _ in range(3):
        assert "Scroll" in card()
        click(b,103)
    result=done()
    print("first visible lines",scroll_lines)
    assert len(scroll_lines)==4 and all(y>x for x,y in zip(scroll_lines,scroll_lines[1:]))
    assert "3 UI steps dispatched" in result and label(e)==data
if __name__=="__main__":
    with http.server.ThreadingHTTPServer(('127.0.0.1',11434),Handler) as server:
        threading.Thread(target=server.serve_forever,daemon=True).start()
        try:test()
        finally:
            print("mock calls",calls)
            f.close()
            server.shutdown()
