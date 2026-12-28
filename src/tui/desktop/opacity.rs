//! Modeless native opacity controls. The desktop owns and drops the panel.
use super::preferences::{BackgroundEffect, Profile};
use std::{
    cell::RefCell,
    collections::VecDeque,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::{
        COLOR_WINDOW, CreateFontW, DeleteObject, GetMonitorInfoW, HBRUSH, MONITOR_DEFAULTTONEAREST,
        MONITORINFO, MonitorFromWindow,
    },
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Controls::*,
        HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow},
        Input::KeyboardAndMouse::{GetCapture, ReleaseCapture, SetCapture, SetFocus},
        WindowsAndMessaging::*,
    },
};

const CLASS: &str = "TokTock.Opacity";
const WAKE: u32 = WM_APP + 71;
const TBM_GETPOS: u32 = WM_USER;
const SLIDERS: [i32; 3] = [101, 102, 103];
const LABELS: [&str; 3] = ["Whole window", "Background", "Text"];
const CLEAR: i32 = 104;
const GLASS: i32 = 105;
const STATUS: i32 = 116;

#[derive(Clone, Copy, Debug)]
pub(super) enum Event {
    Preview([u8; 3]),
    Effect(BackgroundEffect),
    Commit,
    Close,
}

thread_local! {
    static EVENTS: RefCell<VecDeque<Event>> = const { RefCell::new(VecDeque::new()) };
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn queue(hwnd: HWND, event: Event) {
    EVENTS.with_borrow_mut(|events| events.push_back(event));
    unsafe {
        PostMessageW(hwnd, WAKE, 0, 0);
    }
}

fn scale(n: i32, dpi: u32) -> i32 {
    (n * dpi as i32 + 48) / 96
}

fn values(hwnd: HWND) -> [u8; 3] {
    SLIDERS.map(|id| unsafe { SendMessageW(GetDlgItem(hwnd, id), TBM_GETPOS, 0, 0) as u8 })
}

fn label(hwnd: HWND, index: usize, value: u8) {
    let text = wide(&format!("{}   {}%", LABELS[index], value));
    unsafe {
        SetDlgItemTextW(hwnd, SLIDERS[index] - 100 + 110, text.as_ptr());
    }
}

fn layout(hwnd: HWND, dpi: u32) {
    for (i, id) in SLIDERS.into_iter().enumerate() {
        let y = 14 + i as i32 * 66;
        unsafe {
            MoveWindow(
                GetDlgItem(hwnd, id - 100 + 110),
                scale(16, dpi),
                scale(y, dpi),
                scale(288, dpi),
                scale(20, dpi),
                1,
            );
            MoveWindow(
                GetDlgItem(hwnd, id),
                scale(16, dpi),
                scale(y + 22, dpi),
                scale(288, dpi),
                scale(32, dpi),
                1,
            );
        }
    }
    unsafe {
        MoveWindow(
            GetDlgItem(hwnd, CLEAR),
            scale(16, dpi),
            scale(210, dpi),
            scale(80, dpi),
            scale(24, dpi),
            1,
        );
        MoveWindow(
            GetDlgItem(hwnd, GLASS),
            scale(104, dpi),
            scale(210, dpi),
            scale(160, dpi),
            scale(24, dpi),
            1,
        );
        MoveWindow(
            GetDlgItem(hwnd, STATUS),
            scale(16, dpi),
            scale(240, dpi),
            scale(288, dpi),
            scale(100, dpi),
            1,
        );
    }
}

fn font(hwnd: HWND, dpi: u32) {
    let face = wide("Segoe UI");
    unsafe {
        let new = CreateFontW(
            -scale(14, dpi),
            0,
            0,
            0,
            400,
            0,
            0,
            0,
            1,
            0,
            0,
            5,
            0,
            face.as_ptr(),
        );
        if new.is_null() {
            return;
        }
        let old = SetWindowLongPtrW(hwnd, GWLP_USERDATA, new as isize);
        for id in SLIDERS.into_iter().chain([CLEAR, GLASS, STATUS]) {
            SendMessageW(
                GetDlgItem(
                    hwnd,
                    if SLIDERS.contains(&id) {
                        id - 100 + 110
                    } else {
                        id
                    },
                ),
                WM_SETFONT,
                new as usize,
                1,
            );
        }
        if old != 0 {
            DeleteObject(old as *mut _);
        }
    }
}

// The stock trackbar runs a modal mouse loop. Handle dragging here so the
// desktop message loop can redraw on every movement.
unsafe extern "system" fn track_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_MOUSEMOVE
            if msg != WM_MOUSEMOVE || unsafe { GetCapture() } == hwnd =>
        {
            unsafe {
                if msg != WM_MOUSEMOVE {
                    SetFocus(hwnd);
                    SetCapture(hwnd);
                }
                let mut channel = RECT::default();
                SendMessageW(
                    hwnd,
                    TBM_GETCHANNELRECT,
                    0,
                    &mut channel as *mut RECT as isize,
                );
                let min = SendMessageW(hwnd, TBM_GETRANGEMIN, 0, 0) as i32;
                let max = SendMessageW(hwnd, TBM_GETRANGEMAX, 0, 0) as i32;
                let x =
                    (l as u16 as i16 as i32).clamp(channel.left, channel.right.max(channel.left));
                let width = (channel.right - channel.left).max(1);
                let value = min + ((x - channel.left) * (max - min) + width / 2) / width;
                SendMessageW(hwnd, TBM_SETPOS, 1, value as isize);
                SendMessageW(
                    GetParent(hwnd),
                    WM_HSCROLL,
                    TB_THUMBTRACK as usize,
                    hwnd as isize,
                );
            }
            0
        }
        WM_LBUTTONUP if unsafe { GetCapture() } == hwnd => {
            unsafe {
                ReleaseCapture();
            }
            0
        }
        WM_CAPTURECHANGED => {
            unsafe {
                SendMessageW(
                    GetParent(hwnd),
                    WM_HSCROLL,
                    TB_ENDTRACK as usize,
                    hwnd as isize,
                );
            }
            0
        }
        _ => unsafe {
            let original: WNDPROC = std::mem::transmute(GetWindowLongPtrW(hwnd, GWLP_USERDATA));
            CallWindowProcW(original, hwnd, msg, w, l)
        },
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_HSCROLL => {
            let control = l as HWND;
            if let Some(i) = SLIDERS
                .iter()
                .position(|id| unsafe { GetDlgItem(hwnd, *id) } == control)
            {
                let current = values(hwnd);
                label(hwnd, i, current[i]);
                queue(hwnd, Event::Preview(current));
                // Keyboard changes and the end of a drag can be persisted immediately.
                if w as u16 != TB_THUMBTRACK as u16 {
                    queue(hwnd, Event::Commit);
                }
            }
            0
        }
        WM_COMMAND if (w >> 16) as u16 == BN_CLICKED as u16 => {
            let effect = match w as u16 as i32 {
                CLEAR => Some(BackgroundEffect::Clear),
                GLASS => Some(BackgroundEffect::Glass),
                _ => None,
            };
            if let Some(effect) = effect {
                queue(hwnd, Event::Effect(effect));
                queue(hwnd, Event::Commit);
            }
            0
        }
        WM_CLOSE => {
            unsafe {
                ShowWindow(hwnd, SW_HIDE);
            }
            queue(hwnd, Event::Close);
            0
        }
        WM_DPICHANGED => {
            if l != 0 {
                let rect = unsafe { *(l as *const RECT) };
                unsafe {
                    SetWindowPos(
                        hwnd,
                        null_mut(),
                        rect.left,
                        rect.top,
                        rect.right - rect.left,
                        rect.bottom - rect.top,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
            }
            layout(hwnd, (w as u16 as u32).max(96));
            font(hwnd, (w as u16 as u32).max(96));
            0
        }
        WM_NCDESTROY => {
            let old = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
            if old != 0 {
                unsafe {
                    DeleteObject(old as *mut _);
                }
            }
            unsafe { DefWindowProcW(hwnd, msg, w, l) }
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, w, l) },
    }
}

pub(super) struct Panel(HWND);

impl Panel {
    pub(super) fn open(owner: HWND, profile: Profile) -> anyhow::Result<Self> {
        let class = wide(CLASS);
        let title = wide("TokTock Opacity");
        unsafe {
            let controls = INITCOMMONCONTROLSEX {
                dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
                dwICC: ICC_BAR_CLASSES,
            };
            anyhow::ensure!(
                InitCommonControlsEx(&controls) != 0,
                "Cannot initialize opacity controls."
            );
            let instance = GetModuleHandleW(null());
            let wc = WNDCLASSW {
                hInstance: instance,
                lpfnWndProc: Some(proc),
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                hbrBackground: (COLOR_WINDOW + 1) as HBRUSH,
                lpszClassName: class.as_ptr(),
                ..WNDCLASSW::default()
            };
            // Class remains registered when the panel is closed and reopened.
            if RegisterClassW(&wc) == 0 {
                anyhow::ensure!(
                    GetLastError() == ERROR_CLASS_ALREADY_EXISTS,
                    "Cannot register opacity panel."
                );
            }
            let mut owner_rect = RECT::default();
            GetWindowRect(owner, &mut owner_rect);
            let dpi = GetDpiForWindow(owner).max(96);
            let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU;
            let mut rect = RECT {
                left: 0,
                top: 0,
                right: scale(320, dpi),
                bottom: scale(356, dpi),
            };
            AdjustWindowRectExForDpi(&mut rect, style, 0, 0, dpi);
            let width = rect.right - rect.left;
            let height = rect.bottom - rect.top;
            let mut info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..MONITORINFO::default()
            };
            let mut x = owner_rect.left + scale(24, dpi);
            let mut y = owner_rect.top + scale(36, dpi);
            if GetMonitorInfoW(
                MonitorFromWindow(owner, MONITOR_DEFAULTTONEAREST),
                &mut info,
            ) != 0
            {
                let work = info.rcWork;
                x = x.clamp(work.left, (work.right - width).max(work.left));
                y = y.clamp(work.top, (work.bottom - height).max(work.top));
            }
            let hwnd = CreateWindowExW(
                0,
                class.as_ptr(),
                title.as_ptr(),
                style,
                x,
                y,
                width,
                height,
                owner,
                null_mut(),
                instance,
                null_mut(),
            );
            anyhow::ensure!(!hwnd.is_null(), "Cannot open opacity panel.");
            let panel = Self(hwnd);
            let values = [profile.whole, profile.background, profile.ink];
            for (i, id) in SLIDERS.into_iter().enumerate() {
                let static_class = wide("STATIC");
                let caption = wide(LABELS[i]);
                let text = CreateWindowExW(
                    0,
                    static_class.as_ptr(),
                    caption.as_ptr(),
                    WS_CHILD | WS_VISIBLE,
                    0,
                    0,
                    1,
                    1,
                    hwnd,
                    (id - 100 + 110) as HMENU,
                    instance,
                    null_mut(),
                );
                let track = CreateWindowExW(
                    0,
                    TRACKBAR_CLASSW,
                    null(),
                    WS_CHILD | WS_VISIBLE | WS_TABSTOP | TBS_HORZ,
                    0,
                    0,
                    1,
                    1,
                    hwnd,
                    id as HMENU,
                    instance,
                    null_mut(),
                );
                anyhow::ensure!(
                    !text.is_null() && !track.is_null(),
                    "Cannot create opacity controls."
                );
                let original = GetWindowLongPtrW(track, GWLP_WNDPROC);
                SetWindowLongPtrW(track, GWLP_USERDATA, original);
                SetWindowLongPtrW(track, GWLP_WNDPROC, track_proc as *const () as isize);
                SendMessageW(track, TBM_SETRANGEMIN, 0, if i == 1 { 0 } else { 20 });
                SendMessageW(track, TBM_SETRANGEMAX, 0, 100);
                SendMessageW(track, TBM_SETPOS, 1, values[i] as isize);
                label(hwnd, i, values[i]);
            }
            let button = wide("BUTTON");
            for (id, caption) in [(CLEAR, "Clear"), (GLASS, "Glass (experimental)")] {
                let caption = wide(caption);
                let control = CreateWindowExW(
                    0,
                    button.as_ptr(),
                    caption.as_ptr(),
                    WS_CHILD
                        | WS_VISIBLE
                        | WS_TABSTOP
                        | BS_AUTORADIOBUTTON as u32
                        | if id == CLEAR { WS_GROUP } else { 0 },
                    0,
                    0,
                    1,
                    1,
                    hwnd,
                    id as HMENU,
                    instance,
                    null_mut(),
                );
                anyhow::ensure!(
                    !control.is_null(),
                    "Cannot create background effect controls."
                );
            }
            SendMessageW(
                GetDlgItem(
                    hwnd,
                    if profile.effect == BackgroundEffect::Clear {
                        CLEAR
                    } else {
                        GLASS
                    },
                ),
                BM_SETCHECK,
                BST_CHECKED as usize,
                0,
            );
            // Repeated DWM failures can include several HRESULTs. Leave the
            // complete text selectable and scrollable at any DPI.
            let status_class = wide("EDIT");
            let status = wide("Clear active");
            anyhow::ensure!(
                !CreateWindowExW(
                    0,
                    status_class.as_ptr(),
                    status.as_ptr(),
                    WS_CHILD
                        | WS_VISIBLE
                        | WS_TABSTOP
                        | WS_VSCROLL
                        | (ES_READONLY | ES_MULTILINE) as u32,
                    0,
                    0,
                    1,
                    1,
                    hwnd,
                    STATUS as HMENU,
                    instance,
                    null_mut(),
                )
                .is_null(),
                "Cannot create background effect status."
            );
            layout(hwnd, GetDpiForWindow(hwnd).max(96));
            font(hwnd, GetDpiForWindow(hwnd).max(96));
            ShowWindow(hwnd, SW_SHOW);
            SetFocus(GetDlgItem(hwnd, SLIDERS[0]));
            Ok(panel)
        }
    }

    pub(super) fn focus(&self) {
        unsafe {
            ShowWindow(self.0, SW_SHOW);
            SetForegroundWindow(self.0);
        }
    }

    pub(super) fn status(&self, status: &str) {
        let status = wide(status);
        unsafe {
            SetDlgItemTextW(self.0, STATUS, status.as_ptr());
        }
    }

    // Call before TranslateMessage/DispatchMessage for tab navigation and Escape.
    pub(super) fn route(&self, msg: &MSG) -> bool {
        unsafe {
            if msg.hwnd != self.0 && IsChild(self.0, msg.hwnd) == 0 {
                return false;
            }
            if msg.message == WM_KEYDOWN && msg.wParam == 27 {
                SendMessageW(self.0, WM_CLOSE, 0, 0);
                return true;
            }
            IsDialogMessageW(self.0, msg) != 0
        }
    }

    pub(super) fn next_event(&self) -> Option<Event> {
        EVENTS.with_borrow_mut(|events| events.pop_front())
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.0);
        }
        EVENTS.with_borrow_mut(|events| events.clear());
    }
}
