use crate::{
    buffer, capture,
    config::{self, Config},
    hotkey::Hotkey,
    muxer,
};
use std::{
    cell::RefCell,
    error::Error,
    fs, io,
    path::PathBuf,
    ptr::{self, null_mut},
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::{
        Gdi::*,
        GdiPlus::{GdiplusShutdown, GdiplusStartup, GdiplusStartupInput},
    },
    System::{LibraryLoader::GetModuleHandleW, SystemServices::SS_OWNERDRAW},
    UI::{
        Controls::{DRAWITEMSTRUCT, EM_SETLIMITTEXT, EM_SETREADONLY},
        Input::KeyboardAndMouse::*,
        Shell::{SetWindowSubclass, ShellExecuteW},
        WindowsAndMessaging::*,
    },
};

#[path = "skin.rs"]
mod skin;

const START: usize = 1;
const STOP: usize = 2;
const MONITOR: usize = 3;
const DURATION: usize = 4;
const BALANCED: usize = 5;
const AUDIO: usize = 6;
const STATUS: usize = 7;
const ECONOMY: usize = 8;
const HIGH: usize = 9;
const BIND: usize = 10;
const SHORTER: usize = 12;
const LONGER: usize = 13;
const CLIPS: usize = 14;
const MINIMIZE: usize = 15;
const CLOSE: usize = 16;
const THEME: usize = 17;
fn theme_action(dark: bool) -> &'static str {
    if dark {
        "Светлая тема"
    } else {
        "Тёмная тема"
    }
}
fn dark_theme() -> bool {
    APP.with(|slot| {
        slot.try_borrow()
            .ok()
            .and_then(|s| s.as_ref().map(|a| a.config.dark_theme))
            .unwrap_or_default()
    })
}
const BIND_BLUR: usize = BIND | ((BN_KILLFOCUS as usize) << 16);
const DURATION_CHANGED: usize = DURATION | ((EN_CHANGE as usize) << 16);
const HOTKEY_ID: i32 = 11;
const BG: u32 = 0x482222;
const ACCENT: u32 = 0xffdfcd;
const TEXT: u32 = 0xfffbfb;
const WIDTH: i32 = 944;
const HEIGHT: i32 = 576;

fn profile(id: usize) -> (u32, &'static str) {
    match id {
        ECONOMY => (30, "8M"),
        HIGH => (60, "35M"),
        _ => (60, "20M"),
    }
}

fn monitor_name(index: usize, d: &Display) -> String {
    format!("{}  ·  {} × {}", index + 1, d.width, d.height)
}
const ENGINE: &[u8] = include_bytes!(env!(
    "INSTANT_REPLAY_FFMPEG",
    "Set INSTANT_REPLAY_FFMPEG to the absolute path of ffmpeg.exe"
));
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
#[derive(Clone, Copy)]
struct Display {
    device: [u16; 32],
    x: i32,
    y: i32,
    width: u32,
    height: u32,
}
struct App {
    hwnd: HWND,
    toast: HWND,
    displays: Vec<Display>,
    monitor: usize,
    quality: usize,
    ready: u64,
    child: Option<capture::Capture>,
    retry_at: Option<Instant>,
    retries: u8,
    listening: bool,
    config_path: PathBuf,
    config: Config,
    job: Option<thread::JoinHandle<Result<PathBuf, String>>>,
    closing: bool,
    last_prune: Instant,
}
thread_local! {static APP:RefCell<Option<App>>=const { RefCell::new(None) };}

unsafe fn font(size: i32, weight: i32, family: &str) -> HFONT {
    CreateFontW(
        -size,
        0,
        0,
        0,
        weight,
        0,
        0,
        0,
        1,
        0,
        0,
        5,
        0,
        wide(family).as_ptr(),
    )
}
unsafe fn paint_rect(dc: HDC, r: &RECT, color: u32) {
    SetDCBrushColor(dc, color);
    FillRect(dc, r, GetStockObject(DC_BRUSH) as _);
}
unsafe extern "system" fn toast_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_NCHITTEST => HTTRANSPARENT as LRESULT,
        WM_TIMER => {
            KillTimer(hwnd, 1);
            ShowWindow(hwnd, SW_HIDE);
            0
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(hwnd, &mut ps);
            let mut r = RECT::default();
            GetClientRect(hwnd, &mut r);
            paint_rect(dc, &r, if dark_theme() { 0x201813 } else { BG });
            let accent = if GetWindowLongPtrW(hwnd, GWLP_USERDATA) == 1 {
                ACCENT
            } else {
                0x6699ff
            };
            paint_rect(dc, &RECT { right: 5, ..r }, accent);
            let mut buf = [0u16; 512];
            let n = GetWindowTextW(hwnd, buf.as_mut_ptr(), 512) as usize;
            SetBkMode(dc, TRANSPARENT as i32);
            for (i, line) in buf[..n].split(|c| *c == 10).take(2).enumerate() {
                let f = if i == 0 {
                    font(20, 600, "Segoe UI")
                } else {
                    font(15, 400, "Segoe UI")
                };
                let prev = SelectObject(dc, f as _);
                SetTextColor(dc, if i == 0 { accent } else { TEXT });
                let mut row = RECT {
                    left: 22,
                    right: r.right - 15,
                    top: if i == 0 { 12 } else { 44 },
                    bottom: r.bottom,
                };
                DrawTextW(
                    dc,
                    line.as_ptr(),
                    line.len() as i32,
                    &mut row,
                    DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
                );
                SelectObject(dc, prev);
                DeleteObject(f as _);
            }
            EndPaint(hwnd, &ps);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
impl App {
    unsafe fn item(&self, id: usize) -> HWND {
        GetDlgItem(self.hwnd, id as i32)
    }
    unsafe fn status(&self, text: &str) {
        SetWindowTextW(self.item(STATUS), wide(text).as_ptr());
        InvalidateRect(self.item(STATUS), ptr::null(), 0);
        InvalidateRect(self.hwnd, &skin::RECORDER, 0);
    }
    unsafe fn hint(&self) {
        self.status(&format!(
            "Нажмите {}, чтобы сохранить клип",
            self.config.hotkey
        ));
    }
    unsafe fn notify(&self, title: &str, detail: &str, success: bool) {
        self.status(&format!("{title}  ·  {detail}"));
        let p = POINT {
            x: self.config.monitor_x,
            y: self.config.monitor_y,
        };
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST), &mut info) == 0 {
            return;
        }
        SetWindowLongPtrW(self.toast, GWLP_USERDATA, success as isize);
        SetWindowTextW(self.toast, wide(&format!("{title}\n{detail}")).as_ptr());
        SetWindowPos(
            self.toast,
            HWND_TOPMOST,
            info.rcWork.right - 424,
            info.rcWork.top + 24,
            400,
            80,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        InvalidateRect(self.toast, ptr::null(), 0);
        if SetTimer(self.toast, 1, 3500, None) == 0 {
            ShowWindow(self.toast, SW_HIDE);
        }
    }
    unsafe fn controls(&self) {
        let active = self.child.is_some() || self.retry_at.is_some();
        let can_edit = !active && self.job.is_none();
        for id in [
            START, MONITOR, SHORTER, LONGER, ECONOMY, BALANCED, HIGH, AUDIO, BIND,
        ] {
            EnableWindow(self.item(id), can_edit as i32);
        }
        SendMessageW(self.item(DURATION), EM_SETREADONLY, (!can_edit) as usize, 0);
        EnableWindow(self.item(STOP), active as i32);
        ShowWindow(self.item(START), if active { SW_HIDE } else { SW_SHOWNA });
        ShowWindow(self.item(STOP), if active { SW_SHOWNA } else { SW_HIDE });
        InvalidateRect(self.hwnd, ptr::null(), 0);
    }
    unsafe fn change_duration(&self, delta: i32) {
        let edit = self.item(DURATION);
        let seconds = (read_number(edit, 30).min(60) as i32 + delta).clamp(15, 60);
        SetWindowTextW(edit, wide(&seconds.to_string()).as_ptr());
        InvalidateRect(self.hwnd, &skin::RECORDER, 0);
    }
    unsafe fn select_monitor(&mut self) {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        for (i, d) in self.displays.iter().enumerate() {
            let mut label = monitor_name(i, d);
            if d.x == 0 && d.y == 0 {
                label.push_str("  ·  основной");
            }
            let flags = if i == self.monitor {
                MF_CHECKED
            } else {
                MF_STRING
            };
            AppendMenuW(menu, flags, i + 1, wide(&label).as_ptr());
        }
        let button = self.item(MONITOR);
        let mut r = RECT::default();
        GetWindowRect(button, &mut r);
        let selected = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTALIGN,
            r.right,
            r.bottom + 4,
            0,
            self.hwnd,
            ptr::null(),
        );
        DestroyMenu(menu);
        if selected > 0 {
            self.monitor = selected as usize - 1;
            SetWindowTextW(
                button,
                wide(&monitor_name(self.monitor, &self.displays[self.monitor])).as_ptr(),
            );
            InvalidateRect(button, ptr::null(), 0);
        }
    }
    unsafe fn open_clips(&self) -> Result<(), Box<dyn Error>> {
        fs::create_dir_all(&self.config.output_dir)?;
        let path = wide(&self.config.output_dir.to_string_lossy());
        if ShellExecuteW(
            self.hwnd,
            ptr::null(),
            path.as_ptr(),
            ptr::null(),
            ptr::null(),
            SW_SHOWNORMAL,
        ) as isize
            <= 32
        {
            return Err("Не удалось открыть папку с клипами".into());
        }
        Ok(())
    }
    unsafe fn listen(&mut self, on: bool) {
        self.listening = on;
        let label = if on {
            "Нажмите сочетание…"
        } else {
            &self.config.hotkey
        };
        SetWindowTextW(self.item(BIND), wide(label).as_ptr());
        InvalidateRect(self.item(BIND), ptr::null(), 0);
        if on {
            self.status("Например, Alt+Z   ·   Esc — отмена");
        } else {
            self.hint();
        }
    }
    unsafe fn register(&self, bind: Hotkey) -> Result<(), String> {
        if RegisterHotKey(
            self.hwnd,
            HOTKEY_ID,
            bind.modifiers | MOD_NOREPEAT,
            bind.key as u32,
        ) == 0
        {
            return Err(format!(
                "{} занято или недоступно. Выберите другое сочетание.",
                bind.name()
            ));
        }
        Ok(())
    }
    unsafe fn bind_key(&mut self, key: u16) {
        match key {
            VK_SHIFT | VK_CONTROL | VK_MENU => return,
            VK_ESCAPE => return self.listen(false),
            _ => {}
        }
        let Some(bind) = Hotkey::pressed(key) else {
            self.status("Ctrl, Alt или Shift + буква или цифра, либо F1–F11");
            return;
        };
        self.listen(false);
        if let Err(reason) = self.register(bind) {
            self.status(&reason);
            return;
        }
        UnregisterHotKey(self.hwnd, HOTKEY_ID);
        let name = bind.name();
        if let Err(e) = config::save_setting(&self.config_path, "hotkey", name.as_str()) {
            self.status(&format!("Не удалось сохранить сочетание: {e}"));
            return;
        }
        self.config.hotkey = name;
        self.listen(false);
        self.status(&format!("{} — сохранить клип", self.config.hotkey));
    }
    unsafe fn start(&mut self) -> Result<(), Box<dyn Error>> {
        if self.closing || self.child.is_some() || self.retry_at.is_some() || self.job.is_some() {
            return Ok(());
        }
        let d = *self.displays.get(self.monitor).ok_or("Выберите монитор")?;
        let seconds = read_number(self.item(DURATION), 0);
        if !(15..=60).contains(&seconds) {
            return Err("Укажите длительность от 15 до 60 секунд".into());
        }
        let (fps, rate) = profile(self.quality);
        let cfg = &mut self.config;
        cfg.replay_seconds = seconds;
        cfg.framerate = fps;
        cfg.bitrate = rate.into();
        cfg.monitor_x = d.x;
        cfg.monitor_y = d.y;
        cfg.monitor_width = d.width;
        cfg.monitor_height = d.height;
        fs::create_dir_all(&cfg.output_dir)?;
        let bind = Hotkey::parse(&cfg.hotkey).ok_or("Выберите сочетание для сохранения клипа")?;
        self.register(bind)?;
        self.retries = 0;
        if let Err(e) = self.connect() {
            UnregisterHotKey(self.hwnd, HOTKEY_ID);
            return Err(e);
        }
        self.controls();
        Ok(())
    }
    unsafe fn connect(&mut self) -> Result<(), Box<dyn Error>> {
        let d = self.displays.get(self.monitor).ok_or("Выберите монитор")?;
        let output =
            dxgi_output(&d.device).ok_or("Выбранный монитор недоступен для захвата DirectX")?;
        let ring = self.config.ring_dir();
        if ring.exists() {
            fs::remove_dir_all(&ring)?;
        }
        fs::create_dir(&ring)?;
        self.child = Some(capture::start(&self.config, output)?);
        self.retry_at = None;
        self.ready = 0;
        self.hint();
        Ok(())
    }
    unsafe fn stop(&mut self) {
        if self.retry_at.take().is_some() || self.child.is_some() {
            UnregisterHotKey(self.hwnd, HOTKEY_ID);
        }
        if let Some(child) = self.child.take() {
            capture::stop(child);
        }
        self.ready = 0;
        self.controls();
        if self.job.is_none() {
            let _ = fs::remove_dir_all(self.config.ring_dir());
            self.hint();
        } else {
            self.status("Завершаем сохранение клипа…");
        }
    }
    unsafe fn save(&mut self) {
        if self.retry_at.is_some() {
            self.notify(
                "Смена режима экрана",
                "Захват возобновится автоматически",
                false,
            );
            return;
        }
        if self.child.is_none() || self.job.is_some() {
            return;
        }
        let ready = match buffer::segments(&self.config) {
            Ok(files) => buffer::ready_seconds(&self.config, files.len()),
            Err(e) => {
                self.notify("Ошибка буфера", &e.to_string(), false);
                return;
            }
        };
        if ready < self.config.replay_seconds {
            self.notify(
                "Буфер заполняется",
                &format!(
                    "Готово {} из {} с. Повторите {} позже.",
                    ready, self.config.replay_seconds, self.config.hotkey
                ),
                false,
            );
            return;
        }
        let cfg = self.config.clone();
        match thread::Builder::new()
            .name("export".into())
            .spawn(move || muxer::save_replay(&cfg).map_err(|e| e.to_string()))
        {
            Ok(handle) => {
                self.job = Some(handle);
                self.status("Сохраняем клип…");
            }
            Err(e) => self.notify("Ошибка сохранения", &e.to_string(), false),
        }
    }
    unsafe fn tick(&mut self) {
        if self.closing && self.job.is_none() && IsWindowVisible(self.toast) == 0 {
            PostQuitMessage(0);
            return;
        }
        if self.job.is_none() && self.retry_at.is_some_and(|at| Instant::now() >= at) {
            if let Err(e) = self.connect() {
                self.retry_or_stop(&e.to_string());
            }
        }
        if self.child.as_mut().is_some_and(|c| !capture::is_running(c)) {
            let log =
                fs::read_to_string(self.config.ring_dir().join("capture.log")).unwrap_or_default();
            let reason = log
                .lines()
                .next()
                .unwrap_or("Проверьте монитор и видеокодер");
            if log.contains("ddagrab") || log.contains("887a0026") {
                self.retry_or_stop(reason);
            } else {
                self.stop();
                self.notify("Захват остановлен", reason, false);
            }
        }
        if self.job.as_ref().is_some_and(|j| j.is_finished()) {
            let result = self
                .job
                .take()
                .unwrap()
                .join()
                .unwrap_or_else(|_| Err("Сбой экспорта".into()));
            if self.child.is_none() && self.retry_at.is_none() {
                self.stop();
            }
            match result {
                Ok(path) => self.notify(
                    "Клип сохранён",
                    &path.file_name().unwrap_or_default().to_string_lossy(),
                    true,
                ),
                Err(e) => self.notify("Не удалось сохранить", &e, false),
            }
            if self.closing {
                ShowWindow(self.hwnd, SW_HIDE);
            }
        }
        // Export reads the closed segments directly. Don't prune them until it exits.
        if self.child.is_some()
            && self.job.is_none()
            && self.last_prune.elapsed() >= Duration::from_secs(1)
        {
            self.last_prune = Instant::now();
            if self.retries > 0 && self.config.ring_dir().join("segment_000002.mkv").exists() {
                self.retries = 0;
            }
            match buffer::prune(&self.config) {
                Ok(seconds) if seconds != self.ready => {
                    self.ready = seconds;
                    InvalidateRect(self.hwnd, &skin::RECORDER, 0);
                }
                Ok(_) => {}
                Err(e) => {
                    self.stop();
                    self.notify("Ошибка буфера", &e.to_string(), false);
                }
            }
        }
    }
    unsafe fn retry_or_stop(&mut self, reason: &str) {
        if self.retries >= 5 {
            self.stop();
            self.notify("Захват остановлен", reason, false);
            return;
        }
        if let Some(child) = self.child.take() {
            capture::stop(child);
        }
        self.retries += 1;
        self.ready = 0;
        self.retry_at = Some(Instant::now() + Duration::from_millis(800));
        self.status("Смена режима экрана · восстанавливаем захват…");
    }
}
unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_NCHITTEST => {
            let mut pt = POINT {
                x: lp as i16 as i32,
                y: (lp >> 16) as i16 as i32,
            };
            ScreenToClient(hwnd, &mut pt);
            if pt.y < 76 && ChildWindowFromPoint(hwnd, pt) == hwnd {
                HTCAPTION as LRESULT
            } else {
                HTCLIENT as LRESULT
            }
        }
        WM_ERASEBKGND => 1,
        WM_PAINT | WM_PRINTCLIENT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = if msg == WM_PAINT {
                BeginPaint(hwnd, &mut ps)
            } else {
                wp as HDC
            };
            APP.with(|slot| {
                if let Ok(state) = slot.try_borrow() {
                    if let Some(app) = &*state {
                        skin::window(dc, app);
                    }
                }
            });
            if msg == WM_PAINT {
                EndPaint(hwnd, &ps);
            }
            0
        }
        WM_DRAWITEM if wp != 0 => {
            let item = &*(lp as *const DRAWITEMSTRUCT);
            APP.with(|slot| {
                if let Ok(state) = slot.try_borrow() {
                    if let Some(app) = &*state {
                        skin::draw(item, app);
                    }
                } else {
                    // EnableWindow and SetWindowText can draw synchronously inside a state change.
                    InvalidateRect(item.hwndItem, ptr::null(), 0);
                }
            });
            1
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT => {
            let dc = wp as HDC;
            SetTextColor(dc, TEXT);
            let field = if dark_theme() { 0x16100b } else { skin::FIELD };
            SetBkColor(dc, field);
            SetDCBrushColor(dc, field);
            GetStockObject(DC_BRUSH) as LRESULT
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        WM_COMMAND if lp == 0 => 0,
        WM_COMMAND if wp == CLOSE => {
            PostMessageW(hwnd, WM_CLOSE, 0, 0);
            0
        }
        WM_COMMAND if wp == MINIMIZE => {
            ShowWindow(hwnd, SW_MINIMIZE);
            0
        }
        WM_COMMAND if wp == DURATION_CHANGED => {
            InvalidateRect(hwnd, &skin::RECORDER, 0);
            0
        }
        WM_COMMAND if wp & 0xffff == DURATION => {
            InvalidateRect(hwnd, &skin::STEPPER, 0);
            0
        }
        WM_COMMAND | WM_HOTKEY | WM_TIMER | WM_CLOSE => {
            let mut error = None;
            APP.with(|slot| {
                let Ok(mut state) = slot.try_borrow_mut() else {
                    return;
                };
                let app = &mut *state;
                if let Some(a) = app {
                    match msg {
                        WM_COMMAND if wp == START => {
                            if let Err(e) = a.start() {
                                error = Some(e.to_string())
                            }
                        }
                        WM_COMMAND if wp == STOP => a.stop(),
                        WM_COMMAND if wp == THEME => {
                            let dark = !a.config.dark_theme;
                            a.config.dark_theme = dark;
                            SetWindowTextW(a.item(THEME), wide(theme_action(dark)).as_ptr());
                            RedrawWindow(
                                hwnd,
                                ptr::null(),
                                null_mut(),
                                RDW_INVALIDATE | RDW_ALLCHILDREN,
                            );
                            InvalidateRect(a.toast, ptr::null(), 0);
                            if let Err(e) = config::save_setting(&a.config_path, "dark_theme", dark)
                            {
                                error = Some(format!("Не удалось сохранить тему: {e}"));
                            }
                        }
                        WM_COMMAND if wp == CLIPS => {
                            if let Err(e) = a.open_clips() {
                                error = Some(e.to_string());
                            }
                        }
                        WM_COMMAND if wp == MONITOR => a.select_monitor(),
                        WM_COMMAND if wp == SHORTER => a.change_duration(-1),
                        WM_COMMAND if wp == LONGER => a.change_duration(1),
                        WM_COMMAND if matches!(wp, ECONOMY | BALANCED | HIGH) => {
                            a.quality = wp;
                            for id in [ECONOMY, BALANCED, HIGH] {
                                InvalidateRect(a.item(id), ptr::null(), 0);
                            }
                            InvalidateRect(hwnd, &skin::QUALITY_ROW, 0);
                        }
                        WM_COMMAND if wp == AUDIO => {
                            a.config.system_audio = !a.config.system_audio;
                            InvalidateRect(a.item(AUDIO), ptr::null(), 0);
                        }
                        WM_COMMAND if wp == BIND => {
                            SetFocus(lp as HWND);
                            a.listen(!a.listening);
                        }
                        WM_COMMAND if wp == BIND_BLUR && a.listening => a.listen(false),
                        WM_HOTKEY if wp == HOTKEY_ID as usize => a.save(),
                        WM_TIMER => a.tick(),
                        WM_CLOSE => {
                            a.stop();
                            a.closing = true;
                            if a.job.is_none() {
                                PostQuitMessage(0);
                            }
                        }
                        _ => {}
                    }
                }
            });
            if let Some(e) = error {
                APP.with_borrow(|state| {
                    if let Some(a) = state {
                        a.status(&e);
                    }
                });
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
unsafe fn control(
    parent: HWND,
    class: &str,
    title: &str,
    style: i32,
    id: usize,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) -> HWND {
    CreateWindowExW(
        0,
        wide(class).as_ptr(),
        wide(title).as_ptr(),
        WS_CHILD | WS_VISIBLE | style as u32,
        x,
        y,
        w,
        h,
        parent,
        id as _,
        GetModuleHandleW(ptr::null()),
        ptr::null(),
    )
}

unsafe extern "system" fn enum_display(
    monitor: HMONITOR,
    _: HDC,
    _: *mut RECT,
    data: LPARAM,
) -> i32 {
    let displays = &mut *(data as *mut Vec<Display>);
    let mut info: MONITORINFOEXW = std::mem::zeroed();
    info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
    if GetMonitorInfoW(monitor, &mut info.monitorInfo) == 0 {
        return 1;
    }
    let r = info.monitorInfo.rcMonitor;
    displays.push(Display {
        device: info.szDevice,
        x: r.left,
        y: r.top,
        width: (r.right - r.left) as u32,
        height: (r.bottom - r.top) as u32,
    });
    1
}

fn device_name(raw: &[u16; 32]) -> String {
    let end = raw.iter().position(|&c| c == 0).unwrap_or(raw.len());
    String::from_utf16_lossy(&raw[..end])
}

fn dxgi_output(device: &[u16; 32]) -> Option<u32> {
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1};
    let name = device_name(device);
    unsafe {
        let factory = CreateDXGIFactory1::<IDXGIFactory1>().ok()?;
        let adapter = factory.EnumAdapters1(0).ok()?;
        // ddagrab opens outputs of the default D3D11 adapter in this order.
        for i in 0.. {
            let output = adapter.EnumOutputs(i).ok()?;
            let Ok(desc) = output.GetDesc() else {
                continue;
            };
            if device_name(&desc.DeviceName).eq_ignore_ascii_case(&name) {
                return Some(i);
            }
        }
    }
    None
}

fn read_number(hwnd: HWND, fallback: u64) -> u64 {
    let mut buf = [0u16; 32];
    unsafe {
        GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
    }
    String::from_utf16_lossy(&buf)
        .trim_matches(char::from(0))
        .parse()
        .unwrap_or(fallback)
}

pub fn show_error(message: &str) {
    unsafe {
        MessageBoxW(
            ptr::null_mut(),
            wide(message).as_ptr(),
            wide("Instant Replay").as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}

pub fn run() -> Result<(), Box<dyn Error>> {
    let path = std::env::current_exe()?.with_file_name("config.toml");
    let mut config = Config::load(&path)?;
    if let Some(bind) = Hotkey::parse(&config.hotkey) {
        config.hotkey = bind.name();
    }
    let session = std::env::temp_dir().join(format!(
        "InstantReplay-{}-{}",
        std::process::id(),
        chrono::Local::now().timestamp_micros()
    ));
    fs::create_dir(&session)?;
    config.ffmpeg = session.join("ffmpeg.exe");
    let result = fs::write(&config.ffmpeg, ENGINE)
        .map_err(Into::into)
        .and_then(|_| unsafe {
            let mut token = 0;
            let input = GdiplusStartupInput {
                GdiplusVersion: 1,
                ..Default::default()
            };
            if GdiplusStartup(&mut token, &input, null_mut()) != 0 {
                return Err("Не удалось запустить GDI+".into());
            }
            let result = window(config, path);
            GdiplusShutdown(token);
            result
        });
    let _ = fs::remove_dir_all(session);
    result
}
unsafe fn window(config: Config, config_path: PathBuf) -> Result<(), Box<dyn Error>> {
    let instance = GetModuleHandleW(ptr::null());
    let class = wide("InstantReplayWindow");
    let toast_class = wide("InstantReplayToast");
    let bg = CreateSolidBrush(BG);
    let mut wc = WNDCLASSW {
        lpfnWndProc: Some(wndproc),
        hInstance: instance,
        lpszClassName: class.as_ptr(),
        hbrBackground: bg,
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        ..Default::default()
    };
    if RegisterClassW(&wc) == 0 {
        return Err(io::Error::last_os_error().into());
    }
    wc.lpfnWndProc = Some(toast_proc);
    wc.lpszClassName = toast_class.as_ptr();
    if RegisterClassW(&wc) == 0 {
        return Err(io::Error::last_os_error().into());
    }
    let mut work = RECT::default();
    SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut work as *mut RECT).cast(), 0);
    let hwnd = CreateWindowExW(
        WS_EX_APPWINDOW,
        class.as_ptr(),
        wide("Instant Replay").as_ptr(),
        WS_POPUP | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN,
        work.left + ((work.right - work.left - WIDTH) / 2).max(0),
        work.top + ((work.bottom - work.top - HEIGHT) / 2).max(0),
        WIDTH,
        HEIGHT,
        null_mut(),
        null_mut(),
        instance,
        ptr::null(),
    );
    let toast = CreateWindowExW(
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED,
        toast_class.as_ptr(),
        wide("").as_ptr(),
        WS_POPUP,
        0,
        0,
        400,
        80,
        null_mut(),
        null_mut(),
        instance,
        ptr::null(),
    );
    if hwnd.is_null() || toast.is_null() {
        return Err(io::Error::last_os_error().into());
    }
    SetLayeredWindowAttributes(toast, 0, 250, LWA_ALPHA);
    SetWindowDisplayAffinity(toast, 0x11);
    SetWindowRgn(
        hwnd,
        CreateRoundRectRgn(0, 0, WIDTH + 1, HEIGHT + 1, 36, 36),
        0,
    );
    SetWindowRgn(toast, CreateRoundRectRgn(0, 0, 401, 81, 28, 28), 0);
    let mut displays: Vec<Display> = Vec::new();
    EnumDisplayMonitors(
        null_mut(),
        ptr::null(),
        Some(enum_display),
        &mut displays as *mut _ as LPARAM,
    );
    if displays.is_empty() {
        return Err("Не найден монитор".into());
    }
    let idx = displays
        .iter()
        .position(|d| d.x == config.monitor_x && d.y == config.monitor_y)
        .unwrap_or(0);
    let quality = if config.framerate == 30 {
        ECONOMY
    } else if config.bitrate == "35M" {
        HIGH
    } else {
        BALANCED
    };
    let button = |id, title: &str, x, y, w, h| {
        let handle = control(
            hwnd,
            "BUTTON",
            title,
            BS_OWNERDRAW | BS_NOTIFY | WS_TABSTOP as i32,
            id,
            x,
            y,
            w,
            h,
        );
        SetWindowSubclass(handle, Some(skin::button_proc), id, 0);
        handle
    };
    let start = button(START, "Начать запись", 88, 473, 316, 66);
    button(STOP, "Остановить запись", 88, 473, 316, 66);
    control(
        hwnd,
        "STATIC",
        "",
        SS_OWNERDRAW as i32,
        STATUS,
        30,
        422,
        432,
        46,
    );
    button(
        MONITOR,
        &monitor_name(idx, &displays[idx]),
        691,
        152,
        198,
        44,
    );
    button(SHORTER, "Уменьшить на секунду", 737, 223, 43, 43);
    let duration = control(
        hwnd,
        "EDIT",
        &config.replay_seconds.to_string(),
        ES_CENTER | ES_NUMBER | WS_TABSTOP as i32,
        DURATION,
        788,
        232,
        34,
        25,
    );
    let body = font(18, 600, "Segoe UI");
    SendMessageW(duration, WM_SETFONT, body as usize, 0);
    SendMessageW(duration, EM_SETLIMITTEXT, 2, 0);
    button(LONGER, "Увеличить на секунду", 846, 223, 43, 43);
    button(ECONOMY, "Эконом", 506, 336, 126, 40);
    button(BALANCED, "Баланс", 633, 336, 126, 40);
    button(HIGH, "Высокое", 760, 336, 126, 40);
    let bind = button(BIND, &config.hotkey, 694, 409, 195, 44);
    button(AUDIO, "Системный звук", 502, 479, 388, 50);
    button(THEME, theme_action(config.dark_theme), 508, 16, 158, 44);
    button(CLIPS, "Мои клипы", 674, 16, 144, 44);
    button(MINIMIZE, "Свернуть", 828, 17, 42, 42);
    button(CLOSE, "Закрыть", 875, 17, 42, 42);
    let app = App {
        hwnd,
        toast,
        displays,
        monitor: idx,
        quality,
        ready: 0,
        child: None,
        retry_at: None,
        retries: 0,
        listening: false,
        config_path,
        config,
        job: None,
        closing: false,
        last_prune: Instant::now(),
    };
    app.controls();
    app.hint();
    APP.set(Some(app));
    if SetTimer(hwnd, 1, 200, None) == 0 {
        return Err(io::Error::last_os_error().into());
    }
    ShowWindow(hwnd, SW_SHOW);
    SetFocus(start);
    let mut msg = MSG::default();
    while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
        if msg.hwnd == bind
            && matches!(
                msg.message,
                WM_KEYDOWN | WM_SYSKEYDOWN | WM_KEYUP | WM_SYSKEYUP
            )
            && APP.with_borrow_mut(|app| {
                let Some(a) = app.as_mut().filter(|a| a.listening) else {
                    return false;
                };
                let key = msg.wParam as u16;
                if matches!(msg.message, WM_KEYUP | WM_SYSKEYUP) {
                    // Windows may deliver only key-up when another app owns the shortcut.
                    if Hotkey::pressed(key).is_some() {
                        a.listen(false);
                        a.status("Сочетание недоступно. Выберите другое.");
                    }
                } else if msg.lParam & (1 << 30) == 0 {
                    a.bind_key(key);
                }
                true
            })
        {
            continue;
        }
        if IsDialogMessageW(hwnd, &msg) == 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    if let Some(mut app) = APP.take() {
        app.stop();
        if let Some(j) = app.job.take() {
            let _ = j.join();
        }
    }
    DestroyWindow(toast);
    DestroyWindow(hwnd);
    DeleteObject(body as _);
    Ok(())
}
