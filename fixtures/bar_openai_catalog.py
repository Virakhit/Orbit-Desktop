"""Explicit live smoke for the Windows user OPENAI_API_KEY. GET only.

Run with ORBIT_TEST_EXE pointing to the built executable. Never accepts probes,
writes credentials, starts a provider server or prints the returned model IDs.
"""
import ctypes
import os
import subprocess
import time
import winreg

import bar_windows as ui


def test():
    with winreg.OpenKey(winreg.HKEY_CURRENT_USER, "Environment") as env:
        assert winreg.QueryValueEx(env, "OPENAI_API_KEY")[0], "Set the Windows user variable first"
    child_env = os.environ.copy()
    child_env.pop("OPENAI_API_KEY", None)
    ui.app = subprocess.Popen([os.environ["ORBIT_TEST_EXE"]], env=child_env)
    w = ui.wait(lambda: next((h for h in ui.visible(ui.app)
                              if ui.label(h) == "Orbit · Model Setup"), None))
    time.sleep(.65)
    ui.focus(w)
    provider, combo, status = [ui.child(w, n) for n in (120, 121, 107)]
    assert ui.msg(provider, 327) == 0 and ui.msg(provider, 326) == 4
    source = ui.child(w, 228)
    manual = ui.child(w, 229)
    assert "OPENAI_API_KEY" in ui.label(source)
    if not ui.msg(source, 240):
        ui.click(w, 228)
    assert ui.msg(source, 240) and not ui.msg(manual, 240)
    assert not ui.u.IsWindowVisible(ui.H(ui.child(w, 122)))
    assert not ui.u.IsWindowVisible(ui.H(ui.child(w, 202)))
    assert ui.msg(combo, 326) == 0
    ui.shot(w, "openai-env")
    for name in ("openai-catalog", "openai-refresh"):
        ui.click(w, 216)
        ui.wait(lambda: ui.u.IsWindowEnabled(ui.H(ui.child(w, 216))), 60)
        count = ui.msg(combo, 326)
        print(name, count, ui.label(status))
        ui.shot(w, name)
        assert count > 0 and "models" in ui.label(status)
    model = ui.label(combo)
    if model:
        value = ctypes.create_unicode_buffer(model)
        found = ui.msg(combo, 344, -1, ctypes.addressof(value)) >= 0
        print("Saved ID returned by provider", found)
        if found:
            edit = ui.u.FindWindowExW(ui.H(combo), None, "Edit", None)
            assert edit and ui.pid(edit) == ui.app.pid
            ui.msg(edit, 177, 0, -1)
            for ch in model:
                ui.msg(edit, 258, ord(ch), 1)
                time.sleep(.055)
            ui.wait(lambda: 0 < ui.msg(combo, 326) < count)
            assert ui.label(combo) == model and ui.msg(combo, 344, -1, ctypes.addressof(value)) >= 0
            print("Search filtered catalog to", ui.msg(combo, 326))
            ui.msg(combo, 335, 0)
    else:
        assert ui.msg(combo, 334, 0) == 0
    ui.click(w, 101)
    ui.wait(lambda: ui.u.IsWindowVisible(ui.H(ui.child(w, 104))))
    assert not ui.u.IsWindowEnabled(ui.H(source))
    assert not ui.u.IsWindowEnabled(ui.H(manual))
    ui.click(w, 104)
    ui.wait(lambda: "declined" in ui.label(status))
    ui.shot(w, "openai-declined")
    ui.click(w, 229)
    assert not ui.msg(source, 240) and ui.msg(manual, 240)
    assert ui.u.IsWindowVisible(ui.H(ui.child(w, 122)))
    assert ui.u.IsWindowVisible(ui.H(ui.child(w, 202)))
    assert ui.msg(ui.child(w, 122), 14) == 0  # never echo the stored key
    assert ui.msg(combo, 326) == 0
    assert not model or ui.label(combo) == model
    ui.shot(w, "openai-manual")
    if "Saved key available" in ui.label(status):
        ui.click(w, 101)
        ui.wait(lambda: ui.u.IsWindowVisible(ui.H(ui.child(w, 104))))
        ui.click(w, 104)
        ui.wait(lambda: "declined" in ui.label(status))
        print("Saved credential recognized and checks declined")
    entry = ui.child(w, 122)
    assert ui.msg(entry, 210) != 0  # EM_GETPASSWORDCHAR
    draft = ctypes.create_unicode_buffer("unsaved")
    assert ui.msg(entry, 12, 0, ctypes.addressof(draft))
    assert ui.msg(entry, 14) == 7
    ui.click(w, 228)
    assert ui.msg(entry, 14) == 0
    print("Masked manual entry, source change cleared unsaved draft")
    assert ui.msg(source, 240) and not ui.msg(manual, 240)
    assert not ui.u.IsWindowVisible(ui.H(ui.child(w, 122)))
    assert ui.msg(combo, 326) == 0
    for index in [1, 0]:
        assert ui.msg(provider, 334, index) == index
        ui.msg(w, 273, 120+(1<<16), provider)
        time.sleep(.3)
        assert ui.msg(combo, 326) == 0
        assert ui.label(ui.child(w, 216)) == "Fetch Models"
        assert bool(ui.u.IsWindowVisible(ui.H(source))) == (index == 0)
    print("PASS Windows user key, real catalog, refresh, decline, manual mode, provider isolation")


if __name__ == "__main__":
    try:
        test()
    finally:
        ui.close()
