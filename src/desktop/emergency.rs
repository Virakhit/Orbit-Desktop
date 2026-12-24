//! The emergency accelerator has its own Win32 message queue. Neither
//! displaying a modal prompt nor a blocked UI thread may delay cancellation.
use orbit_desktop::runtime::StopToken;
use std::{
    sync::{mpsc::*, Arc, Mutex},
    thread::{self, JoinHandle},
    time::Duration,
};
use windows::Win32::UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*};

#[derive(Default)]
struct Gate {
    pending: bool,
    job: Option<StopToken>,
    voice: Option<StopToken>,
}
impl Gate {
    fn interrupt(&mut self) {
        self.pending = true;
        if let Some(v) = self.voice.take() {
            v.request_stop()
        }
        if let Some(token) = &self.job {
            token.request_stop();
        }
    }
}
enum Command {
    Register(bool, Sender<bool>),
    #[cfg(test)]
    Simulate(Sender<()>),
}
pub struct Emergency {
    gate: Arc<Mutex<Gate>>,
    tx: Option<Sender<Command>>,
    thread: Option<JoinHandle<()>>,
}
impl Emergency {
    pub fn new() -> Self {
        let gate = Arc::new(Mutex::new(Gate::default()));
        let inner = Arc::clone(&gate);
        let (tx, rx) = channel();
        let thread = thread::spawn(move || unsafe {
            let mut key = None;
            loop {
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, None, WM_HOTKEY, WM_HOTKEY, PM_REMOVE).as_bool() {
                    if msg.message == WM_HOTKEY {
                        inner.lock().unwrap().interrupt();
                    }
                }
                match rx.recv_timeout(Duration::from_millis(10)) {
                    Ok(Command::Register(alt, reply)) => {
                        let id = if alt { 2 } else { 1 };
                        let vk = if alt { VK_PAUSE } else { VK_END };
                        // Keep the working binding until a replacement succeeds.
                        let ok = key == Some(id)
                            || RegisterHotKey(
                                None,
                                id,
                                MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
                                vk.0 as _,
                            )
                            .is_ok();
                        if ok && key != Some(id) {
                            if let Some(old) = key.replace(id) {
                                let _ = UnregisterHotKey(None, old);
                            }
                        }
                        let _ = reply.send(ok);
                    }
                    #[cfg(test)]
                    Ok(Command::Simulate(done)) => {
                        inner.lock().unwrap().interrupt();
                        let _ = done.send(());
                    }
                    Err(RecvTimeoutError::Timeout) => (),
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            }
            if let Some(id) = key {
                let _ = UnregisterHotKey(None, id);
            }
        });
        Self {
            gate,
            tx: Some(tx),
            thread: Some(thread),
        }
    }
    pub fn register(&self, alternate: bool) -> bool {
        let (tx, rx) = channel();
        self.tx
            .as_ref()
            .unwrap()
            .send(Command::Register(alternate, tx))
            .is_ok()
            && rx.recv().unwrap_or(false)
    }
    pub fn bind_voice(&self, v: StopToken) {
        let mut g = self.gate.lock().unwrap();
        if g.pending {
            v.request_stop()
        } else {
            g.voice = Some(v)
        }
    }
    pub fn arm(&self, job: StopToken) -> bool {
        let mut g = self.gate.lock().unwrap();
        if g.pending || g.job.is_some() {
            return false;
        }
        g.job = Some(job);
        true
    }
    // Disarm and read the latch in the same critical section before
    // publishing completion or admitting a replacement command.
    pub fn poll(&self, finished: bool) -> bool {
        let mut g = self.gate.lock().unwrap();
        if finished {
            g.job = None;
        }
        std::mem::take(&mut g.pending)
    }
}
impl Drop for Emergency {
    fn drop(&mut self) {
        self.gate.lock().unwrap().interrupt();
        self.tx.take();
        let _ = self.thread.take().unwrap().join();
    }
}
#[cfg(test)]
#[test]
fn emergency_interrupts_without_ui_pump() {
    let listener = Emergency::new();
    let current = StopToken::default();
    assert!(listener.arm(current.clone()));
    let (tx, rx) = channel();
    listener
        .tx
        .as_ref()
        .unwrap()
        .send(Command::Simulate(tx))
        .unwrap();
    rx.recv_timeout(Duration::from_secs(3)).unwrap();
    assert!(current.cancelled());
    assert!(!listener.arm(StopToken::default()));
    assert!(listener.poll(false));
    assert!(!listener.arm(StopToken::default()));
    assert!(!listener.poll(true));
    let next = StopToken::default();
    assert!(listener.arm(next.clone()));
    assert!(!next.cancelled());
    drop(listener);
    assert!(next.cancelled());
}
