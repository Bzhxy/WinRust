//! Each pin owns its bitmap on its own message loop. Global actions send messages only.
use super::*;
use crate::wide;

static WINDOWS: Mutex<Vec<usize>> = Mutex::new(Vec::new());
const SHOW: u32 = WM_APP + 1;
const PASS: u32 = WM_APP + 2;

pub(crate) unsafe fn global(command: usize) {
    if command == 6 {
        std::thread::spawn(|| unsafe { paste() });
        return;
    }
    let windows = WINDOWS.lock().unwrap().clone();
    let show = !windows.iter().any(|&h| IsWindowVisible(h as HWND) != 0);
    let pass = command == 8 && !windows.iter().any(|&h| transparent(h as HWND));
    for h in windows {
        if command == 7 { PostMessageW(h as HWND, SHOW, show as _, 0); }
        else { PostMessageW(h as HWND, PASS, pass as _, 0); }
    }
}

unsafe fn paste() {
    use windows_sys::Win32::System::DataExchange::*;
    let bar = crate::BAR.load(Relaxed) as HWND;
    windows_sys::Win32::UI::HiDpi::SetThreadDpiAwarenessContext(-4isize as _);
    let mut bmp = null_mut();
    if IsClipboardFormatAvailable(2) != 0 && OpenClipboard(bar) != 0 {
        let raw = GetClipboardData(2);
        if !raw.is_null() { bmp = CopyImage(raw, IMAGE_BITMAP, 0, 0, LR_CREATEDIBSECTION); }
        CloseClipboard();
    }
    if bmp.is_null() {
        if let Some(text) = crate::hist::get_text_capped(bar, 8192).filter(|s| !s.trim().is_empty()) {
            bmp = render_text(&text);
        }
    }
    if bmp.is_null() { PostMessageW(bar, crate::SNIP, 9, 0); return; }
    let mut b: BITMAP = zeroed();
    GetObjectW(bmp, size_of::<BITMAP>() as _, (&mut b as *mut BITMAP).cast());
    let mut p: POINT = zeroed();
    GetCursorPos(&mut p);
    spawn_pinned_window(bmp, p.x - b.bmWidth / 2, p.y - b.bmHeight / 2, b.bmWidth, b.bmHeight);
}

unsafe fn render_text(value: &str) -> HBITMAP {
    let screen = GetDC(null_mut());
    let dc = CreateCompatibleDC(screen);
    let px = |n| n * GetDeviceCaps(screen, LOGPIXELSY as i32) / 96;
    let font = CreateFontW(-px(17), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, wide(ui_face()).as_ptr());
    let old_f = SelectObject(dc, font);
    let mut r = RECT { right: px(560), ..zeroed() };
    let mut chars = wide(value);
    let flags = DT_WORDBREAK | DT_NOPREFIX | DT_EXPANDTABS;
    DrawTextW(dc, chars.as_mut_ptr(), -1, &mut r, flags | DT_CALCRECT);
    let pad = px(14);
    let mut bg = RECT { right: r.right.max(px(80)) + pad * 2, bottom: r.bottom + pad * 2, ..zeroed() };
    let bmp = CreateCompatibleBitmap(screen, bg.right, bg.bottom);
    let old = SelectObject(dc, bmp);
    let brush = CreateSolidBrush(rgb(30, 34, 42));
    FillRect(dc, &bg, brush);
    DeleteObject(brush);
    InflateRect(&mut bg, -pad, -pad);
    SetBkMode(dc, TRANSPARENT as i32);
    SetTextColor(dc, rgb(245, 246, 249));
    DrawTextW(dc, chars.as_mut_ptr(), -1, &mut bg, flags);
    SelectObject(dc, old);
    SelectObject(dc, old_f);
    DeleteObject(font);
    DeleteDC(dc);
    ReleaseDC(null_mut(), screen);
    bmp
}

unsafe fn transparent(h: HWND) -> bool {
    (GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT) != 0
}

unsafe fn passthrough(h: HWND, on: bool) {
    let style = GetWindowLongW(h, GWL_EXSTYLE) as u32;
    let flags = if on { style | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE } else { style & !(WS_EX_TRANSPARENT | WS_EX_NOACTIVATE) };
    SetWindowLongW(h, GWL_EXSTYLE, flags as i32);
    SetWindowPos(h, null_mut(), 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOSIZE | SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
}

unsafe fn opacity(h: HWND, percent: i32) {
    let mut current = 255;
    GetLayeredWindowAttributes(h, null_mut(), &mut current, null_mut());
    let alpha = if percent == 0 { 255 } else { (current as i32 + percent * 13).clamp(26, 255) };
    SetLayeredWindowAttributes(h, 0, alpha as u8, LWA_ALPHA);
}

fn scaled(w: i32, h: i32, factor: f64) -> (i32, i32) {
    let px = |n: i32| (n as f64 * factor).round().max(1.0) as i32;
    (px(w), px(h))
}

#[cfg(test)]
mod tests {
    #[test]
    fn zoom_preserves_aspect_and_thin_images() {
        assert_eq!(super::scaled(640, 360, 0.2), (128, 72));
        assert_eq!(super::scaled(3000, 1, 0.1), (300, 1));
    }
}

unsafe fn zoom(h: HWND, code: usize) {
    let st = &mut *(GetWindowLongPtrW(h, GWLP_USERDATA) as *mut PinState);
    let mut r: RECT = zeroed();
    GetWindowRect(h, &mut r);
    let (w, height) = (r.right - r.left - 4, r.bottom - r.top - 4);
    let (sw, sh) = (st.src_w, st.src_h);
    let ratio = w as f64 / sw as f64;
    let (nw, nh) = match code {
        12 => if let Some(size) = st.full.take() { size } else {
            st.full = Some((w, height));
            scaled(sw, sh, (128.0 / sw.max(sh) as f64).min(ratio))
        },
        _ => {
            st.full = None;
            let k = match code { 3 => ratio * 1.1, 4 => ratio / 1.1, _ => 1.0 };
            scaled(sw, sh, k.clamp(16.0 / sw.max(sh) as f64, (16384.0 / sw.max(sh) as f64).max(1.0)))
        }
    };
    SetWindowPos(h, null_mut(), r.left + (w - nw)/2, r.top + (height - nh)/2, nw + 4, nh + 4, SWP_NOZORDER | SWP_NOACTIVATE);
}

unsafe fn transform(h: HWND, op: usize) {
    use windows_sys::Win32::Graphics::GdiPlus::*;
    let st = &mut *(GetWindowLongPtrW(h, GWLP_USERDATA) as *mut PinState);
    let mut image = null_mut();
    if GdipCreateBitmapFromHBITMAP(st.bmp, null_mut(), &mut image) != 0 { return; }
    let kind = match op { 7 => Rotate270FlipNone, 8 => Rotate90FlipNone, 9 => RotateNoneFlipX, _ => RotateNoneFlipY };
    let mut bmp = null_mut();
    if GdipImageRotateFlip(image as _, kind) == 0 { GdipCreateHBITMAPFromBitmap(image, &mut bmp, 0); }
    GdipDisposeImage(image as _);
    if bmp.is_null() { return; }
    DeleteObject(st.bmp);
    st.bmp = bmp;
    if op <= 8 {
        std::mem::swap(&mut st.src_w, &mut st.src_h);
        st.full = st.full.map(|(w, h)| (h, w));
        let mut r: RECT = zeroed();
        GetWindowRect(h, &mut r);
        let (w, height) = (r.right - r.left, r.bottom - r.top);
        SetWindowPos(h, null_mut(), r.left + (w-height)/2, r.top + (height-w)/2, height, w, SWP_NOACTIVATE | SWP_NOZORDER);
    }
    InvalidateRect(h, null(), 0);
}

unsafe fn menu(h: HWND) {
    let menu = CreatePopupMenu();
    let thumb = (*(GetWindowLongPtrW(h, GWLP_USERDATA) as *const PinState)).full.is_some();
    let lines = [
        t!("Копировать", "Copy image", zh: "复制图片"),
        t!("Сохранить как…", "Save as…", zh: "另存为…"),
        t!("Увеличить", "Zoom in", zh: "放大    滚轮向上"),
        t!("Уменьшить", "Zoom out", zh: "缩小    滚轮向下"),
        t!("Исходный размер", "Actual size", zh: "恢复原始大小"),
        t!("Сбросить прозрачность", "Reset opacity", zh: "恢复不透明    Ctrl+滚轮调节"),
        t!("Влево 90°", "Rotate left 90°", zh: "向左旋转 90°"),
        t!("Вправо 90°", "Rotate right 90°", zh: "向右旋转 90°"),
        t!("Отразить по горизонтали", "Flip horizontally", zh: "水平翻转"),
        t!("Отразить по вертикали", "Flip vertically", zh: "垂直翻转"),
        t!("Пропускать щелчки", "Click-through", zh: "鼠标穿透"),
        if thumb { t!("Развернуть", "Restore size", zh: "退出缩略图模式") } else { t!("Миниатюра", "Thumbnail", zh: "缩略图模式") },
        t!("Закрыть", "Close pin", zh: "关闭贴图    Esc"),
    ];
    for (n, label) in lines.iter().enumerate() {
        if n == 5 {
            AppendMenuW(menu, MF_STRING, 14, wide(t!("Прозрачнее", "Decrease opacity", zh: "降低不透明度")).as_ptr());
            AppendMenuW(menu, MF_STRING, 15, wide(t!("Плотнее", "Increase opacity", zh: "提高不透明度")).as_ptr());
        }
        if matches!(n, 2 | 6 | 10 | 12) { AppendMenuW(menu, MF_SEPARATOR, 0, null()); }
        AppendMenuW(menu, MF_STRING, n + 1, wide(label).as_ptr());
    }
    let mut p: POINT = zeroed();
    GetCursorPos(&mut p);
    SetForegroundWindow(h);
    let id = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, 0, h, null()) as usize;
    DestroyMenu(menu);
    if GetWindowLongPtrW(h, GWLP_USERDATA) == 0 { return; }
    match id {
        1 => {
            let copy = CopyImage((*(GetWindowLongPtrW(h, GWLP_USERDATA) as *const PinState)).bmp, IMAGE_BITMAP, 0, 0, LR_CREATEDIBSECTION);
            if !copy.is_null() && crate::copy_bitmap(copy) { crate::shot::success(""); }
        }
        2 => if let Some(path) = crate::settings::pick_file(h, true, "PNG (*.png)\0*.png\0", "png", "WinRust.png") {
            let ptr = GetWindowLongPtrW(h, GWLP_USERDATA) as *const PinState;
            if !ptr.is_null() && crate::shot::encode((*ptr).bmp, std::path::Path::new(&path), "png") { crate::shot::success(&path); }
        },
        3..=5 | 12 => zoom(h, id),
        6 => opacity(h, 0),
        14 => opacity(h, -1),
        15 => opacity(h, 1),
        7..=10 => transform(h, id),
        11 => {
            passthrough(h, true);
            PostMessageW(crate::BAR.load(Relaxed) as HWND, crate::SNIP, 10, 0);
        }
        13 => { DestroyWindow(h); }
        _ => {}
    }
}

struct PinState {
    bmp: HBITMAP,
    src_w: i32,
    src_h: i32,
    full: Option<(i32, i32)>,
}

/// Spawns a lightweight always-on-top draggable and resizable preview window showing the captured snip.
/// Drag edges/corners or scroll wheel to resize; right-click for actions; double-click, or Esc closes it and frees its bitmap.
pub(super) fn spawn_pinned_window(bmp: HBITMAP, x: i32, y: i32, w: i32, h: i32) {
    let bmp_raw = bmp as isize;
    std::thread::spawn(move || unsafe {
        windows_sys::Win32::UI::HiDpi::SetThreadDpiAwarenessContext(-4isize as _);
        let (cls, hi) = (crate::wide("WinRustSnipPin"), GetModuleHandleW(null()));
        let mut wc: WNDCLASSW = zeroed();
        wc.lpfnWndProc = Some(pin_proc);
        wc.style = CS_DBLCLKS | CS_HREDRAW | CS_VREDRAW;
        wc.hInstance = hi;
        wc.hCursor = LoadCursorW(null_mut(), IDC_SIZEALL);
        wc.lpszClassName = cls.as_ptr();
        RegisterClassW(&wc);
        let hw = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED,
            cls.as_ptr(),
            null(),
            WS_POPUP | WS_THICKFRAME,
            x,
            y,
            w + 4,
            h + 4,
            null_mut(),
            null_mut(),
            hi,
            null(),
        );
        if hw.is_null() {
            DeleteObject(bmp_raw as HBITMAP);
            return;
        }
        let st = Box::new(PinState { bmp: bmp_raw as HBITMAP, src_w: w.max(1), src_h: h.max(1), full: None });
        SetWindowLongPtrW(hw, GWLP_USERDATA, Box::into_raw(st) as isize);
        SetWindowPos(hw, null_mut(), x, y, w + 4, h + 4, SWP_NOZORDER | SWP_FRAMECHANGED);
        SetLayeredWindowAttributes(hw, 0, 255, LWA_ALPHA);
        WINDOWS.lock().unwrap().push(hw as usize);
        ShowWindow(hw, SW_SHOW);
        InvalidateRect(hw, null(), 0);
        let mut m: MSG = zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    });
}

unsafe extern "system" fn pin_proc(hw: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        PASS => { passthrough(hw, wp != 0); 0 }
        SHOW => { ShowWindow(hw, if wp == 0 { SW_HIDE } else { SW_SHOWNOACTIVATE }); 0 }
        WM_NCCALCSIZE if wp != 0 => 0,
        WM_ERASEBKGND => 1,
        WM_NCHITTEST => {
            let mut wr: RECT = zeroed();
            GetWindowRect(hw, &mut wr);
            let (px, py) = ((lp & 0xffff) as i16 as i32, ((lp >> 16) & 0xffff) as i16 as i32);
            let grip = 8;
            let (l, r, t, b) = (px < wr.left + grip, px >= wr.right - grip, py < wr.top + grip, py >= wr.bottom - grip);
            match (l, r, t, b) {
                (true, _, true, _) => HTTOPLEFT as LRESULT,
                (_, true, true, _) => HTTOPRIGHT as LRESULT,
                (true, _, _, true) => HTBOTTOMLEFT as LRESULT,
                (_, true, _, true) => HTBOTTOMRIGHT as LRESULT,
                (true, _, _, _) => HTLEFT as LRESULT,
                (_, true, _, _) => HTRIGHT as LRESULT,
                (_, _, true, _) => HTTOP as LRESULT,
                (_, _, _, true) => HTBOTTOM as LRESULT,
                _ => HTCAPTION as LRESULT,
            }
        }
        WM_SIZING => {
            let ptr = GetWindowLongPtrW(hw, GWLP_USERDATA) as *const PinState;
            if !ptr.is_null() && lp != 0 {
                let st = &*ptr;
                let r = &mut *(lp as *mut RECT);
                let out = ui::pin_aspect_rect(wp as u32, Rect { left: r.left, top: r.top, right: r.right, bottom: r.bottom }, st.src_w, st.src_h);
                r.left = out.left;
                r.top = out.top;
                r.right = out.right;
                r.bottom = out.bottom;
            }
            1
        }
        WM_MOUSEWHEEL => {
            let dir = ((wp >> 16) as i16).signum() as i32;
            if wp & 8 != 0 { opacity(hw, dir); } else { zoom(hw, if dir > 0 { 3 } else { 4 }); }
            0
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = zeroed();
            let dc = BeginPaint(hw, &mut ps);
            let mut rc: RECT = zeroed();
            GetClientRect(hw, &mut rc);
            let br = CreateSolidBrush(pal().accent);
            FillRect(dc, &rc, br);
            DeleteObject(br);
            let ptr = GetWindowLongPtrW(hw, GWLP_USERDATA) as *const PinState;
            if !ptr.is_null() {
                let st = &*ptr;
                let mem = CreateCompatibleDC(dc);
                let old = SelectObject(mem, st.bmp);
                SetStretchBltMode(dc, HALFTONE);
                SetBrushOrgEx(dc, 0, 0, null_mut());
                StretchBlt(dc, 2, 2, (rc.right - 4).max(1), (rc.bottom - 4).max(1), mem, 0, 0, st.src_w, st.src_h, SRCCOPY);
                SelectObject(mem, old);
                DeleteDC(mem);
            }
            EndPaint(hw, &ps);
            0
        }
        WM_NCRBUTTONDOWN => 0,
        WM_NCRBUTTONUP | WM_RBUTTONUP => { menu(hw); 0 }
        WM_NCLBUTTONDBLCLK | WM_LBUTTONDBLCLK => {
            DestroyWindow(hw);
            0
        }
        WM_KEYDOWN if wp == VK_ESCAPE as usize => {
            DestroyWindow(hw);
            0
        }
        WM_NCDESTROY => {
            WINDOWS.lock().unwrap().retain(|&p| p != hw as usize);
            let ptr = SetWindowLongPtrW(hw, GWLP_USERDATA, 0) as *mut PinState;
            if !ptr.is_null() {
                let st = Box::from_raw(ptr);
                if !st.bmp.is_null() {
                    DeleteObject(st.bmp);
                }
            }
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hw, msg, wp, lp),
    }
}
