"""Opt-in, serial Windows 11 taskbar smoke. Use an idle desktop and offline profile only."""
import ctypes as c
import os
import subprocess
import threading
import time

import bar_windows as f
from bar_windows import H, u, wt


def task_button(window):
    assert f.pid(window) == f.app.pid
    assert f.msg(window, 0x7f, 0) and f.msg(window, 0x7f, 1)  # WM_GETICON
    shell = u.FindWindowW("Shell_TrayWnd", None)
    assert shell
    script = r"""
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes,WindowsBase
$root=[System.Windows.Automation.AutomationElement]::FromHandle([IntPtr]::new(%d))
$root.FindAll([System.Windows.Automation.TreeScope]::Descendants,
    [System.Windows.Automation.Condition]::TrueCondition) | Where-Object {
        $_.Current.ClassName -like '*TaskListButton*' -and
        $_.Current.AutomationId -eq ('Appid: ' + $env:ORBIT_FIXTURE_EXE)
    } | ForEach-Object {
        $r=$_.Current.BoundingRectangle
        Write-Output "$($r.Left),$($r.Top),$($r.Width),$($r.Height)"
    }
""" % shell
    rows = subprocess.check_output(
        ["pwsh", "-NoProfile", "-NonInteractive", "-Command", script],
        env={**os.environ, "ORBIT_FIXTURE_EXE": f.app.args[0]}, text=True
    ).splitlines()
    assert len(rows) == 1, rows
    x, y, width, height = map(int, rows[0].split(","))
    assert width > 0 and height > 0
    print("Single application button", rows[0])
    return wt.POINT(x + width // 2, y + height // 2)


def click_task_button():
    pt = task_button(f.bar)
    target = u.WindowFromPoint(pt)
    assert target and f.pid(target) == f.pid(u.FindWindowW("Shell_TrayWnd", None))
    u.SetCursorPos(pt.x, pt.y)
    assert f.app.poll() is None and u.WindowFromPoint(pt) == target
    u.mouse_event(2, 0, 0, 0, 0)
    u.mouse_event(4, 0, 0, 0, 0)


def sample(stop, frames):
    # Observe only the test process's window positions and opacity.
    while not stop.wait(.01):
        if not hasattr(f, "app") or f.app.poll() is not None:
            continue
        for window in f.visible(f.app):
            alpha = c.c_ubyte()
            if u.GetLayeredWindowAttributes(H(window), None, c.byref(alpha), None):
                frames.setdefault(window, set()).add(alpha.value)


def setup(window):
    task_button(window)
    f.click(window, 101)


def test():
    stop = threading.Event()
    frames = {}
    thread = threading.Thread(target=sample, args=(stop, frames))
    thread.start()
    try:
        f.launch(setup)
        time.sleep(.5)
        f.click(f.bar, 106)
        f.wait(lambda: u.GetForegroundWindow() == f.bar)
        initial = f.rect(f.bar)
        click_task_button()
        f.wait(lambda: u.IsIconic(H(f.bar)))
        time.sleep(.45)
        assert u.IsIconic(H(f.bar))
        click_task_button()
        f.wait(lambda: not u.IsIconic(H(f.bar)) and u.GetForegroundWindow() == f.bar)
        time.sleep(.45)
        assert f.rect(f.bar) == initial and f.visible(f.app) == [f.bar]
        print("Minimize and restore verified", initial)
        f.close()
        assert f.app.poll() == 0
        enabled = wt.BOOL()
        assert u.SystemParametersInfoW(0x1042, 0, c.byref(enabled), 0)
        for window in (f.setup, f.bar):
            values = frames[window]
            print("Observed opacity levels", sorted(values))
            assert 255 in values
            if enabled.value:
                assert any(0 < v < 255 for v in values)
    finally:
        stop.set()
        thread.join()
        f.close()


if __name__ == "__main__":
    test()
