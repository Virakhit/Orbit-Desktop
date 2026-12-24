"""Visible release only. Loopback protocol double, real Chrome and Win32 EDIT."""
import sys, subprocess, time, json, threading, re, http.server
import bar_windows as f
from bar_windows import H,u,msg,wait,child,click,label,enter,card
from bar_provider import Handler,model
from bar_scenarios import window
calls=[]
pending=threading.Event()
full="--ask" not in sys.argv
value="Orchid 374"
goal="Go to Details, put Orchid 374 in Title, then put the same in the selected pad."
if "--thai" in sys.argv:
    value="ดอกไม้ 65"
    goal=f"ไปที่ Details แล้วกรอก {value} ใน Title จากนั้นใส่ข้อความเดียวกันในอีกแอป"
elif "--variant" in sys.argv:
    value="Slate 2098"
    goal=f"In this window follow Details, set Title to {value}, then put the same text in the pad."
class Service(Handler):
    def do_GET(self):
        assert self.path=="/v1/models" and not self.headers.get("Authorization")
        calls.append("GET")
        self.reply({"data":[{"id":model,"display_name":"Disposable model"},{"id":"mock-other"}]})
    def do_POST(self):
        body=json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        assert body["model"]==model and not self.headers.get("Authorization")
        prompt=body["messages"][1]["content"][0]["text"]
        if not body.get("tools"):
            calls.append("text")
            return self.reply({"choices":[{"message":{"content":re.search("ORBIT-[A-F0-9]+",prompt).group()},"finish_reason":"stop"}]})
        props=body["tools"][0]["function"]["parameters"]["properties"]
        step={k:props[k]["enum"][0] for k in ("version","job","target","observation","precondition")}
        if step["target"]=="synthetic":
            import base64,io
            from PIL import Image
            image=Image.open(io.BytesIO(base64.b64decode(body["messages"][1]["content"][1]["image_url"]["url"].split(",")[1])))
            colors={(255,0,0):"R",(0,255,0):"G",(0,0,255):"B",(255,255,0):"Y"}
            answer="".join(colors[image.getpixel((32+i*64,40))] for i in range(6))
            op,x,y,text,evidence="answer",0,0,answer,"answer"
        elif step["target"]=="dry-run":
            op,x,y,text,evidence="scroll",int(re.search(r'x=(\d+)',prompt)[1]),80,"down","changed"
        elif step["target"]=="intent":
            op,x,y,text,evidence="plan",0,0,"navigate","answer"
        elif "slow draft" in prompt:
            pending.set()
            time.sleep(2)
            op,x,y,text,evidence="type",0,0,"slow draft","exact_text"
        elif "python.exe (active)" in prompt:
            op,x,y,text,evidence="type",0,0,value,"exact_text"
        elif "Verified Fill" in prompt:
            op,x,y,text,evidence="switch",0,0,"","changed"
        else:
            print("controls",prompt.split("center):")[-1][:280])
            detail='"Details"' in prompt
            name="Details" if detail else "Title"
            m=re.search(('link ' if detail else 'text ' if "--bad-label" in sys.argv else 'edit ')+'"'+name+r'" \((\d+), (\d+)\)',prompt)
            assert m
            x,y=map(int,m.groups())
            op,text,evidence=("invoke","Details\nItem details","changed") if detail else ("fill","Title\n"+value,"exact_text")
        print("reply",op,x,y)
        step.update(x=x,y=y,end_x=0,end_y=0,operation=op,text=text,evidence=evidence)
        calls.append(op)
        response={"tool_calls":[{"type":"function","function":{"name":"orbit_step","arguments":json.dumps(step)}}]}
        self.reply({"choices":[{"message":response,"finish_reason":"stop"}]})
def configure(w):
    provider=child(w,120)
    assert msg(provider,334,3)==3
    msg(w,273,120+(1<<16),provider)
    time.sleep(.3)
    f.shot(w,"fetch")
    combo=child(w,121)
    for _ in range(2):
        time.sleep(.55)
        click(w,216)
        wait(lambda:"2 models" in label(child(w,107)))
        assert msg(combo,326)==2
    assert calls==["GET","GET"]
    assert msg(combo,334,1)==1
    print("selected",label(combo))
    assert label(combo).startswith(model)
    f.shot(w,"catalog")
    click(w,101)
    click(w,104)
    assert calls==["GET","GET"]
    time.sleep(.55)
    click(w,101)
    click(w,103)
    wait(lambda:"answer" in calls)
def show(b,i):
    return bool(u.IsWindowVisible(H(child(b,i))))
def enroll(w,grant):
    f.focus(w)
    time.sleep(.8)
    b=f.bar
    click(b,219)
    click(b,220)
    assert str(f.pid(w)) in card()
    if grant:f.shot(b,"permission-scope")
    click(b,221 if grant else 222)
def scenario():
    f.launch(configure)
    b=f.bar
    f.fixture=subprocess.Popen([sys.executable,f.__file__,"editor"])
    pad=wait(lambda:next(iter(f.visible(f.fixture)),None))
    e=child(pad,301)
    enroll(pad,False)
    server=subprocess.Popen(["node","fixtures/windows-lab.mjs","web","controls"],stdout=subprocess.PIPE,text=True)
    try:
        url=server.stdout.readline().split()[0]
        assert url.startswith("http://127.0.0.1:") and server.stdout.readline().strip()=="visited /a"
        find=lambda:window("OrbitLab-Controls","Chrome_WidgetWin_1")
        w=wait(find,12)
        time.sleep(1)
        enroll(w,full)
        assert show(b,224)==full
        if full:f.shot(b,"full")
        print("goal",goal)
        enter(b,goal)
        decisions=[]
        for _ in range(14):
            wait(lambda:show(b,103) or show(b,110),18)
            t=card()
            if show(b,110):break
            decisions.append(t.splitlines()[0])
            if "--deny" in sys.argv and "Activate and locally" in t:
                before=len(calls)
                click(b,104)
                wait(lambda:show(b,110))
                time.sleep(1.2)
                assert "Declined" in card() and u.GetForegroundWindow()==w
                assert before==len(calls) and label(e)==""
                print("PASS switch denied after two verified operations, no further request or edit")
                return
            if "image once" in t and "chrome.exe" in t:
                x,y,_,_=f.rect(b)
                for a,d,button in [(181,310,2),(200,322,4)]:
                    pt=f.wt.POINT(x+a,y+d)
                    assert u.WindowFromPoint(pt)==b
                    u.SetCursorPos(pt.x,pt.y)
                    u.mouse_event(button,0,0,0,0)
                    time.sleep(.15)
                click(b,210)
            else:
                assert any(v in t for v in ["Plan from","local observation","image once","disposable site","Review this exact","Activate and locally","Type in this blank"])
                click(b,103)
                if "image once" in t and "python.exe" in t and full:
                    wait(lambda:"editor" in label(child(b,107)).lower(),3)
                    f.shot(b,"working")
            time.sleep(.18)
        print("decisions",decisions)
        if "--bad-label" in sys.argv:
            assert "ambiguous" in t and "Previously verified UI steps: 1" in t and label(e)==""
            return
        assert "Verified" in t and label(e)==value and u.GetForegroundWindow()==pad
        assert all(x in calls for x in ["plan","invoke","fill","switch","type"])
        assert "visited /detail" in server.stdout.readline()
        controls=sum(any(k in d for k in ["Review this exact","Activate and locally","Type in this blank"]) for d in decisions)
        assert controls==(0 if full else 4)
        if full:f.shot(b,"complete")
        click(b,110)
        print("Verified Chrome navigation, field readback, app switch, EDIT readback",controls)
        if full:
            f.focus(pad)
            assert f.pid(e)==f.fixture.pid
            empty=f.c.create_unicode_buffer("")
            assert msg(e,12,0,f.c.addressof(empty)) and label(e)==""
            time.sleep(.4)
            enter(b,"Please type: slow draft")
            assert "image once" in card()
            click(b,103)
            assert pending.wait(5)
            count=len(calls)
            click(b,223)
            wait(lambda:show(b,110))
            time.sleep(2.2)
            assert not show(b,224) and len(calls)==count+1 and label(e)==""
            print("revoked, late response suppressed",card())
    finally:
        server.terminate()
        if "w" in locals() and find()==w:u.PostMessageW(H(w),16,0,0)
with http.server.ThreadingHTTPServer(("127.0.0.1",11434),Service) as endpoint:
    threading.Thread(target=endpoint.serve_forever,daemon=True).start()
    try:scenario()
    finally:
        print(calls)
        f.close()
        endpoint.shutdown()
