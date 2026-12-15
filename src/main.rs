#![windows_subsystem = "windows"]

use eframe::egui::{
    self, pos2, vec2, Align2, Color32, ColorImage, FontData, FontDefinitions, FontFamily, FontId, Key,
    Modifiers, Painter, Rect, ScrollArea, Sense, Stroke, TextureHandle, TextureOptions, UiBuilder,
};
use global_hotkey::{
    hotkey::{Code, HotKey, Modifiers as HkMods},
    GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    sync::{mpsc, Arc},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, BOOL, HWND, LPARAM},
    Graphics::{
        Dwm::{DwmGetWindowAttribute, DwmSetWindowAttribute, DWMWA_CLOAKED, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND},
        Gdi::{CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS},
    },
    Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW},
    System::{
        Com::{CoInitializeEx, CoTaskMemFree, COINIT_APARTMENTTHREADED},
        Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION},
    },
    UI::{
        Controls::{ImageList_GetIcon, HIMAGELIST, ILD_TRANSPARENT},
        Shell::{SHGetFileInfoW, SHParseDisplayName, ShellExecuteW, SHFILEINFOW, SHGFI_LARGEICON, SHGFI_PIDL, SHGFI_SYSICONINDEX},
        WindowsAndMessaging::{
            DestroyIcon, EnumWindows, GetIconInfo, GetWindow, GetWindowTextLengthW, GetWindowThreadProcessId, IsIconic,
            IsWindowVisible, MessageBoxW, SetForegroundWindow, ShowWindow, GW_OWNER, ICONINFO, MB_ICONERROR, SW_HIDE,
            SW_RESTORE, SW_SHOW, SW_SHOWNORMAL,
        },
    },
};

fn wide(s: &std::ffi::OsStr) -> Vec<u16> { s.encode_wide().chain([0]).collect() }

/// Open a file, shortcut or URL the way Explorer would, without spawning explorer.exe.
fn shell_open(target: &std::ffi::OsStr) {
    let (verb, t) = (wide("open".as_ref()), wide(target));
    unsafe { ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), t.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL) };
}

fn norm(s: &str) -> String { s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect() }

/// The exe's "File description" version field, e.g. "Visual Studio Code" for Code.exe.
fn file_description(exe: &Path) -> Option<String> {
    unsafe {
        let w = wide(exe.as_os_str());
        let size = GetFileVersionInfoSizeW(w.as_ptr(), std::ptr::null_mut());
        if size == 0 { return None }
        let mut data = vec![0u8; size as usize];
        if GetFileVersionInfoW(w.as_ptr(), 0, size, data.as_mut_ptr() as _) == 0 { return None }
        let (mut p, mut len) = (std::ptr::null_mut(), 0u32);
        if VerQueryValueW(data.as_ptr() as _, wide(r"\VarFileInfo\Translation".as_ref()).as_ptr(), &mut p, &mut len) == 0 || len < 4 { return None }
        let (lang, cp) = (*(p as *const u16), *(p as *const u16).add(1));
        let key = wide(format!(r"\StringFileInfo\{lang:04x}{cp:04x}\FileDescription").as_ref());
        if VerQueryValueW(data.as_ptr() as _, key.as_ptr(), &mut p, &mut len) == 0 || len == 0 { return None }
        Some(String::from_utf16_lossy(std::slice::from_raw_parts(p as *const u16, len as usize)).trim_end_matches('\0').to_string())
    }
}

/// Does a running exe belong to the launcher entry `name`? Strict: exe name or description equals it.
/// Loose: a word of the name is the exe name ("Google Chrome" -> chrome.exe).
fn app_matches(name: &str, exe: &Path, loose: bool) -> bool {
    let (n, stem) = (norm(name), norm(&exe.file_stem().unwrap_or_default().to_string_lossy()));
    if loose {
        stem.len() >= 4 && name.split_whitespace().any(|w| norm(w) == stem)
    } else {
        stem == n || file_description(exe).is_some_and(|d| norm(&d) == n)
    }
}

fn process_exe(pid: u32) -> Option<PathBuf> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() { return None }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len);
        CloseHandle(h);
        (ok != 0).then(|| PathBuf::from(String::from_utf16_lossy(&buf[..len as usize])))
    }
}

/// Bring an already-open window of `name` to the front. Returns false when none is open.
/// shortcut: apps minimized to the tray have no visible window, so those still get relaunched.
fn focus_running(name: &str) -> bool {
    // Visible, unowned, titled, uncloaked top-level windows of other processes, with their exe.
    struct Found(Vec<(HWND, PathBuf)>);
    unsafe extern "system" fn collect(hwnd: HWND, lp: LPARAM) -> BOOL {
        let out = &mut *(lp as *mut Found);
        let mut cloaked = 0u32;
        DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED as u32, &mut cloaked as *mut _ as _, 4);
        if IsWindowVisible(hwnd) == 0 || !GetWindow(hwnd, GW_OWNER).is_null() || GetWindowTextLengthW(hwnd) == 0 || cloaked != 0 {
            return 1;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid != std::process::id() {
            if let Some(exe) = process_exe(pid) { out.0.push((hwnd, exe)) }
        }
        1
    }
    let mut found = Found(Vec::new());
    unsafe { EnumWindows(Some(collect), &mut found as *mut _ as LPARAM) };
    // Strict matches win over loose ones, so "Discord Canary" never grabs plain Discord's window.
    let hit = [false, true].iter().find_map(|&loose| found.0.iter().find(|(_, exe)| app_matches(name, exe, loose)));
    let Some(&(hwnd, _)) = hit else { return false };
    unsafe {
        if IsIconic(hwnd) != 0 { ShowWindow(hwnd, SW_RESTORE); }
        SetForegroundWindow(hwnd);
    }
    true
}

// Change this one line to use a different global shortcut.
const HOTKEY: (HkMods, Code) = (HkMods::ALT, Code::Space);
const ROW_H: f32 = 46.0;
const MAX_RECENT: usize = 6;

fn white(a: u8) -> Color32 { Color32::from_rgba_unmultiplied(255, 255, 255, a) }

struct Entry { name: String, path: PathBuf, sub: String }

#[derive(Clone)]
enum Row { Header(String), App(usize), Web }

struct App {
    apps: Vec<Entry>,
    icons: Vec<Option<TextureHandle>>,
    icon_rx: mpsc::Receiver<(usize, [usize; 2], Vec<u8>)>,
    favorites: Vec<String>,
    recent: Vec<String>,
    rows: Vec<Row>,
    query: String,
    selected: usize,
    follow: bool, // scroll the selection into view on the next frame
    scroll_off: f32,
    view_h: f32,
    hwnd: isize,
    was_focused: bool,
    _hotkeys: GlobalHotKeyManager,
}

/// Case-insensitive subsequence match; higher is better. Rewards word starts and runs.
fn score(query: &str, name: &str) -> Option<i32> {
    let s: Vec<char> = name.to_lowercase().chars().collect();
    let (mut total, mut from, mut prev) = (0, 0, usize::MAX);
    for qc in query.to_lowercase().chars().filter(|c| !c.is_whitespace()) {
        let i = (from..s.len()).find(|&i| s[i] == qc)?;
        total += 10;
        if i > 0 && prev == i - 1 { total += 15 }
        if i == 0 || !s[i - 1].is_alphanumeric() { total += 20 }
        prev = i;
        from = i + 1;
    }
    // Typed text appearing verbatim beats scattered word-start hits ("disco" -> Discord).
    let (q, n) = (query.trim().to_lowercase(), name.to_lowercase());
    if !q.is_empty() && n.starts_with(&q) { total += 1000 } else if !q.is_empty() && n.contains(&q) { total += 500 }
    Some(total * 4 - s.len() as i32)
}

fn url_encode(s: &str) -> String {
    s.bytes().map(|b| match b {
        b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
        b' ' => "+".into(),
        _ => format!("%{b:02X}"),
    }).collect()
}

fn collect_links(dir: &Path, out: &mut Vec<Entry>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            collect_links(&p, out);
        } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")) {
            let name = p.file_stem().unwrap().to_string_lossy().into_owned();
            // Subtitle: the Start Menu folder it lives in, unless it sits at the top level.
            let folder = p.parent().and_then(|d| d.file_name()).map(|f| f.to_string_lossy().into_owned());
            let sub = match folder.as_deref() { Some("Programs") | None => String::new(), Some(f) => f.into() };
            if !name.to_lowercase().contains("uninstall") {
                out.push(Entry { name, path: p, sub });
            }
        }
    }
}

/// Store (packaged) apps such as Teams have no Start Menu shortcut; the shell's AppsFolder lists them.
/// Their path is "shell:AppsFolder\<AppUserModelID>", which ShellExecute opens.
fn collect_packaged(out: &mut Vec<Entry>) {
    use windows::{core::w, Win32::System::Com::*, Win32::UI::Shell::*};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let Ok(folder) = SHCreateItemFromParsingName::<_, _, IShellItem>(w!("shell:AppsFolder"), None::<&IBindCtx>) else { return };
        let Ok(items) = folder.BindToHandler::<_, IEnumShellItems>(None::<&IBindCtx>, &BHID_EnumItems) else { return };
        let text = |item: &IShellItem, kind| item.GetDisplayName(kind).ok().map(|p| {
            let s = p.to_string().unwrap_or_default();
            CoTaskMemFree(Some(p.0 as _));
            s
        });
        let mut slot = [None];
        while items.Next(&mut slot, None).is_ok() {
            let Some(item) = slot[0].take() else { break };
            let (Some(name), Some(id)) = (text(&item, SIGDN_NORMALDISPLAY), text(&item, SIGDN_PARENTRELATIVEPARSING)) else { continue };
            // Desktop apps show up here too, but those already come from their shortcuts; "!" marks a packaged app.
            if id.contains('!') {
                out.push(Entry { name, path: PathBuf::from(format!(r"shell:AppsFolder\{id}")), sub: String::new() });
            }
        }
    }
}

fn load_apps() -> Vec<Entry> {
    let mut apps = Vec::new();
    for var in ["ProgramData", "AppData"] {
        if let Ok(root) = std::env::var(var) {
            collect_links(&Path::new(&root).join(r"Microsoft\Windows\Start Menu\Programs"), &mut apps);
        }
    }
    collect_packaged(&mut apps); // after the shortcuts, so a same-named shortcut wins the dedup below
    apps.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    apps.dedup_by(|a, b| a.name.eq_ignore_ascii_case(&b.name));
    apps
}

/// Favorites and recents live as one name per line in %APPDATA%\Rustbeam.
fn data_dir() -> PathBuf { Path::new(&std::env::var("APPDATA").unwrap_or_default()).join("Rustbeam") }
fn data_file(name: &str) -> PathBuf { data_dir().join(name) }

fn load_list(name: &str) -> Vec<String> {
    std::fs::read_to_string(data_file(name)).unwrap_or_default().lines().filter(|l| !l.is_empty()).map(String::from).collect()
}
fn save_list(name: &str, list: &[String]) {
    let f = data_file(name);
    let _ = std::fs::create_dir_all(f.parent().unwrap());
    let _ = std::fs::write(f, list.join("\n"));
}

/// The shell's 32px icon for a file (for a .lnk: its target's icon), as RGBA.
fn icon_rgba(path: &Path) -> Option<([usize; 2], Vec<u8>)> {
    unsafe {
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        let mut info: SHFILEINFOW = std::mem::zeroed();
        // Going through the system image list gives the plain icon, without the shortcut-arrow overlay.
        let flags = SHGFI_SYSICONINDEX | SHGFI_LARGEICON;
        let il = if path.as_os_str().to_string_lossy().starts_with("shell:") {
            // Packaged apps have no file, so ask by their shell item ID list instead.
            let mut pidl = std::ptr::null_mut();
            if SHParseDisplayName(wide.as_ptr(), std::ptr::null_mut(), &mut pidl, 0, std::ptr::null_mut()) != 0 { return None }
            let il = SHGetFileInfoW(pidl as _, 0, &mut info, size_of::<SHFILEINFOW>() as u32, flags | SHGFI_PIDL);
            CoTaskMemFree(pidl as _);
            il
        } else {
            SHGetFileInfoW(wide.as_ptr(), 0, &mut info, size_of::<SHFILEINFOW>() as u32, flags)
        };
        if il == 0 { return None }
        info.hIcon = ImageList_GetIcon(il as HIMAGELIST, info.iIcon, ILD_TRANSPARENT);
        if info.hIcon.is_null() { return None }
        let mut ii: ICONINFO = std::mem::zeroed();
        let mut out = None;
        if GetIconInfo(info.hIcon, &mut ii) != 0 {
            if !ii.hbmColor.is_null() {
                let mut bm: BITMAP = std::mem::zeroed();
                GetObjectW(ii.hbmColor, size_of::<BITMAP>() as i32, &mut bm as *mut _ as _);
                let (w, h) = (bm.bmWidth, bm.bmHeight);
                let mut bi: BITMAPINFO = std::mem::zeroed();
                bi.bmiHeader = BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1,
                    biBitCount: 32, biCompression: BI_RGB, ..std::mem::zeroed()
                };
                let mut buf = vec![0u8; (w * h * 4) as usize];
                let dc = CreateCompatibleDC(std::ptr::null_mut());
                let lines = GetDIBits(dc, ii.hbmColor, 0, h as u32, buf.as_mut_ptr() as _, &mut bi, DIB_RGB_COLORS);
                DeleteDC(dc);
                if lines == h {
                    // shortcut: old icons without an alpha channel show as opaque squares; use the mask if that bothers.
                    if buf.chunks(4).all(|p| p[3] == 0) { buf.chunks_mut(4).for_each(|p| p[3] = 255) }
                    buf.chunks_mut(4).for_each(|p| p.swap(0, 2)); // BGRA -> RGBA
                    out = Some(([w as usize, h as usize], buf));
                }
                DeleteObject(ii.hbmColor);
            }
            DeleteObject(ii.hbmMask);
        }
        DestroyIcon(info.hIcon);
        out
    }
}

/// Segoe UI for the clean look, Segoe UI Symbol for arrow glyphs; egui defaults stay as fallback.
fn setup_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let mut loaded = Vec::new();
    for (name, file) in [("ui", "segoeui.ttf"), ("semibold", "seguisb.ttf"), ("symbol", "seguisym.ttf")] {
        if let Ok(bytes) = std::fs::read(format!(r"C:\Windows\Fonts\{file}")) {
            fonts.font_data.insert(name.into(), Arc::new(FontData::from_owned(bytes)));
            loaded.push(name.to_string());
        }
    }
    let has = |n: &str| loaded.iter().any(|l| l == n);
    let prop = fonts.families.get_mut(&FontFamily::Proportional).unwrap();
    let mut front: Vec<String> = ["ui", "symbol"].into_iter().filter(|n| has(n)).map(String::from).collect();
    front.extend(prop.drain(..));
    *prop = front.clone();
    let mut bold: Vec<String> = if has("semibold") { vec!["semibold".into()] } else { vec![] };
    bold.extend(front);
    fonts.families.insert(FontFamily::Name("semibold".into()), bold);
    ctx.set_fonts(fonts);
}

fn semibold(size: f32) -> FontId { FontId::new(size, FontFamily::Name("semibold".into())) }

/// A small key cap like `↵` or `Ctrl`; returns its right edge.
fn badge(p: &Painter, x: f32, cy: f32, t: &str) -> f32 {
    let g = p.layout_no_wrap(t.into(), FontId::proportional(11.5), Color32::from_gray(175));
    let r = Rect::from_min_size(pos2(x, cy - 10.0), vec2(g.size().x + 10.0, 20.0).max(vec2(20.0, 20.0)));
    p.rect_filled(r, 5, white(14));
    p.galley(r.center() - g.size() / 2.0, g, Color32::from_gray(175));
    r.right()
}

fn label(p: &Painter, x: f32, cy: f32, t: &str, c: Color32) -> f32 {
    p.text(pos2(x, cy), Align2::LEFT_CENTER, t, semibold(12.5), c).right()
}

fn magnifier(p: &Painter, c: egui::Pos2, color: Color32) {
    let s = Stroke::new(1.6_f32, color);
    p.circle_stroke(c - vec2(1.5, 1.5), 5.5, s);
    p.line_segment([c + vec2(2.5, 2.5), c + vec2(6.5, 6.5)], s);
}

impl App {
    fn new(cc: &eframe::CreationContext) -> Self {
        let RawWindowHandle::Win32(h) = cc.window_handle().unwrap().as_raw() else { unreachable!() };
        let hwnd = h.hwnd.get();
        unsafe {
            // Win11 ignores the acrylic tint and picks light/dark from this flag.
            let dark: i32 = 1;
            DwmSetWindowAttribute(hwnd as _, DWMWA_USE_IMMERSIVE_DARK_MODE as u32, &dark as *const _ as _, 4);
            let pref = DWMWCP_ROUND;
            DwmSetWindowAttribute(hwnd as _, DWMWA_WINDOW_CORNER_PREFERENCE as u32, &pref as *const _ as _, 4);
        }
        // Frosted glass: Windows acrylic blur behind a translucent tint.
        let _ = window_vibrancy::apply_acrylic(cc, Some((16, 16, 24, 110)));

        let mut visuals = egui::Visuals::dark();
        visuals.override_text_color = Some(Color32::from_rgb(235, 235, 240));
        visuals.selection.bg_fill = white(50);
        cc.egui_ctx.set_visuals(visuals);
        setup_fonts(&cc.egui_ctx);

        // The manager must live on the UI thread (it owns a message-only window pumped by winit).
        let hotkeys = GlobalHotKeyManager::new().expect("hotkey manager");
        if hotkeys.register(HotKey::new(Some(HOTKEY.0), HOTKEY.1)).is_err() {
            // No console in a windows-subsystem app, so a panic would vanish silently.
            let w = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
            let msg = w("The shortcut is already used by another app (often PowerToys Run, Alt+Space).\n\
                         Turn it off there, or change HOTKEY in src/main.rs.");
            unsafe { MessageBoxW(std::ptr::null_mut(), msg.as_ptr(), w("Rustbeam").as_ptr(), MB_ICONERROR) };
            std::process::exit(1);
        }

        // update() never runs while the window is hidden, so a thread shows it via Win32.
        let ctx = cc.egui_ctx.clone();
        std::thread::spawn(move || {
            for ev in GlobalHotKeyEvent::receiver().iter() {
                if ev.state != HotKeyState::Pressed { continue }
                unsafe {
                    if IsWindowVisible(hwnd as _) != 0 {
                        ShowWindow(hwnd as _, SW_HIDE);
                    } else {
                        ShowWindow(hwnd as _, SW_SHOW);
                        SetForegroundWindow(hwnd as _);
                    }
                }
                ctx.request_repaint();
            }
        });

        let apps = load_apps();
        // Icons load off the UI thread so the window appears instantly; rows show a placeholder until then.
        let (tx, icon_rx) = mpsc::channel();
        // Keep favorites and recents from before the rename (the app used to be called GlassLauncher).
        if !data_dir().exists() { let _ = std::fs::rename(data_dir().with_file_name("GlassLauncher"), data_dir()); }
        let (favorites, recent) = (load_list("favorites.txt"), load_list("recent.txt"));
        // Favorites and recents first: they are what the empty launcher shows on top.
        let mut order: Vec<usize> = (0..apps.len()).collect();
        order.sort_by_key(|&i| !(favorites.contains(&apps[i].name) || recent.contains(&apps[i].name)));
        let jobs: Vec<(usize, PathBuf)> = order.into_iter().map(|i| (i, apps[i].path.clone())).collect();
        let ctx = cc.egui_ctx.clone();
        std::thread::spawn(move || {
            unsafe { CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as _) };
            for (n, (i, p)) in jobs.iter().enumerate() {
                if let Some((size, rgba)) = icon_rgba(p) {
                    if tx.send((*i, size, rgba)).is_err() { return }
                }
                if n % 16 == 0 { ctx.request_repaint() }
            }
            ctx.request_repaint();
        });

        let mut app = Self {
            icons: vec![None; apps.len()], apps, icon_rx, favorites, recent,
            rows: Vec::new(), query: String::new(), selected: 0, follow: false, scroll_off: 0.0, view_h: 0.0,
            hwnd, was_focused: false, _hotkeys: hotkeys,
        };
        app.rebuild();
        app
    }

    fn find(&self, name: &str) -> Option<usize> { self.apps.iter().position(|a| a.name == name) }

    fn rebuild(&mut self) {
        let mut rows = Vec::new();
        let q = self.query.trim();
        if q.is_empty() {
            let favs: Vec<usize> = self.favorites.iter().filter_map(|n| self.find(n)).collect();
            if !favs.is_empty() {
                rows.push(Row::Header("Favorites".into()));
                rows.extend(favs.iter().map(|&i| Row::App(i)));
            }
            let recent: Vec<usize> = self.recent.iter().filter_map(|n| self.find(n)).filter(|i| !favs.contains(i)).collect();
            if !recent.is_empty() {
                rows.push(Row::Header("Recent".into()));
                rows.extend(recent.into_iter().map(Row::App));
            }
            rows.push(Row::Header("Applications".into()));
            rows.extend((0..self.apps.len()).map(Row::App));
        } else {
            let mut hits: Vec<(i32, usize)> = self.apps.iter().enumerate()
                .filter_map(|(i, e)| score(q, &e.name).map(|s| {
                    let boost = if self.favorites.contains(&e.name) { 60 } else if self.recent.contains(&e.name) { 30 } else { 0 };
                    (s + boost, i)
                }))
                .collect();
            hits.sort_by(|a, b| b.0.cmp(&a.0));
            if !hits.is_empty() {
                rows.push(Row::Header("Results".into()));
                rows.extend(hits.into_iter().map(|(_, i)| Row::App(i)));
            }
            rows.push(Row::Header(format!("Use \u{201c}{q}\u{201d} with...")));
            rows.push(Row::Web);
        }
        self.rows = rows;
        self.selected = self.rows.iter().position(|r| !matches!(r, Row::Header(_))).unwrap_or(0);
        self.follow = true;
    }

    /// Move the selection by `dir`, skipping section headers and wrapping around.
    fn step(&mut self, dir: isize) {
        let n = self.rows.len() as isize;
        let mut i = self.selected as isize;
        for _ in 0..n {
            i = (i + dir).rem_euclid(n);
            if !matches!(self.rows[i as usize], Row::Header(_)) { break }
        }
        self.selected = i as usize;
        self.follow = true;
    }

    fn toggle_favorite(&mut self) {
        let Some(Row::App(i)) = self.rows.get(self.selected).cloned() else { return };
        let name = self.apps[i].name.clone();
        match self.favorites.iter().position(|f| *f == name) {
            Some(pos) => { self.favorites.remove(pos); }
            None => self.favorites.push(name),
        }
        save_list("favorites.txt", &self.favorites);
        let keep = self.selected;
        self.rebuild();
        // Keep the cursor on the same app when the list reshuffles.
        self.selected = self.rows.iter().position(|r| matches!(r, Row::App(j) if *j == i)).unwrap_or(keep.min(self.rows.len() - 1));
    }

    fn hide(&mut self) {
        unsafe { ShowWindow(self.hwnd as _, SW_HIDE) };
        self.query.clear();
        self.rebuild();
        self.was_focused = false;
    }

    fn activate(&mut self, row: usize) {
        match self.rows.get(row).cloned() {
            Some(Row::App(i)) => {
                let name = self.apps[i].name.clone();
                self.recent.retain(|r| *r != name);
                self.recent.insert(0, name);
                self.recent.truncate(MAX_RECENT);
                save_list("recent.txt", &self.recent);
                if !focus_running(&self.apps[i].name) {
                    shell_open(self.apps[i].path.as_os_str());
                }
            }
            Some(Row::Web) => {
                let url = format!("https://www.google.com/search?q={}", url_encode(self.query.trim()));
                shell_open(std::ffi::OsStr::new(&url));
            }
            _ => return,
        }
        self.hide();
    }
}

impl eframe::App for App {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.0; 4] // let the acrylic show through
    }

    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        while let Ok((i, size, rgba)) = self.icon_rx.try_recv() {
            let img = ColorImage::from_rgba_unmultiplied(size, &rgba);
            self.icons[i] = Some(ctx.load_texture(format!("icon{i}"), img, TextureOptions::LINEAR));
        }

        let focused = ctx.input(|i| i.viewport().focused);
        if focused == Some(true) { self.was_focused = true }
        let (esc, down, up, enter, fav) = ctx.input_mut(|i| (
            i.consume_key(Modifiers::NONE, Key::Escape),
            i.consume_key(Modifiers::NONE, Key::ArrowDown),
            i.consume_key(Modifiers::NONE, Key::ArrowUp),
            i.consume_key(Modifiers::NONE, Key::Enter),
            i.consume_key(Modifiers::CTRL, Key::F),
        ));
        if esc || (self.was_focused && focused == Some(false)) {
            return self.hide();
        }
        if down { self.step(1) }
        if up { self.step(-1) }
        if fav { self.toggle_favorite() }
        if enter { return self.activate(self.selected) }

        let glass = egui::Frame::new()
            .fill(Color32::from_rgba_unmultiplied(28, 28, 30, 215))
            .stroke(Stroke::new(1.0_f32, white(28)));
        let mut clicked = None;
        egui::CentralPanel::default().frame(glass).show(ctx, |ui| {
            let full = ui.max_rect();
            let header = Rect::from_min_size(full.min, vec2(full.width(), 64.0));
            let footer = Rect::from_min_max(pos2(full.left(), full.bottom() - 42.0), full.max);
            let list = Rect::from_min_max(pos2(full.left() + 8.0, header.bottom() + 4.0), pos2(full.right() - 8.0, footer.top()));
            let p = ui.painter().clone();
            let line = Stroke::new(1.0_f32, white(16));

            // Search icon, then the search field: big, plain, no chrome.
            let cy = header.center().y;
            let (c, icon) = (pos2(header.left() + 30.0, cy - 1.5), Stroke::new(2.0_f32, Color32::from_gray(150)));
            p.circle_stroke(c, 7.5, icon);
            p.line_segment([c + vec2(5.6, 5.6), c + vec2(10.5, 10.5)], icon);
            let edit = ui.put(
                Rect::from_min_max(pos2(header.left() + 56.0, cy - 15.0), pos2(header.right() - 20.0, cy + 15.0)),
                egui::TextEdit::singleline(&mut self.query)
                    .hint_text("Search for apps and commands...")
                    .font(FontId::proportional(21.0))
                    .text_color(Color32::WHITE)
                    .frame(false)
                    .vertical_align(egui::Align::Center),
            );
            edit.request_focus();
            if edit.changed() { self.rebuild() }
            p.hline(full.x_range(), header.bottom(), line);

            // Action bar: current item on the left, its actions on the right.
            p.rect_filled(footer, 0, Color32::from_rgba_unmultiplied(0, 0, 0, 30));
            p.hline(full.x_range(), footer.top(), line);
            let cy = footer.center().y;
            let sel = self.rows.get(self.selected).cloned();
            let (title, primary) = match &sel {
                Some(Row::App(i)) => (self.apps[*i].name.as_str(), "Open Application"),
                Some(Row::Web) => ("Google", "Search Google"),
                _ => ("", ""),
            };
            if let Some(Row::App(i)) = &sel {
                if let Some(t) = &self.icons[*i] {
                    p.image(t.id(), Rect::from_center_size(pos2(footer.left() + 24.0, cy), vec2(16.0, 16.0)),
                        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                }
            } else if matches!(sel, Some(Row::Web)) {
                magnifier(&p, pos2(footer.left() + 24.0, cy), Color32::from_gray(150));
            }
            label(&p, footer.left() + 40.0, cy, title, Color32::from_gray(140));
            let is_fav = matches!(&sel, Some(Row::App(i)) if self.favorites.contains(&self.apps[*i].name));
            let fav_text = if is_fav { "Remove from Favorites" } else { "Add to Favorites" };
            let actions = |p: &Painter, x: f32| {
                let mut x = label(p, x, cy, primary, Color32::from_gray(225));
                x = badge(p, x + 8.0, cy, "↵");
                if matches!(sel, Some(Row::App(_))) {
                    p.vline(x + 12.0, (cy - 9.0)..=(cy + 9.0), line);
                    x = label(p, x + 24.0, cy, fav_text, Color32::from_gray(150));
                    x = badge(p, x + 8.0, cy, "Ctrl");
                    x = badge(p, x + 4.0, cy, "F");
                }
                x
            };
            let mut measure = p.clone();
            measure.set_invisible();
            let w = actions(&measure, 0.0);
            actions(&p, footer.right() - 14.0 - w);

            // List: sections + virtualized, scrolling rows.
            ui.allocate_new_ui(UiBuilder::new().max_rect(list), |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let mut sa = ScrollArea::vertical().auto_shrink(false);
                if std::mem::take(&mut self.follow) {
                    let top = self.selected as f32 * ROW_H;
                    let mut off = self.scroll_off;
                    // Show the section header too when the first item of a section is selected.
                    let top_with_header = if self.selected > 0 && matches!(self.rows[self.selected - 1], Row::Header(_)) { top - ROW_H } else { top };
                    if top_with_header < off { off = top_with_header } else if self.view_h > 0.0 && top + ROW_H > off + self.view_h { off = top + ROW_H - self.view_h }
                    sa = sa.vertical_scroll_offset(off.max(0.0));
                }
                let out = sa.show_rows(ui, ROW_H, self.rows.len(), |ui, range| {
                    for row in range {
                        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
                        let p = ui.painter();
                        let (name, sub, tag, icon_i) = match &self.rows[row] {
                            Row::Header(h) => {
                                p.text(pos2(r.left() + 12.0, r.bottom() - 10.0), Align2::LEFT_BOTTOM, h, semibold(13.0), Color32::from_gray(140));
                                continue;
                            }
                            Row::App(i) => {
                                let e = &self.apps[*i];
                                (e.name.clone(), e.sub.as_str(), "Application", Some(*i))
                            }
                            Row::Web => (format!("Search Google for \u{201c}{}\u{201d}", self.query.trim()), "", "Command", None),
                        };
                        if resp.hovered() && ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO) { self.selected = row }
                        if resp.clicked() { clicked = Some(row) }
                        let sel = row == self.selected;
                        if sel { p.rect_filled(r.shrink2(vec2(0.0, 1.0)), 10, Color32::from_rgba_unmultiplied(50, 50, 54, 235)); }

                        // Icon: real app icon once loaded, otherwise a soft placeholder square.
                        let ic = Rect::from_center_size(pos2(r.left() + 24.0, r.center().y), vec2(26.0, 26.0));
                        match icon_i.and_then(|i| self.icons[i].as_ref()) {
                            Some(t) => { p.image(t.id(), ic, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE); }
                            None if icon_i.is_some() => { p.rect_filled(ic.shrink(1.0), 5, white(18)); }
                            None => {
                                p.rect_filled(ic, 5, Color32::from_rgb(66, 133, 244));
                                magnifier(p, ic.center(), Color32::WHITE);
                            }
                        }

                        let right = p.text(r.right_center() - vec2(14.0, 0.0), Align2::RIGHT_CENTER, tag,
                            FontId::proportional(13.0), Color32::from_gray(if sel { 150 } else { 110 }));
                        let mut right_edge = right.left() - 16.0;
                        if matches!(self.rows[row], Row::App(i) if self.favorites.contains(&self.apps[i].name)) {
                            let star = p.text(pos2(right_edge, r.center().y), Align2::RIGHT_CENTER, "★",
                                FontId::proportional(12.0), Color32::from_rgb(255, 200, 70));
                            right_edge = star.left() - 10.0;
                        }
                        // Clip name + subtitle so long ones never run into the tag on the right.
                        let clip = Rect::from_min_max(r.min, pos2(right_edge, r.max.y)).intersect(p.clip_rect());
                        let pc = p.with_clip_rect(clip);
                        let n = pc.text(pos2(r.left() + 52.0, r.center().y), Align2::LEFT_CENTER, &name,
                            semibold(15.5), Color32::from_gray(if sel { 255 } else { 240 }));
                        if !sub.is_empty() {
                            pc.text(pos2(n.right() + 10.0, r.center().y), Align2::LEFT_CENTER, sub,
                                FontId::proportional(13.0), Color32::from_gray(115));
                        }
                    }
                });
                self.scroll_off = out.state.offset.y;
                self.view_h = out.inner_rect.height();
            });
        });
        if let Some(row) = clicked { self.activate(row) }
    }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([750.0, 475.0])
            .with_decorations(false)
            .with_transparent(true)
            .with_resizable(false)
            .with_always_on_top()
            .with_taskbar(false),
        centered: true,
        ..Default::default()
    };
    eframe::run_native("Rustbeam", options, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}

#[cfg(test)]
mod tests {
    use super::{app_matches, score, url_encode};
    use std::path::Path;

    #[test]
    fn running_app_matching() {
        let exe = |s: &str| Path::new(r"C:\nowhere").join(s);
        assert!(app_matches("Discord", &exe("Discord.exe"), false));
        assert!(!app_matches("Discord Canary", &exe("Discord.exe"), false));
        assert!(app_matches("Google Chrome", &exe("chrome.exe"), true));
        assert!(!app_matches("Visual Studio", &exe("Code.exe"), true));
        assert!(!app_matches("Paint", &exe("mspaint.exe"), true));
    }

    #[test]
    fn fuzzy_ranking() {
        assert_eq!(score("xyz", "Firefox"), None);
        assert!(score("vsc", "Visual Studio Code") > score("vsc", "Microsoft Visual Studio"));
        assert!(score("fire", "Firefox") > score("fire", "Windows Defender Firewall"));
        assert_eq!(score("", "anything").is_some(), true);
        assert!(score("disco", "Discord") > score("disco", "DirectX SDK Command Prompt"));
        assert!(score("dis", "Discord") > score("dis", "DirectX SDK Command Prompt"));
    }

    #[test]
    fn web_query_encoding() {
        assert_eq!(url_encode("rust & egui?"), "rust+%26+egui%3F");
    }
}
