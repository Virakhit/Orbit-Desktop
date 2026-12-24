"""Opt-in, serial interactive release smoke. Requires unoccupied Windows desktop and Pillow.
Only disposable local windows. Never approve requests to a provider or for a microphone.
"""
import ctypes as c, ctypes.wintypes as wt, time, os, sys, subprocess, tempfile, pathlib
from PIL import Image
u,g=c.windll.user32,c.windll.gdi32
u.SetProcessDpiAwarenessContext(-4)
for f in [u.CreateWindowExW,u.GetDC,g.CreateCompatibleDC,g.CreateCompatibleBitmap,g.SelectObject,u.GetDlgItem,u.GetForegroundWindow]:
    f.restype=c.c_void_p
H=c.c_void_p
S=c.c_ssize_t
def wait(test,seconds=8):
    until=time.monotonic()+seconds
    while time.monotonic()<until:
        result=test()
        if result:return result
        time.sleep(.025)
    raise TimeoutError(test)
def pid(w):
    p=wt.DWORD()
    u.GetWindowThreadProcessId(H(w),c.byref(p))
    return p.value
def visible(process):
    a=[]
    @c.WINFUNCTYPE(wt.BOOL,H,S)
    def enum(w,l):
        if u.IsWindowVisible(H(w)) and pid(w)==process.pid and u.GetWindow(H(w),4)==0:a.append(w)
        return True
    u.EnumWindows(enum,0)
    return a
def msg(w,m,a=0,b=0):
    return u.SendMessageW(H(w),m,S(a),S(b))
def label(w):
    buf=c.create_unicode_buffer(5000)
    msg(w,13,len(buf),c.addressof(buf))
    return buf.value
def child(w,i):
    return u.GetDlgItem(H(w),i)
def rect(w):
    r=wt.RECT()
    assert u.GetWindowRect(H(w),c.byref(r))
    return r.left,r.top,r.right-r.left,r.bottom-r.top
def shot(w,name):
    assert pid(w)==app.pid and w in visible(app)
    time.sleep(.12)
    _,_,x,y=rect(w)
    screen=u.GetDC(H(w))
    dc=g.CreateCompatibleDC(H(screen))
    bm=g.CreateCompatibleBitmap(H(screen),x,y)
    old=g.SelectObject(H(dc),H(bm))
    assert u.PrintWindow(H(w),H(dc),2)
    g.SelectObject(H(dc),H(old))
    info=(c.c_long*11)(40,x,-y,0x200001)
    buf=c.create_string_buffer(x*y*4)
    assert g.GetDIBits(H(dc),H(bm),0,y,buf,c.byref(info),0)
    im=Image.frombytes("RGB",(x,y),buf.raw,"raw","BGRX")
    im.save(out/(name+'.png'))
    g.DeleteObject(H(bm));g.DeleteDC(H(dc));u.ReleaseDC(H(w),H(screen))
    print(name,rect(w),'dpi',u.GetDpiForWindow(H(w)),flush=True)
def focus(w):
    if u.GetForegroundWindow()!=w:
        u.SetForegroundWindow(H(w))
        time.sleep(.15)
        if u.GetForegroundWindow()!=w:
            print("raised",u.SetWindowPos(H(w),H(-1),0,0,0,0,19),c.GetLastError(),flush=True)
            time.sleep(.15)
            x,y,a,b=rect(w)
            pt=wt.POINT(x+a//2,y+52)
            u.SetCursorPos(pt.x,pt.y)
            assert pid(u.WindowFromPoint(pt))==pid(w),"Window is covered"
            u.mouse_event(2,0,0,0,0);u.mouse_event(4,0,0,0,0)
        wait(lambda:u.GetForegroundWindow()==w,2)
        u.SetWindowPos(H(w),H(-2),0,0,0,0,19)
def click(w,i):
    b=child(w,i)
    assert b and u.IsWindowVisible(H(b)) and u.IsWindowEnabled(H(b)),i
    x,y,a,d=rect(b)
    pt=wt.POINT(x+a//2,y+d//2)
    u.SetCursorPos(pt.x,pt.y)
    assert u.WindowFromPoint(pt)==b,(i,rect(b))
    u.mouse_event(2,0,0,0,0);u.mouse_event(4,0,0,0,0)
    time.sleep(.09)
def write(w,i,s):
    assert pid(w)==app.pid
    buf=c.create_unicode_buffer(s)
    assert msg(child(w,i),12,0,c.addressof(buf))
    assert label(child(w,i))==s,label(child(w,i))
def enter(w,s):
    click(w,106)
    wait(lambda:u.GetForegroundWindow()==w)
    write(w,106,s)
    for _ in range(2):
        u.PostMessageW(H(child(w,106)),256,13,1)
        u.PostMessageW(H(child(w,106)),257,13,0)
    time.sleep(.1)
def info(w):
    data=(c.c_uint64*9)()
    data[0]=72
    u.GetGUIThreadInfo(0,c.byref(data))
    print("focus",w,child(w,301),bar,data[1],data[2])
def editor():
    # A separate process and a real multiline Win32 EDIT. No Orbit hooks or IPC.
    callback=c.WINFUNCTYPE(S,H,c.c_uint,c.c_size_t,S)
    u.DefWindowProcW.restype=S
    @callback
    def proc(handle,m,a,b):
        if m==7 and e:
            u.SetFocus(H(e))
            return 0
        return u.DefWindowProcW(H(handle),m,S(a),S(b))
    class WNDCLASS(c.Structure):
        _fields_=[("style",wt.UINT),("fn",callback),("cls",c.c_int),("extra",c.c_int),("h",H),("icon",H),("cursor",H),("brush",H),("menu",wt.LPCWSTR),("name",wt.LPCWSTR)]
    c.windll.kernel32.GetModuleHandleW.restype=H
    h=c.windll.kernel32.GetModuleHandleW(None)
    wc=WNDCLASS(0,proc,0,0,h,None,None,6,None,"OrbitPad")
    assert u.RegisterClassW(c.byref(wc))
    e=None
    w=u.CreateWindowExW(0,"OrbitPad","Disposable writing pad",0xcf0000,35,310,660,400,None,None,H(h),None)
    e=u.CreateWindowExW(0x200,"EDIT","",0x50301044,20,40,590,270,H(w),301,H(h),None)
    u.CreateWindowExW(0,"STATIC","Notes",0x50000000,20,10,140,22,H(w),302,H(h),None)
    if "addition" in sys.argv:
        x,y=map(int,sys.argv[-2:])
        u.CreateWindowExW(0,"STATIC","Orbit arithmetic fixture",0x50000000,165,10,208,22,H(w),303,H(h),None)
        u.CreateWindowExW(0,"STATIC",f"{x}+{y}?",0x50000000,380,10,105,22,H(w),304,H(h),None)
        u.CreateWindowExW(0,"STATIC","Waiting",0x50000000,490,10,105,22,H(w),305,H(h),None)
    u.ShowWindow(H(w),5)
    u.SetForegroundWindow(H(w));u.SetFocus(H(e))
    m=wt.MSG()
    while u.IsWindow(H(w)) and u.GetMessageW(c.byref(m),None,0,0):

        u.TranslateMessage(c.byref(m));u.DispatchMessageW(c.byref(m))
if __name__=="__main__" and "editor" in sys.argv:
    editor()
    sys.exit()
out=pathlib.Path("target/v3")
out.mkdir(exist_ok=True)
def launch(configure=None):
    global app,setup,bar,profile
    profile=tempfile.mkdtemp(prefix="OrbitSmoke")
    app=subprocess.Popen([os.environ.get("ORBIT_TEST_EXE") or os.path.join(os.environ["LOCALAPPDATA"],"OrbitV3Build","orbit-desktop.exe")],env={**os.environ,'LOCALAPPDATA':profile})
    time.sleep(.45)
    print([(w,label(w),rect(w)) for w in visible(app)])
    for w in visible(app):
        if label(w)=="Orbit Desktop":raise RuntimeError(label(child(w,65535)) or label(child(w, -1)))
    setup=wait(lambda:next((w for w in visible(app) if label(w)=="Orbit · Model Setup"),None))
    assert visible(app)==[setup]
    focus(setup)
    shot(setup,"setup")
    assert msg(child(setup,120),327)==0
    if configure:
        configure(setup)
    else:
        write(setup,121,'invalid')
        click(setup,101)
        wait(lambda:'offline-v1' in label(child(setup,107)))
        assert visible(app)==[setup]
        print("failed launch:",label(child(setup,107)))
        time.sleep(.55)
        write(setup,121,'offline-v1')
        click(setup,101)
    time.sleep(.2)
    print("launch",[(w,label(w),rect(w)) for w in visible(app)],label(child(setup,107)))
    bar=wait(lambda:next((w for w in visible(app) if label(w)=="Orbit · Command Bar"),None))
    assert visible(app)==[bar]
    assert u.GetForegroundWindow()!=bar
    shot(bar,"idle")
def card():
    wait(lambda:u.IsWindowVisible(H(child(bar,143))))
    t=label(child(bar,143))
    print('card',t,flush=True)
    return t
def allow(expected):
    t=card()
    assert expected in t and 'http' not in t
    click(bar,103)
def done():
    wait(lambda:u.IsWindowVisible(H(child(bar,110))),20)
    result=card()
    click(bar,110)
    assert rect(bar)[3]==round(42*u.GetDpiForWindow(H(bar))/96)
    return result


def edit_test():
    global fixture
    fixture=subprocess.Popen([sys.executable,__file__,'editor'])
    w=wait(lambda:next(iter(visible(fixture)),None))
    e=child(w,301)
    focus(w)
    time.sleep(.6)
    variant=sys.argv[1] if len(sys.argv)>1 else "en"
    prefix,s={"en":("Please type: ","Native test 42 · สวัสดี"),"th":("ช่วยพิมพ์: ","ทดสอบใหม่ Thai 53"),"quote":("Write ","A third test with 309")}[variant]
    info(w)
    enter(bar,prefix+(f'"{s}"' if variant=="quote" else s))
    print("after Enter",label(child(bar,107)),u.GetForegroundWindow()==w,flush=True)
    info(w)
    allow("local observation")
    info(w)
    time.sleep(.5)
    info(w)
    print("foreground",u.GetForegroundWindow(),fixture.poll())
    print("second",label(child(bar,107)),label(child(bar,143)),u.GetForegroundWindow()==w)
    assert "Type in" in label(child(bar,143))
    shot(bar,"permission")
    allow("Type in")
    shot(bar,"active")
    wait(lambda:u.IsWindowVisible(H(child(bar,110))),16)
    shot(bar,"result")
    r=done()
    assert 'Verified' in r and label(e)==s and u.GetForegroundWindow()==w
    assert visible(app)==[bar]
    print("verified independently",flush=True)
def close():
    if 'app' in globals() and app.poll() is None:
        for h in visible(app):
            if label(h)=="Orbit · Command Bar" and u.IsWindowVisible(H(child(h,102))):
                msg(child(h,102),245)
                time.sleep(.55)
            u.PostMessageW(H(h),16,0,0)
        try:print("exit",app.wait(3))
        except subprocess.TimeoutExpired:print("Orbit still open, check prompt")
    if 'fixture' in globals() and fixture.poll() is None:fixture.terminate()
if __name__=='__main__':
    try:
        launch()
        edit_test()
    finally:
        close()
