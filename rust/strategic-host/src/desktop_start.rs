use std::{env, ffi::c_void, fs::{self, File, OpenOptions}, io,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock, atomic::{AtomicBool, AtomicIsize, Ordering}},
    thread::{self, JoinHandle}, time::Duration};

pub(crate) const TICK_INTERVAL: Duration = Duration::from_millis(250);

pub(crate) fn runtime_directory() -> io::Result<PathBuf> {
    let local = env::var_os("LOCALAPPDATA").ok_or_else(|| io::Error::other("找不到 Windows 用户数据目录。"))?;
    Ok(PathBuf::from(local).join("WWO-Rust-Candidate"))
}

pub(crate) fn configured_data() -> io::Result<Option<PathBuf>> {
    #[derive(serde::Deserialize)]
    struct RuntimeConfig { data_directory: PathBuf, program_directory: Option<PathBuf> }

    let path = runtime_directory()?.join("runtime.json");
    let file = match File::open(&path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(io::Error::other(format!("{} · {error}", path.display()))),
    };
    let config: RuntimeConfig = serde_json::from_reader(file)
        .map_err(|error| io::Error::other(format!("{} · {error}", path.display())))?;
    if !config.data_directory.is_absolute() {
        return Err(io::Error::other(format!("{} · data_directory 需要使用绝对路径。", path.display())));
    }
    if let Some(directory)=config.program_directory {
        if !directory.is_absolute() {
            return Err(io::Error::other(format!("{} · program_directory 需要使用绝对路径。",path.display())));
        }
        if env::args_os().nth(1).is_none() {
            let expected=directory.join("wwo-map-lab.exe").canonicalize().map_err(|error|
                io::Error::other(format!("无法打开正式程序目录 {} · {error}",directory.display())))?;
            if env::current_exe()?.canonicalize()?!=expected {
                return Err(io::Error::other(format!("请从正式程序路径启动 · {}",expected.display())));
            }
        }
    }
    Ok(Some(config.data_directory))
}

static SPLASH_CLOSED: AtomicBool = AtomicBool::new(false);
static SPLASH_HWND: AtomicIsize = AtomicIsize::new(0);
static START_FOREGROUND: OnceLock<isize> = OnceLock::new();

pub(crate) fn foreground_window() -> isize {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetForegroundWindow() -> *mut c_void;
    }
    unsafe { GetForegroundWindow() as isize }
}

fn window_handle(window: &winit::window::Window) -> Option<isize> {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let RawWindowHandle::Win32(handle) = window.window_handle().ok()?.as_raw() else { return None; };
    Some(handle.hwnd.get())
}

pub(crate) fn is_foreground(window: &winit::window::Window) -> bool {
    window_handle(window) == Some(foreground_window())
}

/// The hidden main window is created inactive. Only transfer focus from our
/// original launcher while it remains in front. The splash never activates.
pub(crate) fn show_main_window(window: &winit::window::Window, previous: isize) {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn SetForegroundWindow(hwnd: *mut c_void) -> i32;
        fn SetWindowPos(hwnd: *mut c_void, after: *mut c_void, x: i32, y: i32, w: i32, h: i32, flags: u32) -> i32;
    }
    window.set_visible(true);
    let Some(hwnd) = window_handle(window) else { return; };
    let expected = START_FOREGROUND.get().copied().unwrap_or(previous);
    let foreground = foreground_window();
    if foreground == hwnd { return; }
    if foreground != 0 && foreground == expected {
        unsafe { SetForegroundWindow(hwnd as *mut c_void); }
    } else {
        // SW_SHOWNOACTIVATE alone can still cover the app the user switched to.
        const HWND_BOTTOM: *mut c_void = 1usize as *mut c_void;
        const KEEP_BOUNDS_NO_ACTIVATE: u32 = 0x0001 | 0x0002 | 0x0010;
        unsafe { SetWindowPos(hwnd as *mut c_void, HWND_BOTTOM, 0, 0, 0, 0, KEEP_BOUNDS_NO_ACTIVATE); }
    }
}

pub(crate) fn close_splash_if_open() {
    SPLASH_CLOSED.store(true, Ordering::SeqCst);
    let raw = SPLASH_HWND.swap(0, Ordering::SeqCst);
    if raw != 0 {
        #[link(name = "user32")]
        unsafe extern "system" {
            fn PostMessageW(hwnd: *mut c_void, msg: u32, wp: usize, lp: isize) -> i32;
        }
        unsafe {
            PostMessageW(raw as *mut c_void, 0x0010, 0, 0);
        }
    }
}

pub(crate) fn write_runtime_log(text: &str) {
    let Ok(dir) = runtime_directory() else { return; };
    if fs::create_dir_all(&dir).is_err() { return; }
    let mut end = text.len().min(32 * 1024);
    while !text.is_char_boundary(end) { end -= 1; }
    let _ = fs::write(dir.join("startup.log"), &text[..end]);
}

pub(crate) fn report_fatal(report: &wwo_map_lab::diagnostics::DiagnosticReport) {
    close_splash_if_open();
    use wwo_map_lab::diagnostics::{self, Severity};
    let saved = wwo_map_lab::diagnostics::persist_report(report);
    let errors = report.diagnostics.iter().filter(|d| matches!(d.severity, Severity::Error | Severity::Fatal)).count();
    let mut message = format!("WWO 无法继续运行。阶段：{}\n构建：{}\n诊断共 {} 项，其中错误 {} 项。\n\n{}\n",
        report.stage, diagnostics::build_version(), report.diagnostics.len(), errors, saved);
    let important = report.diagnostics.iter().filter(|d| matches!(d.severity, Severity::Error | Severity::Fatal));
    let others = report.diagnostics.iter().filter(|d| !matches!(d.severity, Severity::Error | Severity::Fatal));
    for diagnostic in important.chain(others).take(3) {
        let text = diagnostic.to_string();
        let summary: String = text.chars().take(240).map(|c| if c.is_control() { ' ' } else { c }).collect();
        message.push_str(&summary);
        if text.chars().nth(240).is_some() { message.push('…'); }
        message.push_str("\n\n");
    }
    if saved.path.is_some() {
        message.push_str("完整诊断列表和原始原因已写入上述报告。可选中此窗口后按 Ctrl+C 复制摘要。");
    } else {
        message.push_str("所有报告保存位置均不可用。请选中此窗口后按 Ctrl+C 复制摘要及保存失败原因。");
    }
    notify_program_update(&format!("error: {message}"));
    if saved.path.is_some() && env::args_os().any(|arg| arg == "--terrain-review" || arg == "--background") {
        use std::io::Write;
        let _ = writeln!(std::io::stderr(), "{report}\n{saved}");
    } else {
        // This also works before a window/device exists. If saving fails completely,
        // even a background GUI process must leave a visible diagnostic.
        show_error(&message);
    }
}

pub(crate) fn notify_program_update(message: &str) {
    static NOTIFIED: AtomicBool = AtomicBool::new(false);
    if !NOTIFIED.swap(true, Ordering::Relaxed) {
        if let Some(path) = env::var_os("WWO_UPDATE_READY_FILE") {
            let _ = fs::write(path, message);
        }
    }
}

pub(crate) fn attach_parent_console() {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn AttachConsole(process: u32) -> i32;
        fn GetStdHandle(kind: u32) -> *mut core::ffi::c_void;
    }
    unsafe {
        let output = GetStdHandle(-11i32 as u32);
        if output.is_null() || output as isize == -1 {
            AttachConsole(u32::MAX);
        }
    }
}

pub(crate) fn require_writable_directory(path: &Path) -> io::Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    // FILE_ADD_FILE | FILE_DELETE_CHILD and FILE_FLAG_BACKUP_SEMANTICS.
    OpenOptions::new().access_mode(0x42).custom_flags(0x0200_0000).open(path)
        .map(drop).map_err(|error| io::Error::other(format!("目录无法写入或替换文件 · {} · {error}", path.display())))
}

static PRE_LOCK: OnceLock<Mutex<Option<(PathBuf, File)>>> = OnceLock::new();

fn pre_lock_slot() -> &'static Mutex<Option<(PathBuf, File)>> {
    PRE_LOCK.get_or_init(|| Mutex::new(None))
}

fn try_open_profile_lock() -> io::Result<(PathBuf, File, bool)> {
    let profile = env::var("WWO_RUST_PROFILE").unwrap_or_else(|_| "Default".into());
    if profile.is_empty() || profile.len() > 40 || !profile.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-')) {
        return Err(io::Error::other("WWO_RUST_PROFILE 无效。"));
    }
    let profile = runtime_directory()?.join("profiles").join(profile);
    fs::create_dir_all(profile.join("WWO_R68_Candidate"))
        .map_err(|e| io::Error::other(format!("无法创建档案目录 {} · {e}", profile.display())))?;
    let path = profile.join("session.lock");
    let lock = OpenOptions::new().create(true).truncate(false).read(true).write(true).open(&path)
        .map_err(|e| io::Error::other(format!("无法打开会话锁 {} · {e}", path.display())))?;
    let locked = lock.try_lock().is_ok();
    Ok((profile, lock, locked))
}

pub(crate) fn focus_existing_or_prelock() -> bool {
    let Ok((profile, lock, locked)) = try_open_profile_lock() else {
        return false;
    };
    if locked {
        if let Ok(mut guard) = pre_lock_slot().lock() {
            *guard = Some((profile, lock));
        }
        return false;
    }
    focus_existing_wwo_window()
}

pub(crate) fn lock_profile() -> io::Result<(PathBuf, File)> {
    if let Ok(mut guard) = pre_lock_slot().lock() {
        if let Some(pair) = guard.take() {
            return Ok(pair);
        }
    }
    let (profile, lock, locked) = try_open_profile_lock()?;
    if !locked {
        if focus_existing_wwo_window() {
            std::process::exit(0);
        }
        return Err(io::Error::other(format!("档案正在使用，或无法锁定 {}", profile.join("session.lock").display())));
    }
    Ok((profile, lock))
}

fn focus_existing_wwo_window() -> bool {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn EnumWindows(func: unsafe extern "system" fn(*mut c_void, isize) -> i32, lparam: isize) -> i32;
        fn GetClassNameW(hwnd: *mut c_void, buf: *mut u16, max: i32) -> i32;
        fn GetWindowTextW(hwnd: *mut c_void, buf: *mut u16, max: i32) -> i32;
        fn IsIconic(hwnd: *mut c_void) -> i32;
        fn IsWindowVisible(hwnd: *mut c_void) -> i32;
        fn ShowWindow(hwnd: *mut c_void, cmd: i32) -> i32;
        fn SetForegroundWindow(hwnd: *mut c_void) -> i32;
    }
    unsafe extern "system" fn find_proc(hwnd: *mut c_void, lparam: isize) -> i32 {
        let mut class_buf = [0u16; 64];
        let clen = unsafe { GetClassNameW(hwnd, class_buf.as_mut_ptr(), class_buf.len() as i32) };
        let class_name = if clen > 0 { String::from_utf16_lossy(&class_buf[..clen as usize]) } else { String::new() };
        let mut title_buf = [0u16; 256];
        let tlen = unsafe { GetWindowTextW(hwnd, title_buf.as_mut_ptr(), title_buf.len() as i32) };
        let title = if tlen > 0 { String::from_utf16_lossy(&title_buf[..tlen as usize]) } else { String::new() };
        if class_name == "WWOStartupSplash" || title.starts_with("WWO |") || title == "WWO 运行诊断" {
            let found = unsafe { &mut *(lparam as *mut isize) };
            // A repeated launch must not show the hidden renderer or activate
            // a splash. Only a visible application window is a focus target.
            if class_name == "WWOStartupSplash" || unsafe { IsWindowVisible(hwnd) } == 0 {
                *found = -1;
                return 1;
            }
            *found = hwnd as isize;
            return 0;
        }
        1
    }
    let mut found: isize = 0;
    unsafe {
        EnumWindows(find_proc, (&mut found as *mut isize) as isize);
        if found == -1 { return true; }
        if found != 0 {
            let hwnd = found as *mut c_void;
            ShowWindow(hwnd, if IsIconic(hwnd) != 0 { 9 } else { 5 });
            SetForegroundWindow(hwnd);
            return true;
        }
    }
    false
}

pub(crate) struct StartupSplash {
    worker: Option<JoinHandle<()>>,
}

impl StartupSplash {
    pub(crate) fn show() -> Self {
        START_FOREGROUND.get_or_init(foreground_window);
        SPLASH_CLOSED.store(false, Ordering::SeqCst);
        SPLASH_HWND.store(0, Ordering::SeqCst);
        let worker = thread::Builder::new().name("WWO splash".into()).spawn(move || {
            run_splash_window();
        }).ok();
        Self { worker }
    }

    pub(crate) fn close(&mut self) {
        close_splash_if_open();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl Drop for StartupSplash {
    fn drop(&mut self) {
        self.close();
    }
}

fn run_splash_window() {
    #[repr(C)]
    struct WndClassExW {
        cb_size: u32,
        style: u32,
        lpfn_wnd_proc: unsafe extern "system" fn(*mut c_void, u32, usize, isize) -> isize,
        cb_cls_extra: i32,
        cb_wnd_extra: i32,
        h_instance: *mut c_void,
        h_icon: *mut c_void,
        h_cursor: *mut c_void,
        hbr_background: *mut c_void,
        lpsz_menu_name: *const u16,
        lpsz_class_name: *const u16,
        h_icon_sm: *mut c_void,
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Rect { left: i32, top: i32, right: i32, bottom: i32 }
    #[repr(C)]
    struct PaintStruct {
        hdc: *mut c_void,
        f_erase: i32,
        rc_paint: Rect,
        f_restore: i32,
        f_inc_update: i32,
        rgb_reserved: [u8; 32],
    }
    #[repr(C)]
    struct Msg {
        hwnd: *mut c_void,
        message: u32,
        wparam: usize,
        lparam: isize,
        time: u32,
        pt: [i32; 2],
        l_private: u32,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetModuleHandleW(name: *const u16) -> *mut c_void;
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn RegisterClassExW(wc: *const WndClassExW) -> u16;
        fn CreateWindowExW(
            ex_style: u32, class_name: *const u16, title: *const u16, style: u32,
            x: i32, y: i32, w: i32, h: i32, parent: *mut c_void, menu: *mut c_void,
            inst: *mut c_void, param: *mut c_void,
        ) -> *mut c_void;
        fn DefWindowProcW(hwnd: *mut c_void, msg: u32, wp: usize, lp: isize) -> isize;
        fn DestroyWindow(hwnd: *mut c_void) -> i32;
        fn PostQuitMessage(code: i32);
        fn GetMessageW(msg: *mut Msg, hwnd: *mut c_void, min: u32, max: u32) -> i32;
        fn TranslateMessage(msg: *const Msg) -> i32;
        fn DispatchMessageW(msg: *const Msg) -> isize;
        fn BeginPaint(hwnd: *mut c_void, ps: *mut PaintStruct) -> *mut c_void;
        fn EndPaint(hwnd: *mut c_void, ps: *const PaintStruct) -> i32;
        fn GetClientRect(hwnd: *mut c_void, rect: *mut Rect) -> i32;
        fn FillRect(hdc: *mut c_void, rect: *const Rect, brush: *mut c_void) -> i32;
        fn FrameRect(hdc: *mut c_void, rect: *const Rect, brush: *mut c_void) -> i32;
        fn DrawTextW(hdc: *mut c_void, text: *const u16, cch: i32, rect: *mut Rect, fmt: u32) -> i32;
        fn GetSystemMetrics(index: i32) -> i32;
        fn LoadCursorW(inst: *mut c_void, name: *const u16) -> *mut c_void;
    }
    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn CreateSolidBrush(color: u32) -> *mut c_void;
        fn DeleteObject(obj: *mut c_void) -> i32;
        fn SetBkMode(hdc: *mut c_void, mode: i32) -> i32;
        fn SetTextColor(hdc: *mut c_void, color: u32) -> u32;
        fn CreateFontW(
            h: i32, w: i32, esc: i32, orient: i32, weight: i32,
            italic: u32, under: u32, strike: u32, charset: u32,
            out_prec: u32, clip_prec: u32, quality: u32, pitch: u32, face: *const u16,
        ) -> *mut c_void;
        fn SelectObject(hdc: *mut c_void, obj: *mut c_void) -> *mut c_void;
    }
    unsafe extern "system" fn wnd_proc(hwnd: *mut c_void, msg: u32, wp: usize, lp: isize) -> isize {
        const WM_DESTROY: u32 = 0x0002;
        const WM_CLOSE: u32 = 0x0010;
        const WM_PAINT: u32 = 0x000F;
        match msg {
            WM_PAINT => {
                let mut ps = unsafe { std::mem::zeroed::<PaintStruct>() };
                let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
                let mut rc = Rect { left: 0, top: 0, right: 0, bottom: 0 };
                unsafe { GetClientRect(hwnd, &mut rc); }
                let bg = unsafe { CreateSolidBrush(0x001E_1911) }; // RGB(17, 25, 30)
                let border = unsafe { CreateSolidBrush(0x006C_A8C4) }; // RGB(196, 168, 108)
                unsafe {
                    FillRect(hdc, &rc, bg);
                    FrameRect(hdc, &rc, border);
                    SetBkMode(hdc, 1); // TRANSPARENT
                    let face: Vec<u16> = "Microsoft YaHei UI\0".encode_utf16().collect();
                    let title_font = CreateFontW(-26, 0, 0, 0, 600, 0, 0, 0, 1, 0, 0, 5, 0, face.as_ptr());
                    let old_font = SelectObject(hdc, title_font);
                    SetTextColor(hdc, 0x0078_B5D1); // soft gold
                    let mut title_rc = Rect { left: rc.left + 16, top: rc.top + 32, right: rc.right - 16, bottom: rc.top + 74 };
                    let title: Vec<u16> = "WWO · 1900".encode_utf16().collect();
                    DrawTextW(hdc, title.as_ptr(), title.len() as i32, &mut title_rc, 0x0001 | 0x0020);
                    let sub_font = CreateFontW(-15, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, face.as_ptr());
                    SelectObject(hdc, sub_font);
                    SetTextColor(hdc, 0x00C4_D3D8);
                    let mut sub_rc = Rect { left: rc.left + 16, top: rc.top + 88, right: rc.right - 16, bottom: rc.top + 124 };
                    let sub: Vec<u16> = "正在载入世界与历史档案，请稍候…".encode_utf16().collect();
                    DrawTextW(hdc, sub.as_ptr(), sub.len() as i32, &mut sub_rc, 0x0001 | 0x0020);
                    SelectObject(hdc, old_font);
                    DeleteObject(title_font);
                    DeleteObject(sub_font);
                    DeleteObject(bg);
                    DeleteObject(border);
                    EndPaint(hwnd, &ps);
                }
                0
            }
            WM_CLOSE => {
                unsafe { DestroyWindow(hwnd); }
                0
            }
            WM_DESTROY => {
                unsafe { PostQuitMessage(0); }
                0
            }
            _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
        }
    }

    if SPLASH_CLOSED.load(Ordering::SeqCst) {
        return;
    }
    let class_name: Vec<u16> = "WWOStartupSplash\0".encode_utf16().collect();
    let title: Vec<u16> = "WWO\0".encode_utf16().collect();
    let inst = unsafe { GetModuleHandleW(std::ptr::null()) };
    let cursor = unsafe { LoadCursorW(std::ptr::null_mut(), 32512usize as *const u16) }; // IDC_ARROW
    let wc = WndClassExW {
        cb_size: std::mem::size_of::<WndClassExW>() as u32,
        style: 0x0003,
        lpfn_wnd_proc: wnd_proc,
        cb_cls_extra: 0,
        cb_wnd_extra: 0,
        h_instance: inst,
        h_icon: std::ptr::null_mut(),
        h_cursor: cursor,
        hbr_background: std::ptr::null_mut(),
        lpsz_menu_name: std::ptr::null(),
        lpsz_class_name: class_name.as_ptr(),
        h_icon_sm: std::ptr::null_mut(),
    };
    unsafe { RegisterClassExW(&wc); }
    let w = 440;
    let h = 152;
    let x = unsafe { (GetSystemMetrics(0) - w) / 2 };
    let y = unsafe { (GetSystemMetrics(1) - h) / 2 };
    const WS_POPUP: u32 = 0x8000_0000;
    const WS_EX_NOACTIVATE: u32 = 0x0800_0000;
    const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            x, y, w, h,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            inst,
            std::ptr::null_mut(),
        )
    };
    if hwnd.is_null() {
        return;
    }
    SPLASH_HWND.store(hwnd as isize, Ordering::SeqCst);
    if SPLASH_CLOSED.load(Ordering::SeqCst) {
        let _ = SPLASH_HWND.compare_exchange(hwnd as isize, 0, Ordering::SeqCst, Ordering::SeqCst);
        unsafe { DestroyWindow(hwnd); }
        return;
    }
    // Show without activation, and below other applications if the user
    // switched away while the worker was starting.
    #[link(name = "user32")]
    unsafe extern "system" {
        fn SetWindowPos(hwnd: *mut c_void, after: *mut c_void, x: i32, y: i32, w: i32, h: i32, flags: u32) -> i32;
    }
    let foreground = foreground_window();
    let switched = foreground == 0 || Some(&foreground) != START_FOREGROUND.get();
    let after = if switched { 1usize as *mut c_void } else { std::ptr::null_mut() };
    const SHOW_NO_ACTIVATE: u32 = 0x0040 | 0x0010 | 0x0002 | 0x0001;
    unsafe { SetWindowPos(hwnd, after, 0, 0, 0, 0, SHOW_NO_ACTIVATE); }
    let mut msg = unsafe { std::mem::zeroed::<Msg>() };
    while unsafe { GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) } > 0 {
        unsafe {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    let _ = SPLASH_HWND.compare_exchange(hwnd as isize, 0, Ordering::SeqCst, Ordering::SeqCst);
}

pub fn show_error(message: &str) {
    close_splash_if_open();
    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxW(window: *mut core::ffi::c_void, text: *const u16, caption: *const u16, flags: u32) -> i32;
    }
    let text: Vec<_> = message.encode_utf16().map(|c| if c == 0 { 0xfffd } else { c }).chain([0]).collect();
    let title: Vec<_> = "WWO 运行诊断".encode_utf16().chain([0]).collect();
    unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), 0x10); }
}

pub(crate) fn show_emergency_error() {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxA(window: *mut core::ffi::c_void, text: *const u8, caption: *const u8, flags: u32) -> i32;
    }
    // Static ASCII is deliberate: no formatting, allocation, Rust I/O or locks after re-entry.
    unsafe {
        MessageBoxA(std::ptr::null_mut(),
            b"WWO failed while reporting a fatal error. The report may not have been saved. The program will exit.\0".as_ptr(),
            b"WWO runtime diagnostic\0".as_ptr(), 0x10);
    }
}

/// After moving our window off screen, release focus without reactivating it.
/// A permanently hidden Vulkan surface receives no redraws on this Windows path.
pub fn debug_release_focus(window:&winit::window::Window) {
    use winit::raw_window_handle::{HasWindowHandle,RawWindowHandle};
    if let Ok(handle)=window.window_handle() {
        if let RawWindowHandle::Win32(handle)=handle.as_raw() {
            #[link(name="user32")]
            unsafe extern "system" {fn ShowWindow(window:*mut core::ffi::c_void,command:i32)->i32;}
            // SW_HIDE then SW_SHOWNOACTIVATE, at the existing off-screen position.
            unsafe {
                ShowWindow(handle.hwnd.get() as *mut core::ffi::c_void,0);
                ShowWindow(handle.hwnd.get() as *mut core::ffi::c_void,4);
            }
        }
    }
}

#[cfg(test)]
mod splash_tests {
    use super::*;

    #[test]
    fn splash_immediate_drop_does_not_deadlock() {
        for _ in 0..3 {
            let splash = StartupSplash::show();
            drop(splash);

            let splash = StartupSplash::show();
            thread::sleep(Duration::from_millis(5));
            close_splash_if_open();
            drop(splash);

            let splash = StartupSplash::show();
            thread::sleep(Duration::from_millis(40));
            drop(splash);
        }
    }
}
