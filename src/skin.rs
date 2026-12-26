use super::*;
use windows_sys::Win32::{
    Graphics::GdiPlus::*,
    UI::{
        Controls::{ODS_DISABLED, ODS_FOCUS, ODS_NOFOCUSRECT, ODS_SELECTED, WM_MOUSELEAVE},
        Shell::DefSubclassProc,
    },
};

pub const RECORDER: RECT = RECT {
    left: 0,
    top: 76,
    right: 475,
    bottom: 470,
};
pub const STEPPER: RECT = RECT {
    left: 775,
    top: 220,
    right: 845,
    bottom: 268,
};
pub const QUALITY_ROW: RECT = RECT {
    left: 504,
    top: 285,
    right: 890,
    bottom: 330,
};
pub const FIELD: u32 = 0x543231;
const PALE: u32 = 0xffe2db;
const INK: u32 = 0x482020;
const PEARL: u32 = 0xfff6f7ff;
const GLASS: u32 = 0x1affffff;
const SKY: &[u8] = include_bytes!("moon.bmp");

fn sky(dark: bool) -> &'static [u8] {
    static NIGHT: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    let pixels = &SKY[54..];
    if !dark {
        return pixels;
    }
    NIGHT.get_or_init(|| {
        let mut night = pixels.to_vec();
        // Preserve lunar detail and stars while reducing the violet glow in the shadows.
        for p in night.chunks_exact_mut(3) {
            let [b, g, r] = [p[0] as u32, p[1] as u32, p[2] as u32];
            let light = (2 * g + r) / 3;
            let silver = light * light / 390;
            p[0] = (10 + b / 6 + silver) as u8;
            p[1] = (7 + g / 5 + silver) as u8;
            p[2] = (5 + r / 6 + silver) as u8;
        }
        night
    })
}

// Each native control restores its own slice of the sky before drawing the glass over it.
unsafe fn paint(dc: HDC, x: i32, y: i32, w: i32, h: i32, draw: impl FnOnce(HDC)) {
    let mem = CreateCompatibleDC(dc);
    let bmp = CreateCompatibleBitmap(dc, w, h);
    let old = SelectObject(mem, bmp);
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: WIDTH,
            biHeight: HEIGHT,
            biPlanes: 1,
            biBitCount: 24,
            ..Default::default()
        },
        ..Default::default()
    };
    StretchDIBits(
        mem,
        0,
        0,
        w,
        h,
        x,
        HEIGHT - y - h,
        w,
        h,
        sky(dark_theme()).as_ptr().cast(),
        &info,
        DIB_RGB_COLORS,
        SRCCOPY,
    );
    SetBkMode(mem, TRANSPARENT as i32);
    draw(mem);
    BitBlt(dc, 0, 0, w, h, mem, 0, 0, SRCCOPY);
    SelectObject(mem, old);
    DeleteObject(bmp);
    DeleteDC(mem);
}

unsafe fn text(
    dc: HDC,
    s: &str,
    (x, y, w, h): (i32, i32, i32, i32),
    size: i32,
    weight: i32,
    color: u32,
    align: u32,
) {
    let family = if matches!(s.chars().next(), Some('\u{e000}'..='\u{f8ff}')) {
        "Segoe MDL2 Assets"
    } else {
        "Segoe UI"
    };
    let f = font(size, weight, family);
    let old = SelectObject(dc, f);
    SetTextColor(dc, color);
    let mut r = RECT {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    };
    let flags = DT_NOPREFIX | DT_END_ELLIPSIS | align;
    let layout = if align & DT_WORDBREAK != 0 {
        0
    } else {
        DT_VCENTER | DT_SINGLELINE
    };
    DrawTextW(dc, wide(s).as_ptr(), -1, &mut r, flags | layout);
    SelectObject(dc, old);
    DeleteObject(f);
}

unsafe fn shapes(dc: HDC, draw: impl FnOnce(*mut GpGraphics)) {
    let mut g = null_mut();
    if GdipCreateFromHDC(dc, &mut g) == 0 {
        GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
        draw(g);
        GdipDeleteGraphics(g);
    }
}

unsafe fn rounded(
    g: *mut GpGraphics,
    (x, y, w, h): (i32, i32, i32, i32),
    r: i32,
    fill: u32,
    border: u32,
) {
    let mut path = null_mut();
    GdipCreatePath(FillModeWinding, &mut path);
    let d = r * 2;
    for (left, top, angle) in [
        (x, y, 180.),
        (x + w - d, y, 270.),
        (x + w - d, y + h - d, 0.),
        (x, y + h - d, 90.),
    ] {
        GdipAddPathArcI(path, left, top, d, d, angle, 90.);
    }
    GdipClosePathFigure(path);
    if fill != 0 {
        let mut brush = null_mut();
        GdipCreateSolidFill(fill, &mut brush);
        GdipFillPath(g, brush.cast(), path);
        GdipDeleteBrush(brush.cast());
    }
    if border != 0 {
        let mut pen = null_mut();
        GdipCreatePen1(border, 1.5, UnitPixel, &mut pen);
        GdipDrawPath(g, pen, path);
        GdipDeletePen(pen);
    }
    GdipDeletePath(path);
}

unsafe fn orbit(g: *mut GpGraphics, progress: f32) {
    let mut pen = null_mut();
    GdipCreatePen1(0x7affffff, 1.5, UnitPixel, &mut pen);
    GdipSetPenDashStyle(pen, DashStyleDot);
    GdipSetPenDashOffset(pen, 0.5);
    GdipDrawArc(g, pen, 116., 95., 260., 260., -90., 360.);
    GdipDeletePen(pen);
    if progress > 0. {
        GdipCreatePen1(PEARL, 3., UnitPixel, &mut pen);
        GdipDrawArc(g, pen, 116., 95., 260., 260., -90., 360. * progress);
        GdipDeletePen(pen);
    }
    let angle = progress * std::f32::consts::TAU;
    let x = 246 + (130. * angle.sin()).round() as i32;
    let y = 225 - (130. * angle.cos()).round() as i32;
    rounded(g, (x - 10, y - 10, 20, 20), 10, 0x34ffffff, 0);
    rounded(g, (x - 5, y - 5, 10, 10), 5, PEARL, 0);
}

unsafe fn row(dc: HDC, y: i32, icon: &str, label: &str) {
    text(dc, icon, (505, y - 14, 25, 28), 19, 400, PALE, DT_CENTER);
    text(dc, label, (543, y - 15, 174, 30), 17, 500, TEXT, DT_LEFT);
}

pub unsafe fn window(dc: HDC, app: &App) {
    let seconds = read_number(app.item(DURATION), 0);
    let recording = app.child.is_some();
    let title = if app.retry_at.is_some() {
        "Переподключение"
    } else if recording {
        "Идёт запись"
    } else if app.job.is_some() {
        "Сохранение клипа"
    } else {
        "Готово к записи"
    };
    let badge = if recording {
        format!("{} / {} с", app.ready, app.config.replay_seconds)
    } else if (15..=60).contains(&seconds) {
        format!("{seconds} с")
    } else {
        "15–60 с".into()
    };
    let (fps, bitrate) = profile(app.quality);
    let rate = format!("{fps} FPS  ·  {} Мбит/с", bitrate.trim_end_matches('M'));
    paint(dc, 0, 0, WIDTH, HEIGHT, |dc| {
        let badge_width = if recording { 100 } else { 80 };
        let badge_rect = (343 - badge_width / 2, 295, badge_width, 36);
        shapes(dc, |g| {
            orbit(g, app.ready as f32 / app.config.replay_seconds as f32);
            rounded(g, badge_rect, 18, PEARL, 0);
            rounded(g, (45, 35, 8, 8), 4, PEARL, 0);
            let focus = GetFocus() == app.item(DURATION);
            rounded(
                g,
                (781, 225, 63, 38),
                13,
                if app.config.dark_theme {
                    0xff0b1016
                } else {
                    0xff313254
                },
                if focus { PEARL } else { 0x25ffffff },
            );
        });
        text(dc, "\u{e72c}", (28, 17, 42, 42), 31, 400, TEXT, DT_CENTER);
        text(
            dc,
            "Instant Replay",
            (76, 16, 235, 44),
            22,
            600,
            TEXT,
            DT_LEFT,
        );
        text(dc, &badge, badge_rect, 17, 600, INK, DT_CENTER);
        text(dc, title, (16, 372, 460, 48), 32, 600, TEXT, DT_CENTER);
        text(
            dc,
            "Настройки записи",
            (506, 95, 378, 39),
            24,
            600,
            TEXT,
            DT_LEFT,
        );
        row(dc, 174, "\u{e7f4}", "Монитор");
        row(dc, 244, "\u{e916}", "Длина клипа");
        text(dc, "с", (821, 229, 15, 29), 16, 500, PALE, DT_CENTER);
        row(dc, 307, "\u{e8b2}", "Качество");
        text(dc, &rate, (692, 291, 193, 32), 15, 400, PALE, DT_RIGHT);
        row(dc, 431, "\u{e92e}", "Сохранить клип");
    });
}

pub unsafe extern "system" fn button_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    match msg {
        WM_SETCURSOR => {
            SetCursor(LoadCursorW(null_mut(), IDC_HAND));
            return 1;
        }
        WM_MOUSEMOVE if GetWindowLongPtrW(hwnd, GWLP_USERDATA) == 0 => {
            let mut e = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            TrackMouseEvent(&mut e);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 1);
            InvalidateRect(hwnd, ptr::null(), 0);
        }
        WM_MOUSELEAVE => {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            InvalidateRect(hwnd, ptr::null(), 0);
        }
        _ => {}
    }
    DefSubclassProc(hwnd, msg, wp, lp)
}

pub unsafe fn draw(item: &DRAWITEMSTRUCT, app: &App) {
    let id = item.CtlID as usize;
    let hwnd = item.hwndItem;
    let (w, h) = (item.rcItem.right, item.rcItem.bottom);
    let mut origin = POINT::default();
    MapWindowPoints(hwnd, app.hwnd, &mut origin, 1);
    let mut buf = [0u16; 512];
    let n = GetWindowTextW(hwnd, buf.as_mut_ptr(), 512) as usize;
    let label = String::from_utf16_lossy(&buf[..n]);
    let state = item.itemState;
    let enabled = state & ODS_DISABLED == 0;
    let pressed = state & ODS_SELECTED != 0;
    let hot = enabled && GetWindowLongPtrW(hwnd, GWLP_USERDATA) != 0;
    let focus = state & (ODS_FOCUS | ODS_NOFOCUSRECT) == ODS_FOCUS;
    let fg = if enabled { TEXT } else { PALE };
    let outline = if focus { PEARL } else { 0x27ffffff };
    let glass = if pressed {
        0x50ffffff
    } else if hot {
        0x34ffffff
    } else {
        GLASS
    };
    let pearl = if pressed {
        0xffc7cef4
    } else if hot {
        0xffffffff
    } else {
        PEARL
    };
    let dy = pressed as i32;
    paint(item.hDC, origin.x, origin.y, w, h, |dc| {
        let middle = (0, dy, w, h);
        let pill = (2, 2 + dy, w - 5, h - 5);
        match id {
            STATUS => text(
                dc,
                &label,
                (2, 1, w - 4, h - 1),
                16,
                400,
                TEXT,
                DT_CENTER | DT_WORDBREAK,
            ),
            START | STOP => {
                let start = id == START;
                let dot = if start { 77 } else { 55 };
                shapes(dc, |g| {
                    if focus {
                        rounded(g, (1, 1, w - 3, h - 3), 31, 0, PEARL);
                    }
                    rounded(
                        g,
                        (5, 5 + dy, w - 10, h - 10),
                        28,
                        if enabled { pearl } else { 0x88ffffff },
                        0,
                    );
                    rounded(
                        g,
                        (dot, 26 + dy, 14, 14),
                        if start { 7 } else { 3 },
                        if start { 0xff3d4085 } else { 0xffb23959 },
                        0,
                    );
                });
                text(dc, &label, (27, dy, w - 27, h), 19, 600, INK, DT_CENTER);
            }
            ECONOMY | BALANCED | HIGH => {
                let selected = id == app.quality;
                shapes(dc, |g| {
                    let fill = if selected {
                        pearl
                    } else if hot || pressed {
                        glass
                    } else {
                        0
                    };
                    rounded(g, pill, 12, fill, if focus { 0xffa4b8ff } else { 0 });
                });
                text(
                    dc,
                    &label,
                    middle,
                    16,
                    600,
                    if selected { INK } else { fg },
                    DT_CENTER,
                );
            }
            MONITOR | BIND => {
                let monitor = id == MONITOR;
                let listening = !monitor && app.listening;
                let width = if monitor || listening {
                    w - 5
                } else {
                    (label.len() as i32 * 9 + 58).clamp(112, w - 5)
                };
                let left = w - 3 - width;
                shapes(dc, |g| {
                    rounded(
                        g,
                        (left, 2 + dy, width, h - 5),
                        14,
                        if listening { pearl } else { glass },
                        outline,
                    )
                });
                let right = if listening { 0 } else { 28 };
                text(
                    dc,
                    &label,
                    (left + 4, dy, width - right - 4, h),
                    16,
                    600,
                    if listening { INK } else { fg },
                    DT_CENTER,
                );
                if !listening {
                    text(
                        dc,
                        if monitor { "\u{e70d}" } else { "\u{e70f}" },
                        (w - 38, dy, 26, h),
                        14,
                        400,
                        PALE,
                        DT_CENTER,
                    );
                }
            }
            AUDIO => {
                let on = app.config.system_audio;
                shapes(dc, |g| {
                    rounded(
                        g,
                        (330, 10 + dy, 53, 30),
                        15,
                        if on { pearl } else { glass },
                        outline,
                    );
                    rounded(
                        g,
                        (if on { 356 } else { 334 }, 14 + dy, 22, 22),
                        11,
                        if on { 0xff444c95 } else { PEARL },
                        0,
                    );
                });
                text(dc, "\u{e767}", (3, dy, 25, h), 19, 400, PALE, DT_CENTER);
                text(dc, &label, (41, dy, 270, h), 17, 500, fg, DT_LEFT);
            }
            CLIPS | THEME => {
                shapes(dc, |g| rounded(g, pill, 19, glass, outline));
                let icon = if id == CLIPS {
                    "\u{e714}"
                } else if app.config.dark_theme {
                    "\u{e706}"
                } else {
                    "\u{e708}"
                };
                text(dc, icon, (13, dy, 27, h), 18, 400, fg, DT_CENTER);
                text(dc, &label, (43, dy, w - 48, h), 16, 600, fg, DT_LEFT);
            }
            _ => {
                let icon = match id {
                    SHORTER | MINIMIZE => "\u{e921}",
                    LONGER => "\u{e710}",
                    _ => "\u{e8bb}",
                };
                let fill = if id == CLOSE && hot {
                    0xcad14664
                } else {
                    glass
                };
                shapes(dc, |g| rounded(g, pill, (h - 5) / 2, fill, outline));
                text(
                    dc,
                    icon,
                    middle,
                    if matches!(id, MINIMIZE | CLOSE) {
                        14
                    } else {
                        16
                    },
                    400,
                    fg,
                    DT_CENTER,
                );
            }
        }
    });
}
