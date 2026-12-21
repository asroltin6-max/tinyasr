//! The Windows side: keyboard hook, microphone, sounds, starting Claude.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Media::Audio::*;
use windows_sys::Win32::System::Diagnostics::Debug::Beep;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::config::Key;

fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}

/// False if the program is running already. Holds until exit.
pub fn only_instance() -> bool {
    // SAFETY: the name is NUL-terminated; the handle is kept open on purpose
    unsafe { !CreateMutexW(null(), 0, wide("Local\\ovoz-voice-agent").as_ptr()).is_null() && GetLastError() != ERROR_ALREADY_EXISTS }
}

// ---- keyboard

struct Hook {
    tx: Sender<Key>,
    /// The key to report and keep from other programs; None: report every key and keep none.
    only: Option<Key>,
    /// The key being held, so that its auto-repeat is not a second press.
    held: Option<(u32, u32)>,
}

static HOOK: OnceLock<Mutex<Hook>> = OnceLock::new();

/// Watches the keyboard from now on. All keys are reported until [`only`] is called.
pub fn watch_keys() -> Result<Receiver<Key>, String> {
    let (tx, rx) = channel();
    if HOOK.set(Mutex::new(Hook { tx, only: None, held: None })).is_err() {
        return Err("klaviatura allaqachon kuzatilmoqda".into());
    }
    let (ready, started) = channel();
    std::thread::spawn(move || {
        // SAFETY: `on_key` has the hook's signature; the hook lives as long as this thread, which pumps its messages
        unsafe {
            let h = SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), GetModuleHandleW(null()), 0);
            let _ = ready.send(!h.is_null());
            if h.is_null() {
                return;
            }
            let mut m: MSG = std::mem::zeroed();
            while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {}
        }
    });
    if started.recv() == Ok(true) { Ok(rx) } else { Err("klaviaturani kuzatib bo'lmadi".into()) }
}

/// From now on report only this key.
pub fn only(key: Key) {
    HOOK.get().unwrap().lock().unwrap().only = Some(key);
}

fn modifiers() -> u32 {
    // SAFETY: no preconditions
    let down = |vk: u16| unsafe { GetAsyncKeyState(vk as i32) } < 0;
    [down(VK_CONTROL), down(VK_MENU), down(VK_SHIFT), down(VK_LWIN) || down(VK_RWIN)]
        .iter()
        .enumerate()
        .map(|(i, &d)| (d as u32) << i)
        .sum()
}

unsafe extern "system" fn on_key(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: for HC_ACTION Windows passes a KBDLLHOOKSTRUCT
        let k = unsafe { &*(lp as *const KBDLLHOOKSTRUCT) };
        if handle(k) {
            return 1;
        }
    }
    // SAFETY: passes on what the hook got
    unsafe { CallNextHookEx(null_mut(), code, wp, lp) }
}

/// True: other programs must not see this event.
fn handle(k: &KBDLLHOOKSTRUCT) -> bool {
    let is_mod = matches!(k.vkCode as u16, VK_SHIFT | VK_CONTROL | VK_MENU | VK_LSHIFT..=VK_RMENU | VK_LWIN | VK_RWIN);
    let mut h = HOOK.get().unwrap().lock().unwrap();
    if is_mod {
        return false;
    }
    let id = (k.vkCode, k.scanCode);
    if k.flags & LLKHF_UP != 0 {
        let ours = h.held == Some(id) && h.only.is_some();
        if h.held == Some(id) {
            h.held = None;
        }
        return ours;
    }
    if h.held == Some(id) {
        return h.only.is_some();
    }
    let key = Key { vk: k.vkCode, scan: k.scanCode, extended: k.flags & LLKHF_EXTENDED != 0, mods: modifiers() };
    match h.only {
        Some(o) if o != key => false,
        o => {
            h.held = Some(id);
            let _ = h.tx.send(key);
            o.is_some()
        }
    }
}

// ---- sound

pub fn beep(hz: u32, ms: u32) {
    // SAFETY: no preconditions
    unsafe { Beep(hz, ms) };
}

const BUFFERS: usize = 8;
const BUFFER: usize = 1600; // 0.1 s

/// The default microphone, 16 kHz mono (Windows converts).
pub struct Mic {
    h: HWAVEIN,
    heads: Box<[WAVEHDR; BUFFERS]>,
    _data: Box<[[i16; BUFFER]; BUFFERS]>,
    next: usize,
}

impl Mic {
    pub fn open() -> Result<Mic, String> {
        let rate = tinyasr::SAMPLE_RATE;
        let f = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: 1,
            nSamplesPerSec: rate,
            nAvgBytesPerSec: rate * 2,
            nBlockAlign: 2,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        let mut h = null_mut();
        // SAFETY: `f` and `h` outlive the call
        check(unsafe { waveInOpen(&mut h, WAVE_MAPPER, &f, 0, 0, CALLBACK_NULL) })?;
        let mut data = Box::new([[0i16; BUFFER]; BUFFERS]);
        let heads = Box::new(std::array::from_fn(|i| WAVEHDR {
            lpData: data[i].as_mut_ptr().cast(),
            dwBufferLength: (BUFFER * 2) as u32,
            dwBytesRecorded: 0,
            dwUser: 0,
            dwFlags: 0,
            dwLoops: 0,
            lpNext: null_mut(),
            reserved: 0,
        }));
        let mut mic = Mic { h, heads, _data: data, next: 0 }; // from here Drop closes it
        for w in mic.heads.iter_mut() {
            // SAFETY: header and data are boxed, so they stay in place until Drop has reset the device
            unsafe {
                check(waveInPrepareHeader(h, w, size_of::<WAVEHDR>() as u32))?;
                check(waveInAddBuffer(h, w, size_of::<WAVEHDR>() as u32))?;
            }
        }
        // SAFETY: the device is open
        check(unsafe { waveInStart(h) })?;
        Ok(mic)
    }

    /// The next 0.1 s.
    pub fn read(&mut self) -> Result<Vec<i16>, String> {
        let w: *mut WAVEHDR = &mut self.heads[self.next];
        // SAFETY: the driver writes the header until it sets WHDR_DONE, hence the volatile reads; after that the
        // buffer is ours until it is added again
        unsafe {
            let mut waited = 0;
            while (&raw const (*w).dwFlags).read_volatile() & WHDR_DONE == 0 {
                if waited > 3000 {
                    return Err("mikrofondan ovoz kelmayapti".into());
                }
                std::thread::sleep(Duration::from_millis(10));
                waited += 10;
            }
            let n = (&raw const (*w).dwBytesRecorded).read_volatile() as usize / 2;
            let out = std::slice::from_raw_parts((*w).lpData.cast::<i16>(), n.min(BUFFER)).to_vec();
            check(waveInAddBuffer(self.h, w, size_of::<WAVEHDR>() as u32))?;
            self.next = (self.next + 1) % BUFFERS;
            Ok(out)
        }
    }
}

impl Drop for Mic {
    fn drop(&mut self) {
        // SAFETY: after the reset the driver no longer uses the buffers
        unsafe {
            waveInReset(self.h);
            for w in self.heads.iter_mut() {
                waveInUnprepareHeader(self.h, w, size_of::<WAVEHDR>() as u32);
            }
            waveInClose(self.h);
        }
    }
}

fn check(code: u32) -> Result<(), String> {
    match code {
        0 => Ok(()),
        2 | 6 => Err("mikrofon topilmadi".into()), // MMSYSERR_BADDEVICEID, MMSYSERR_NODRIVER
        c => Err(format!("mikrofon ochilmadi (xato {c}). Windows sozlamalarida mikrofonga ruxsat berilganini tekshiring")),
    }
}

// ---- Claude

pub fn find_claude() -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut dirs: Vec<PathBuf> = std::env::split_paths(&path).filter(|d| d.is_absolute()).collect();
    dirs.extend(std::env::home_dir().map(|h| h.join(".local").join("bin")));
    dirs.extend(std::env::var_os("APPDATA").map(|a| Path::new(&a).join("npm")));
    dirs.iter().flat_map(|d| [d.join("claude.exe"), d.join("claude.cmd")]).find(|p| p.is_file())
}

/// Opens Claude Code in a window of its own, where it asks before it acts, as always. `prompt` is from
/// [`crate::task::prompt`], so it has no quotes in it.
pub fn open_claude(claude: &Path, prompt: &str, folder: &Path) -> Result<(), String> {
    std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let (file, args, dir) = (wide(claude), wide(format!("\"{prompt}\"")), wide(folder));
    // SAFETY: all strings are NUL-terminated and outlive the call
    let r = unsafe { ShellExecuteW(null_mut(), wide("open").as_ptr(), file.as_ptr(), args.as_ptr(), dir.as_ptr(), SW_SHOWNORMAL) };
    if r as usize > 32 { Ok(()) } else { Err(format!("Claude ochilmadi (xato {})", r as usize)) }
}
