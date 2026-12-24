"""Supervised live workflow on a clean Windows test desktop. No auto-approval.

Run with --ask to compare Ask Every Time with Give Full Permission. The operator
selects the real model, enrolls both windows, reviews every prompt and controls
the budget. No provider simulation, screenshot upload or approval in this script.
"""
import sys, subprocess, time
import bar_windows as f
from bar_windows import H, u, wait, child, label
from bar_scenarios import window

full="--ask" not in sys.argv
value="Orchid 374"
goal="Go to Details, put Orchid 374 in Title, then put the same in the selected pad."
if "--thai" in sys.argv:
    value="ดอกไม้ 65"
    goal=f"ไปที่ Details แล้วกรอก {value} ใน Title จากนั้นใส่ข้อความเดียวกันในอีกแอป"
elif "--variant" in sys.argv:
    value="Slate 2098"
    goal=f"In this window follow Details, set Title to {value}, then put the same text in the pad."

def scenario():
    f.launch()
    b=f.bar
    f.fixture=subprocess.Popen([sys.executable,f.__file__,"editor"])
    pad=wait(lambda:next(iter(f.visible(f.fixture)),None))
    edit=child(pad,301)
    assert f.pid(edit)==f.fixture.pid and not label(edit)
    assert not window("OrbitLab-Controls","Chrome_WidgetWin_1")
    server=subprocess.Popen(["node","fixtures/windows-lab.mjs","web","controls"],
                            stdout=subprocess.PIPE,text=True)
    try:
        url=server.stdout.readline().split()[0]
        assert url.startswith("http://127.0.0.1:") and server.stdout.readline().strip()=="visited /a"
        browser=wait(lambda:window("OrbitLab-Controls","Chrome_WidgetWin_1"),12)
        browser_pid=f.pid(browser)
        print("Use Access to add the pad and test browser, then choose",
              "Give Full Permission" if full else "Ask Every Time", flush=True)
        print("Focus the disposable browser and submit this goal in Orbit",goal,flush=True)
        print("Review each prompt within the authorized data scope and budget.",flush=True)
        wait(lambda:u.IsWindowVisible(H(child(b,110))),420)
        assert bool(u.IsWindowVisible(H(child(b,224))))==full
        assert "Verified" in label(child(b,143))
        assert f.pid(edit)==f.fixture.pid and label(edit)==value
        assert u.GetForegroundWindow()==pad
        print("Verified exact external editor value and foreground. Check browser evidence separately.")
    finally:
        server.terminate()
        if "browser_pid" in locals() and f.pid(browser)==browser_pid:
            u.PostMessageW(H(browser),16,0,0)


if __name__=="__main__":
    try:
        scenario()
    finally:
        f.close()
