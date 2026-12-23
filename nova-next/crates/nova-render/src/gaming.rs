//! The Gaming strip: top-centre, click-through, display only (Settings › Gaming).
//! Same layered-window + Direct2D approach as the taskbar strip (taskbar.rs); this
//! file only draws what nova-app/src/gaming.rs decided. The background alpha is the
//! Background transparency setting; the text is always full strength.
use std::cell::RefCell;

use windows_numerics::Vector2;

use windows::{
    core::w,
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM},
        Graphics::{
            Direct2D::{Common::*, *},
            DirectWrite::*,
            Gdi::*,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::*,
    },
};

/// One labelled value on the strip, e.g. ("CPU", "42%") or ("FPS", "–").
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub label: String,
    pub value: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    /// background opacity 0..1 (1 - transparency/100); text never fades with it
    pub bg_alpha: f32,
    pub dpi: u32,
    /// monitor rect, physical pixels: the strip centres on its top edge
    pub mon: (i32, i32, i32, i32),
}

struct Strip {
    hwnd: HWND,
    d2d: ID2D1Factory,
    dw: IDWriteFactory,
    items: Vec<Item>,
    look: Look,
}

thread_local! {
    static STRIP: RefCell<Option<Strip>> = const { RefCell::new(None) };
}

fn rgba(r: f32, g: f32, b: f32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r, g, b, a }
}

unsafe extern "system" fn wndproc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        _ => DefWindowProcW(h, m, w, l),
    }
}

fn create() -> Option<Strip> {
    unsafe {
        let inst = GetModuleHandleW(None).ok()?;
        let class = w!("AstroGamingStrip");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: inst.into(),
            lpszClassName: class,
            ..Default::default()
        };
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
            class,
            w!("Astro Island"),
            WS_POPUP,
            0,
            0,
            10,
            10,
            None,
            None,
            Some(inst.into()),
            None,
        )
        .ok()?;
        let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).ok()?;
        let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
        Some(Strip {
            hwnd,
            d2d,
            dw,
            items: Vec::new(),
            look: Look {
                bg_alpha: 0.95,
                dpi: 96,
                mon: (0, 0, 0, 0),
            },
        })
    }
}

struct Text {
    layout: IDWriteTextLayout,
    w: f32,
    h: f32,
}

fn text(dw: &IDWriteFactory, s: &str, size: f32, bold: bool) -> Option<Text> {
    unsafe {
        let weight = if bold {
            DWRITE_FONT_WEIGHT_SEMI_BOLD
        } else {
            DWRITE_FONT_WEIGHT_NORMAL
        };
        let f = dw
            .CreateTextFormat(
                w!("Segoe UI"),
                None,
                weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!(""),
            )
            .ok()?;
        let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
        let wide: Vec<u16> = s.encode_utf16().collect();
        let layout = dw.CreateTextLayout(&wide, &f, 400.0, 100.0).ok()?;
        let mut m = DWRITE_TEXT_METRICS::default();
        layout.GetMetrics(&mut m).ok()?;
        Some(Text {
            layout,
            w: m.widthIncludingTrailingWhitespace.ceil() + 1.0,
            h: m.height,
        })
    }
}

/// Shows (or updates) the strip, centred on the monitor's top edge.
pub fn show(items: &[Item], look: &Look) {
    STRIP.with(|s| {
        let Ok(mut s) = s.try_borrow_mut() else {
            return;
        };
        if s.is_none() {
            *s = create();
        }
        let Some(st) = s.as_mut() else { return };
        let same =
            st.items == items && st.look == *look && unsafe { IsWindowVisible(st.hwnd).as_bool() };
        st.items = items.to_vec();
        st.look = look.clone();
        if !same {
            draw(st);
        }
        unsafe {
            let _ = SetWindowPos(
                st.hwnd,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    });
}

pub fn hide() {
    STRIP.with(|s| {
        if let Ok(s) = s.try_borrow() {
            if let Some(st) = s.as_ref() {
                unsafe {
                    let _ = ShowWindow(st.hwnd, SW_HIDE);
                }
            }
        }
    });
}

pub fn close() {
    STRIP.with(|s| {
        if let Ok(mut s) = s.try_borrow_mut() {
            if let Some(st) = s.take() {
                unsafe {
                    let _ = DestroyWindow(st.hwnd);
                }
            }
        }
    });
}

fn draw(st: &mut Strip) {
    let k = st.look.dpi as f32 / 96.0;
    const PAD: f32 = 14.0;
    const GAP: f32 = 14.0;
    const H: f32 = 30.0;
    let dw = st.dw.clone();
    // (label, value) text pairs; values keep a two-digit width so the strip
    // doesn't grow and shrink as numbers change
    let mut pieces: Vec<(Text, Text)> = Vec::new();
    for it in &st.items {
        let Some(label) = text(&dw, &it.label, 11.0, false) else {
            continue;
        };
        let Some(mut value) = text(&dw, &it.value, 12.5, true) else {
            continue;
        };
        let two = if it.value.ends_with('%') {
            Some("88%")
        } else if it.value.ends_with('°') {
            Some("88°")
        } else {
            None
        };
        if let Some(two) = two.and_then(|t| text(&dw, t, 12.5, true)) {
            value.w = value.w.max(two.w);
        }
        pieces.push((label, value));
    }
    if pieces.is_empty() {
        return;
    }
    let content_w: f32 =
        pieces.iter().map(|(l, v)| l.w + 6.0 + v.w).sum::<f32>() + GAP * (pieces.len() - 1) as f32;
    let width = PAD * 2.0 + content_w;
    let (pw, ph) = ((width * k).ceil() as i32, (H * k).ceil() as i32);
    let (ml, mt, mr, _mb) = st.look.mon;
    let x = ml + ((mr - ml) - pw) / 2;
    let y = mt + (6.0 * k) as i32;
    let ink = rgba(1.0, 1.0, 1.0, 0.95);
    let soft = rgba(1.0, 1.0, 1.0, 0.6);
    let bg = rgba(0.04, 0.04, 0.06, st.look.bg_alpha.clamp(0.0, 1.0));
    let line = rgba(1.0, 1.0, 1.0, 0.18);
    unsafe {
        let screen = GetDC(None);
        let mem = CreateCompatibleDC(Some(screen));
        let bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: pw,
                biHeight: -ph,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let Ok(bmp) = CreateDIBSection(Some(mem), &bi, DIB_RGB_COLORS, &mut bits, None, 0) else {
            let _ = DeleteDC(mem);
            ReleaseDC(None, screen);
            return;
        };
        let old = SelectObject(mem, bmp.into());
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            ..Default::default()
        };
        if let Ok(rt) = st.d2d.CreateDCRenderTarget(&props) {
            let rc = RECT {
                left: 0,
                top: 0,
                right: pw,
                bottom: ph,
            };
            if rt.BindDC(mem, &rc).is_ok() {
                rt.SetDpi(st.look.dpi as f32, st.look.dpi as f32);
                rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                rt.BeginDraw();
                rt.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));
                let brush = |c: D2D1_COLOR_F| rt.CreateSolidColorBrush(&c, None).ok();
                let card = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: 0.0,
                        top: 0.0,
                        right: width,
                        bottom: H,
                    },
                    radiusX: 10.0,
                    radiusY: 10.0,
                };
                if let Some(b) = brush(bg) {
                    rt.FillRoundedRectangle(&card, &b);
                }
                if let Some(b) = brush(line) {
                    rt.DrawRoundedRectangle(&card, &b, 1.0 / k, None);
                }
                let cy = H / 2.0;
                let mut x = PAD;
                for (i, (label, value)) in pieces.iter().enumerate() {
                    if i > 0 {
                        if let Some(b) = brush(line) {
                            rt.DrawLine(
                                Vector2 {
                                    X: x - GAP / 2.0,
                                    Y: cy - 8.0,
                                },
                                Vector2 {
                                    X: x - GAP / 2.0,
                                    Y: cy + 8.0,
                                },
                                &b,
                                1.0 / k,
                                None,
                            );
                        }
                    }
                    if let Some(b) = brush(soft) {
                        rt.DrawTextLayout(
                            Vector2 {
                                X: x,
                                Y: cy - label.h / 2.0,
                            },
                            &label.layout,
                            &b,
                            D2D1_DRAW_TEXT_OPTIONS_NONE,
                        );
                    }
                    x += label.w + 6.0;
                    if let Some(b) = brush(ink) {
                        rt.DrawTextLayout(
                            Vector2 {
                                X: x,
                                Y: cy - value.h / 2.0,
                            },
                            &value.layout,
                            &b,
                            D2D1_DRAW_TEXT_OPTIONS_NONE,
                        );
                    }
                    x += value.w + GAP;
                }
                let _ = rt.EndDraw(None, None);
            }
        }
        let pt = POINT { x, y };
        let sz = SIZE { cx: pw, cy: ph };
        let src = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let _ = UpdateLayeredWindow(
            st.hwnd,
            Some(screen),
            Some(&pt),
            Some(&sz),
            Some(mem),
            Some(&src),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        );
        SelectObject(mem, old);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        if !IsWindowVisible(st.hwnd).as_bool() {
            let _ = ShowWindow(st.hwnd, SW_SHOWNOACTIVATE);
        }
    }
}
