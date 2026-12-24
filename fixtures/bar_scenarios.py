"""Run only with an unoccupied test desktop. Each scenario starts a fresh Orbit process."""
import bar_windows as f
from bar_windows import u,child,label,wait,click,allow,done,card,enter,H,msg,wt,c,subprocess,time,sys,pid,rect
import tempfile,hashlib,pathlib,re,os
def window(name,cls):
    result=[]
    @c.WINFUNCTYPE(wt.BOOL,H,c.c_ssize_t)
    def enum(w,l):
        b=c.create_unicode_buffer(100)
        u.GetClassNameW(H(w),b,100)
        if b.value==cls and u.IsWindowVisible(H(w)):
            s=c.create_unicode_buffer(260)
            u.GetWindowTextW(H(w),s,260)
            if s.value.startswith(name):result.append(w)
        return True
    u.EnumWindows(enum,0)
    if len(result)==1:return result[0]
def exercise_external(web,variant=0):
    if web:
        server=subprocess.Popen(['node','fixtures/windows-lab.mjs','web',('base','second','third','missing')[variant]],stdout=subprocess.PIPE,text=True)
        url=server.stdout.readline().split()[0]
        assert url.startswith("http://127.0.0.1:")
        name,cls=('OrbitLab-Source' if variant!=3 else 'OrbitLab-Unavailable'),'Chrome_WidgetWin_1'
    else:
        folder=pathlib.Path(tempfile.mkdtemp(prefix="OrbitBar-"))
        count=(3,1,6)[variant]
        for name in (["one.pdf","two.pdf","три.PDF","four.pdf","five.pdf","six.pdf"][:count]+["note.txt","photo.jpg"]):
            (folder/name).write_text("synthetic "+name)
        def manifest():
            return {p.name:hashlib.sha256(p.read_bytes()).hexdigest() for p in folder.iterdir()}
        original=manifest()
        subprocess.Popen([os.path.join(os.environ["WINDIR"],'explorer.exe'),'/n,',str(folder)])
        name,cls=folder.name,'CabinetWClass'
    try:
        w=wait(lambda:window(name,cls),12)
        time.sleep(1.5)
        assert window(name,cls)==w
        if not web:u.SetWindowPos(H(w),None,130,270,1000,650,4)
        time.sleep(.4)
        assert u.GetForegroundWindow()==w,"Activate the disposable target"
        for command in (['Read the price','ราคาตอนนี้','What price is visible?'] if web else ['Count PDFs','มี PDF กี่ไฟล์','How many PDF names are visible?']):
            assert u.GetForegroundWindow()==w
            enter(f.bar,command)
            allow('local observation')
            result=done()
            if not web:
                assert f"Verified {count} PDF" in result
            elif variant==3:
                assert "Cannot verify" in result and "USD" not in result
            else:
                amount,date=(("42","2026-01-01"),("317","2026-10-24"),("9","2025-09-09"))[variant]
                assert url in result and date in result and amount+" USD" in result
            print("verified",command)
            time.sleep(.6)
    finally:
        if not web:
            assert manifest()==original
            print("manifest unchanged",True)
        else:server.terminate()
        if "w" in locals() and w==window(name,cls):u.PostMessageW(H(w),16,0,0)
def open_folder():
    with tempfile.TemporaryDirectory(prefix="OrbitInventory-") as inside:
        folder=pathlib.Path(inside)
        names=["sample.pdf","report.PDF","other.txt"]
        for name in names:(folder/name).write_text("synthetic")
        try:
            enter(f.bar,"Count PDFs in folder: "+inside)
            allow("Open this disposable folder")
            wait(lambda:u.IsWindowVisible(H(child(f.bar,143))),35)
            allow("local observation")
            result=done()
            assert "Verified 2 PDF" in result and all(name in result for name in names[:2])
            assert sorted(p.name for p in folder.iterdir())==sorted(names)
            print("folder launch and names verified")
        finally:
            w=window(folder.name,"CabinetWClass")
            if w:
                print("disposable Explorer bounds",rect(w))
                u.PostMessageW(H(w),16,0,0)
            time.sleep(.5)
def display():
    enter(f.bar,"Please open Settings and read my display resolution")
    allow("Local capture")
    wait(lambda:u.IsWindowVisible(H(child(f.bar,143))),14)
    assert "Settings > System > Display" in card()
    allow("Approve one click")
    result=done()
    assert f"{u.GetSystemMetrics(0)} × {u.GetSystemMetrics(1)} pixels" in result and "Verified" in result
def shortcut(key):
    for i in [17,18,key]:u.keybd_event(i,0,0,0)
    for i in [key,18,17]:u.keybd_event(i,0,2,0)
    time.sleep(.22)
def negative():
    f.fixture=subprocess.Popen([sys.executable,f.__file__,'editor'])
    w=wait(lambda:next(iter(f.visible(f.fixture)),None))
    e=child(w,301)
    f.focus(w)
    time.sleep(.6)
    b=f.bar
    click(b,137)
    assert "microphone clip" in card()
    click(b,104)
    assert "declined" in done().lower()
    assert u.GetForegroundWindow()==w
    shortcut(79)
    assert u.GetForegroundWindow()==b
    enter(b,'Type: never submit')
    assert 'local observation' in card()
    click(b,104)
    assert "declined" in done().lower() and label(e)==''
    enter(b,"type: superseded")
    assert 'local observation' in card()
    enter(b,"Actually, type: replacement")
    time.sleep(.35)
    allow('local observation')
    assert 'replacement' in card()
    click(b,102)
    assert 'Stopped' in done() and label(e)==''
    enter(b,'Type: never redirect')
    allow('local observation')
    assert "Type in" in card()
    decoy=subprocess.Popen([sys.executable,f.__file__,'editor'])
    try:
        other=wait(lambda:next(iter(f.visible(decoy)),None))
        u.SetWindowPos(H(other),None,1080,450,660,400,4)
        f.focus(other)
        time.sleep(.35)
        click(b,103)
        assert "Stopped" in done()
        assert not label(e) and not label(child(other,301))
        print("decoy and target both blank")
    finally:
        decoy.terminate()
        decoy.wait(3)
    f.focus(w)
    time.sleep(.4)
    enter(b,'Type: stale')
    allow('local observation')
    assert "Type in" in card()
    u.SetWindowPos(H(w),None,240,330,670,405,4)
    click(b,103)
    assert "Stopped" in done()
    assert label(e)==''
    time.sleep(.4)
    enter(b,"Read the visible controls")
    allow('local observation')
    assert 'Notes' in done()
    enter(b,"check again")
    allow('local observation')
    assert 'Notes' in done()
    enter(b,"Type: "+"delayed "*18)
    allow('local observation')
    assert 'Type in' in card()
    click(b,103)
    wait(lambda:len(label(e))>0)
    shortcut(35)
    after=label(e)
    assert 'Stopped' in done()
    time.sleep(1.1)
    assert label(e)==after
    print("Stop stable prefix",len(after))
    assert 0<len(after)<140
    assert f.visible(f.app)==[b]
def tray():
    class Ident(c.Structure):
        _fields_=[('size',c.c_uint),('hwnd',H),('id',c.c_uint),('guid',c.c_byte*16)]
    ident=Ident(c.sizeof(Ident),f.setup,1)
    time.sleep(1.3)
    r=wt.RECT()
    shell=c.windll.shell32
    code=shell.Shell_NotifyIconGetRect(c.byref(ident),c.byref(r))
    print("Tray icon",code,r.left,r.top,r.right,r.bottom)
    assert code>=0
    if code==0:
        # The shell reports the hidden-icons chevron until overflow is open.
        ps="""Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes,WindowsBase
$root=[System.Windows.Automation.AutomationElement]::FromHandle([IntPtr]::new(%d))
$root.FindAll([System.Windows.Automation.TreeScope]::Descendants,[System.Windows.Automation.Condition]::TrueCondition) | Where-Object {$_.Current.Name -like '*hidden icons*'} | ForEach-Object { $_.Current.BoundingRectangle.ToString() }""" % u.FindWindowW('Shell_TrayWnd',None)
        chevron=subprocess.check_output(['pwsh','-NoProfile','-NonInteractive','-Command',ps],text=True).strip()
        if chevron==f"{r.left},{r.top},{r.right-r.left},{r.bottom-r.top}":
            u.SetCursorPos((r.left+r.right)//2,(r.top+r.bottom)//2)
            u.mouse_event(2,0,0,0,0);u.mouse_event(4,0,0,0,0)
            time.sleep(.55)
            assert shell.Shell_NotifyIconGetRect(c.byref(ident),c.byref(r))==0
            print("overflow",r.left,r.top,r.right,r.bottom)
            assert r.bottom<1032
        x=(r.left+r.right)//2
        y=(r.top+r.bottom)//2
        pt=wt.POINT(x,y)
        u.SetCursorPos(x,y)
        time.sleep(.85)
        tip=u.FindWindowW("tooltips_class32",None)
        b=c.create_unicode_buffer(512)
        if tip:u.GetWindowTextW(H(tip),b,512)
        print("Orbit tooltip",b.value.startswith("Orbit"),"foreground",u.GetForegroundWindow())
        assert shell.Shell_NotifyIconGetRect(c.byref(ident),c.byref(r))==0 and r.left<=x<r.right and r.top<=y<r.bottom
        u.mouse_event(8,0,0,0,0);u.mouse_event(16,0,0,0,0)
        time.sleep(.3)
        menu=u.FindWindowW("#32768",None)
        print("menu owner",pid(menu), f.app.pid, u.GetForegroundWindow(),f.bar)
        assert menu and pid(menu)==f.app.pid
        handle=msg(menu,0x1e1)
        print("menu",menu,handle)
        index=None
        for n in range(u.GetMenuItemCount(H(handle))):
            buffer=c.create_unicode_buffer(120)
            u.GetMenuStringW(H(handle),n,buffer,120,1024)
            print(buffer.value)
            if buffer.value=="Settings":index=n
        assert index is not None
        item=wt.RECT()
        assert u.GetMenuItemRect(None,H(handle),index,c.byref(item))
        pt=wt.POINT((item.left+item.right)//2,(item.top+item.bottom)//2)
        u.SetCursorPos(pt.x,pt.y)
        assert pid(u.WindowFromPoint(pt))==f.app.pid
        u.mouse_event(2,0,0,0,0);u.mouse_event(4,0,0,0,0)
        wait(lambda:f.visible(f.app)==[f.setup])
        click(f.setup,101)
        wait(lambda:f.visible(f.app)==[f.bar])
        print("tray Settings and relaunch verified")
def latency():
    f.fixture=subprocess.Popen([sys.executable,f.__file__,'editor'])
    w=wait(lambda:next(iter(f.visible(f.fixture)),None))
    f.focus(w)
    time.sleep(.5)
    readings=[]
    for _ in range(31):
        assert u.GetForegroundWindow()==w
        start=time.perf_counter()
        for i in [17,18,79]:u.keybd_event(i,0,0,0)
        for i in [79,18,17]:u.keybd_event(i,0,2,0)
        while u.GetForegroundWindow()!=f.bar:
            assert time.perf_counter()-start<1
            time.sleep(.001)
        readings.append(round((time.perf_counter()-start)*1000,2))
        time.sleep(.05)
        click(w,301)
        time.sleep(.08)
    print("Warm-up and 30 recall ms",readings,"p50, p95",sorted(readings[1:])[14],sorted(readings[1:])[28])
def addition():
    for x,y,goal in [(2,3,"Coordinate the addition"),(37,12,"Please coordinate this arithmetic exercise"),(105,9,"Coordinate with this calculator")]:
        f.fixture=subprocess.Popen([sys.executable,f.__file__,'editor','addition',str(x),str(y)])
        w=wait(lambda:next(iter(f.visible(f.fixture)),None))
        e=child(w,301)
        f.focus(w)
        time.sleep(.6)
        enter(f.bar,goal)
        allow("local observation")
        allow("Enter this answer")
        wait(lambda:label(e)==str(x+y) or u.IsWindowVisible(H(child(f.bar,110))))
        if label(e)!=str(x+y):raise AssertionError(card())
        time.sleep(.65)
        assert 'waiting for the fixture' in label(child(f.bar,107))
        assert pid(w)==f.fixture.pid
        assert u.SetWindowTextW(H(child(w,305)),"\u0e40\u0e2a\u0e23\u0e47\u0e08")
        assert "completion verified" in done() and label(e)==str(x+y)
        print("delayed answer readback",x,y,label(e))
        f.fixture.terminate()
        f.fixture.wait(3)
        time.sleep(.25)
def exit_bar():
    b=f.bar
    u.GetLastActivePopup.restype=H
    def hovered():
        return bool(u.IsWindowVisible(H(child(b,207))))
    def reveal():
        x,y,a,d=rect(child(b,106))
        u.SetCursorPos(x+a//2,y+d//2)
        wait(hovered,1)
        x,y,a,d=rect(child(b,207))
        u.SetCursorPos(x+a//2,y+d//2)
        time.sleep(.25)
        assert hovered() and u.WindowFromPoint(wt.POINT(x+a//2,y+d//2))==child(b,207)
    def confirm(button):
        reveal()
        click(b,207)
        dialog=wait(lambda:h if (h:=u.GetLastActivePopup(H(b)))!=b else None)
        assert pid(dialog)==f.app.pid and label(dialog)=="Orbit"
        wait(lambda:u.IsWindowVisible(H(child(dialog,button))))
        time.sleep(.25)
        click(dialog,button)
    assert label(child(b,207))=="Exit Orbit"
    left,top,width,height=rect(b)
    u.SetCursorPos(left,top+height+50)
    wait(lambda:not hovered(),1)
    fg=u.GetForegroundWindow()
    initial=[rect(child(b,i)) for i in (106,137)]
    f.shot(b,"hover-away")
    reveal()
    assert initial==[rect(child(b,i)) for i in (106,137)]
    assert u.GetForegroundWindow()==fg
    f.shot(b,"hover-close")
    u.SetCursorPos(left,top+height+50)
    wait(lambda:not hovered(),1)
    print("close revealed on hover then hidden, focus and control bounds unchanged")
    click(b,106)
    f.write(b,106,"unfinished draft")
    confirm(2)
    assert label(child(b,106))=="unfinished draft"
    f.write(b,106,"")
    reveal()
    click(b,207)
    assert f.app.wait(5)==0
    print("draft retained on Cancel, idle close exited")
    f.launch()
    f.fixture=subprocess.Popen([sys.executable,f.__file__,'editor'])
    w=wait(lambda:next(iter(f.visible(f.fixture)),None))
    f.focus(w)
    time.sleep(.6)
    b=f.bar
    enter(b,"Type: unapproved draft")
    allow("local observation")
    assert "Type in" in card()
    assert u.IsWindowVisible(H(child(b,102)))
    confirm(2)
    assert "Type in" in card() and not label(child(w,301))
    confirm(1)
    assert f.app.wait(5)==0 and not label(child(w,301))
    print("pending permission survived Cancel, confirmed exit without input")

def guide():
    f.fixture=subprocess.Popen([sys.executable,f.__file__,'editor'])
    w=wait(lambda:next(iter(f.visible(f.fixture)),None))
    f.focus(w);time.sleep(.6)
    enter(f.bar,"Read visible controls")
    allow("local observation")
    assert "Notes" in done()
    enter(f.bar,"Point to Notes")
    allow("local observation")
    wait(lambda:"Pointing" in label(child(f.bar,107)) or u.IsWindowVisible(H(child(f.bar,110))))
    time.sleep(.85)
    print("guide",label(child(f.bar,107)),label(child(f.bar,143)))
    assert "Pointing" in label(child(f.bar,107)) and u.GetForegroundWindow()==w
    click(f.bar,102)
    assert 'Stopped' in done()
    e=child(w,301)
    assert not label(e)
    enter(f.bar,"Highlight Notes")
    allow("local observation")
    wait(lambda:"Pointing" in label(child(f.bar,107)))
    time.sleep(.45)
    assert f.pid(w)==f.fixture.pid
    assert u.SetWindowPos(H(child(w,302)),None,330,10,140,22,4)
    assert "Cleared annotations" in done()
    assert not label(e)
    print("layout change cleared live guide")
    enter(f.bar,"Type: After guidance")
    allow("local observation")
    allow("Type in")
    assert "Verified" in done() and label(e)=="After guidance"
    print("read, guide, edit in one session")
if __name__=='__main__':
    try:
        f.launch()
        for name in sys.argv[1:]:
            print(name)
            if name=="exit":
                exit_bar()
                continue
            if name=="variants":
                for web,n in [(False,1),(False,2),(True,1),(True,2),(True,3)]:
                    exercise_external(web,n)
                    time.sleep(.6)
                continue
            {'folder':open_folder,'addition':addition,'tray':tray,'guide':guide,'latency':latency,'display':display,'web':lambda:exercise_external(True),'files':lambda:exercise_external(False),'negative':negative}[name]()
    finally:
        f.close()
