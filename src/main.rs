#![windows_subsystem = "windows"]

mod clipboard;
mod config;
mod drm;
mod text;
mod tts;

use rodio::{Decoder, OutputStream, Sink};
use std::io::Cursor;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::thread;
use std::time::Duration;
use windows::core::w;
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{CreateBitmap, DeleteObject, HBITMAP};
use windows::Win32::System::Diagnostics::Debug::MessageBeep;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT,
};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
    DestroyIcon, DestroyMenu, DispatchMessageW, GetCursorPos, GetMessageW, PostMessageW,
    PostQuitMessage, RegisterClassW, SetForegroundWindow, TrackPopupMenu, TranslateMessage,
    HICON, ICONINFO, MESSAGEBOX_STYLE, MF_GRAYED, MF_STRING, MSG, TPM_BOTTOMALIGN, TPM_LEFTALIGN,
    WM_APP, WM_COMMAND, WM_DESTROY, WM_HOTKEY, WM_LBUTTONDBLCLK, WM_RBUTTONUP, WNDCLASSW,
    WS_OVERLAPPEDWINDOW,
};

const HOTKEY_ID: i32 = 1;
const WM_TRAYICON: u32 = WM_APP + 1;
const WM_SET_SPEAKING: u32 = WM_APP + 2;
const ID_TRAY_STOP: usize = 1001;
const ID_TRAY_QUIT: usize = 1002;
const MB_ICONASTERISK_U32: u32 = 0x0000_0040;
const MB_ICONHAND_U32: u32 = 0x0000_0010;

struct AppState {
    hwnd_raw: isize,
    icon_idle: HICON,
    icon_speaking: HICON,
    speaking: AtomicBool,
    stop_flag: Mutex<Option<Arc<AtomicBool>>>,
}

unsafe impl Send for AppState {}
unsafe impl Sync for AppState {}

fn create_circle_icon(r: u8, g: u8, b: u8) -> HICON {
    const SIZE: i32 = 16;
    let mut pixels = vec![0u32; (SIZE * SIZE) as usize];
    let center = (SIZE as f32 - 1.0) / 2.0;
    let radius = 6.8_f32;
    let color = ((0xFFu32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32);

    for y in 0..SIZE {
        for x in 0..SIZE {
            let dx = x as f32 - center;
            let dy = y as f32 - center;
            if dx * dx + dy * dy <= radius * radius {
                pixels[(y * SIZE + x) as usize] = color;
            }
        }
    }

    unsafe {
        let hbm_color: HBITMAP = CreateBitmap(SIZE, SIZE, 1, 32, Some(pixels.as_ptr() as *const _));
        let mask_bits = vec![0u8; ((SIZE * SIZE) / 8) as usize];
        let hbm_mask: HBITMAP = CreateBitmap(SIZE, SIZE, 1, 1, Some(mask_bits.as_ptr() as *const _));
        let info = ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: hbm_mask,
            hbmColor: hbm_color,
        };
        let icon = CreateIconIndirect(&info).unwrap_or_default();
        let _ = DeleteObject(hbm_color);
        let _ = DeleteObject(hbm_mask);
        icon
    }
}

fn set_tray_tip(nid: &mut NOTIFYICONDATAW, tip: &str) {
    let wide: Vec<u16> = tip.encode_utf16().chain(std::iter::once(0)).collect();
    let len = wide.len().min(nid.szTip.len());
    nid.szTip[..len].copy_from_slice(&wide[..len]);
}

fn update_tray(hwnd: HWND, icon: HICON, speaking: bool, add: bool) {
    let mut nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
        uCallbackMessage: WM_TRAYICON,
        hIcon: icon,
        ..Default::default()
    };
    let tip = if speaking {
        "spksel — speaking..."
    } else {
        "spksel — ALT+`"
    };
    set_tray_tip(&mut nid, tip);
    unsafe {
        let _ = Shell_NotifyIconW(if add { NIM_ADD } else { NIM_MODIFY }, &nid);
    }
}

fn remove_tray(hwnd: HWND) {
    let nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        ..Default::default()
    };
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
    }
}

fn trigger_hotkey(state: &Arc<AppState>) {
    let mut guard = state.stop_flag.lock().unwrap();
    if let Some(flag) = guard.as_ref() {
        if !flag.load(Ordering::SeqCst) {
            flag.store(true, Ordering::SeqCst);
            return;
        }
    }

    let stop = Arc::new(AtomicBool::new(false));
    *guard = Some(stop.clone());
    drop(guard);

    let state_clone = state.clone();
    thread::spawn(move || {
        run_reading(&state_clone, stop);
    });
}

fn run_reading(state: &Arc<AppState>, stop: Arc<AtomicBool>) {
    let raw = clipboard::copy_selection();
    let cleaned = text::clean(&raw);
    if cleaned.is_empty() {
        unsafe {
            let _ = MessageBeep(MESSAGEBOX_STYLE(MB_ICONASTERISK_U32));
        }
        stop.store(true, Ordering::SeqCst);
        return;
    }

    state.speaking.store(true, Ordering::SeqCst);
    unsafe {
        let _ = PostMessageW(HWND(state.hwnd_raw as *mut _), WM_SET_SPEAKING, WPARAM(1), LPARAM(0));
    }

    let chunks = text::split_chunks(&cleaned);
    let (tx, rx) = mpsc::channel::<Result<Vec<u8>, ()>>();
    let stop_prod = stop.clone();

    thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("tokio runtime");
        for chunk in chunks {
            if stop_prod.load(Ordering::SeqCst) {
                break;
            }
            match rt.block_on(tts::synthesize(&chunk, config::VOICE, config::RATE)) {
                Ok(audio) if !audio.is_empty() => {
                    if stop_prod.load(Ordering::SeqCst) || tx.send(Ok(audio)).is_err() {
                        break;
                    }
                }
                _ => {
                    let _ = tx.send(Err(()));
                    break;
                }
            }
        }
    });

    if let Ok((_stream, handle)) = OutputStream::try_default() {
        while !stop.load(Ordering::SeqCst) {
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(Ok(mp3_bytes)) => {
                    if let Ok(source) = Decoder::new(Cursor::new(mp3_bytes)) {
                        if let Ok(sink) = Sink::try_new(&handle) {
                            sink.append(source);
                            while !sink.empty() && !stop.load(Ordering::SeqCst) {
                                thread::sleep(Duration::from_millis(50));
                            }
                            if stop.load(Ordering::SeqCst) {
                                sink.stop();
                            }
                        }
                    }
                }
                Ok(Err(())) => {
                    unsafe {
                        let _ = MessageBeep(MESSAGEBOX_STYLE(MB_ICONHAND_U32));
                    }
                    break;
                }
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
    }

    stop.store(true, Ordering::SeqCst);
    state.speaking.store(false, Ordering::SeqCst);
    unsafe {
        let _ = PostMessageW(HWND(state.hwnd_raw as *mut _), WM_SET_SPEAKING, WPARAM(0), LPARAM(0));
    }
}

static GLOBAL_STATE: OnceLock<Arc<AppState>> = OnceLock::new();

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_HOTKEY if wparam.0 == HOTKEY_ID as usize => {
            if let Some(state) = GLOBAL_STATE.get() {
                trigger_hotkey(state);
            }
            LRESULT(0)
        }
        WM_SET_SPEAKING => {
            if let Some(state) = GLOBAL_STATE.get() {
                let speaking = wparam.0 != 0;
                let icon = if speaking {
                    state.icon_speaking
                } else {
                    state.icon_idle
                };
                update_tray(hwnd, icon, speaking, false);
            }
            LRESULT(0)
        }
        WM_TRAYICON => {
            let event = lparam.0 as u32;
            if event == WM_RBUTTONUP {
                if let Some(state) = GLOBAL_STATE.get() {
                    let speaking = state.speaking.load(Ordering::SeqCst);
                    unsafe {
                        if let Ok(menu) = CreatePopupMenu() {
                            let stop_flags = if speaking {
                                MF_STRING
                            } else {
                                MF_STRING | MF_GRAYED
                            };
                            let _ = AppendMenuW(menu, stop_flags, ID_TRAY_STOP, w!("Stop reading"));
                            let _ = AppendMenuW(menu, MF_STRING, ID_TRAY_QUIT, w!("Quit"));
                            let mut pt = POINT::default();
                            let _ = GetCursorPos(&mut pt);
                            let _ = SetForegroundWindow(hwnd);
                            let _ = TrackPopupMenu(
                                menu,
                                TPM_BOTTOMALIGN | TPM_LEFTALIGN,
                                pt.x,
                                pt.y,
                                0,
                                hwnd,
                                None,
                            );
                            let _ = DestroyMenu(menu);
                        }
                    }
                }
            } else if event == WM_LBUTTONDBLCLK {
                if let Some(state) = GLOBAL_STATE.get() {
                    if let Some(flag) = state.stop_flag.lock().unwrap().as_ref() {
                        flag.store(true, Ordering::SeqCst);
                    }
                }
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            let cmd = wparam.0 & 0xFFFF;
            if cmd == ID_TRAY_STOP {
                if let Some(state) = GLOBAL_STATE.get() {
                    if let Some(flag) = state.stop_flag.lock().unwrap().as_ref() {
                        flag.store(true, Ordering::SeqCst);
                    }
                }
            } else if cmd == ID_TRAY_QUIT {
                if let Some(state) = GLOBAL_STATE.get() {
                    if let Some(flag) = state.stop_flag.lock().unwrap().as_ref() {
                        flag.store(true, Ordering::SeqCst);
                    }
                }
                unsafe { PostQuitMessage(0) };
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn main() {
    unsafe {
        let _mutex = CreateMutexW(None, false, w!("Local\\spksel"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = MessageBeep(MESSAGEBOX_STYLE(MB_ICONASTERISK_U32));
            return;
        }

        let hinstance = GetModuleHandleW(None).unwrap_or_default();
        let class_name = w!("SpkselWindow");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinstance.into(),
            lpszClassName: class_name,
            ..Default::default()
        };
        RegisterClassW(&wc);

        let hwnd = CreateWindowExW(
            Default::default(),
            class_name,
            w!("spksel"),
            WS_OVERLAPPEDWINDOW,
            0,
            0,
            0,
            0,
            None,
            None,
            hinstance,
            None,
        )
        .expect("create hidden window");

        let icon_idle = create_circle_icon(120, 120, 130);
        let icon_speaking = create_circle_icon(40, 170, 90);

        let state = Arc::new(AppState {
            hwnd_raw: hwnd.0 as isize,
            icon_idle,
            icon_speaking,
            speaking: AtomicBool::new(false),
            stop_flag: Mutex::new(None),
        });
        let _ = GLOBAL_STATE.set(state.clone());

        update_tray(hwnd, icon_idle, false, true);
        if RegisterHotKey(
            hwnd,
            HOTKEY_ID,
            MOD_ALT | MOD_NOREPEAT,
            0xC0, // VK_OEM_3 (`~)
        )
        .is_err()
        {
            let _ = MessageBeep(MESSAGEBOX_STYLE(MB_ICONHAND_U32));
        }

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        let _ = UnregisterHotKey(hwnd, HOTKEY_ID);
        remove_tray(hwnd);
        let _ = DestroyIcon(icon_idle);
        let _ = DestroyIcon(icon_speaking);
    }
}
