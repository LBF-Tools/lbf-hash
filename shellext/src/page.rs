// SPDX-License-Identifier: MIT
//! The "Hashes" property page.

use crate::strings::{self, S};
use lbf_digest::{Algorithm, Digest, hash_file, normalize_hex};
use lbf_shell::module::{self, ModuleRef};
use lbf_win::{from_wide, wide};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use windows::Win32::Foundation::{E_FAIL, HMODULE, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleFileNameW;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, PWSTR};

const ALGOS: [Algorithm; 6] = [Algorithm::Md5, Algorithm::Sha1, Algorithm::Sha256, Algorithm::Sha512, Algorithm::Blake3, Algorithm::Crc32];

const ID_HEADING: i32 = 1001;
const ID_LIST: i32 = 1002;
const ID_CAPTION: i32 = 1003;
const ID_EDIT: i32 = 1004;
const ID_RESULT: i32 = 1005;
const ID_COPY: i32 = 1006;
const ID_OPEN: i32 = 1007;

const WM_RESULT: u32 = WM_APP + 1;
const WM_PROGRESS: u32 = WM_APP + 2;

struct Controls {
    heading: HWND,
    list: HWND,
    edit: HWND,
    result: HWND,
}

struct State {
    files: Vec<PathBuf>,
    /// DWORD-aligned in-memory DLGTEMPLATE; must outlive the page.
    template: Box<[u32]>,
    title: Vec<u16>,
    s: &'static S,
    ctl: RefCell<Option<Controls>>,
    started: Cell<bool>,
    cancel: Arc<AtomicBool>,
    digests: RefCell<Vec<(usize, Digest)>>,
    done_files: Cell<usize>,
}

struct Outcome {
    index: usize,
    result: Result<Vec<Digest>, String>,
}

/// Builds `DS_SETFONT | DS_FIXEDSYS | WS_CHILD | WS_DISABLED | WS_CAPTION`, 227×215 DLUs, "MS Shell Dlg" 8 pt.
fn build_template(rtl: bool) -> Box<[u32]> {
    let style: u32 = 0x40 | 0x08 | 0x4000_0000 | 0x0800_0000 | 0x00C0_0000;
    let ex: u32 = if rtl {
        0x0040_0000 /*WS_EX_LAYOUTRTL*/
    } else {
        0
    };
    let mut w: Vec<u16> = vec![style as u16, (style >> 16) as u16, ex as u16, (ex >> 16) as u16, 0, 0, 0, 227, 215, 0, 0, 0, 8];
    w.extend("MS Shell Dlg".encode_utf16());
    w.push(0);
    if w.len() % 2 == 1 {
        w.push(0);
    }
    w.chunks(2).map(|c| c[0] as u32 | (c[1] as u32) << 16).collect()
}

pub fn add(files: Vec<PathBuf>, add: LPFNSVADDPROPSHEETPAGE, lparam: LPARAM) -> windows_core::Result<()> {
    let add = add.ok_or(windows_core::Error::from(E_FAIL))?;
    let s = strings::get();
    let state = Box::new(State {
        files,
        template: build_template(s.rtl),
        title: wide(s.title),
        s,
        ctl: RefCell::new(None),
        started: Cell::new(false),
        cancel: Arc::new(AtomicBool::new(false)),
        digests: RefCell::new(vec![]),
        done_files: Cell::new(0),
    });
    let raw = Box::into_raw(state);
    // SAFETY: `raw` stays alive until PSPCB_RELEASE; template/title live inside it.
    unsafe {
        let st = &*raw;
        let mut psp = PROPSHEETPAGEW {
            dwSize: std::mem::size_of::<PROPSHEETPAGEW>() as u32,
            dwFlags: PSP_DLGINDIRECT | PSP_USETITLE | PSP_USECALLBACK,
            hInstance: crate::dll_instance(),
            Anonymous1: PROPSHEETPAGEW_0 { pResource: st.template.as_ptr() as *mut DLGTEMPLATE },
            pszTitle: PCWSTR(st.title.as_ptr()),
            pfnDlgProc: Some(dlg_proc),
            lParam: LPARAM(raw as isize),
            pfnCallback: Some(page_callback),
            ..Default::default()
        };
        module::add_ref(); // released in PSPCB_RELEASE
        let h = CreatePropertySheetPageW(&mut psp);
        if h.0.is_null() {
            module::release();
            drop(Box::from_raw(raw));
            return Err(E_FAIL.into());
        }
        if !add(h, lparam).as_bool() {
            let _ = DestroyPropertySheetPage(h);
        }
    }
    Ok(())
}

unsafe extern "system" fn page_callback(_hwnd: HWND, msg: PSPCB_MESSAGE, ppsp: *mut PROPSHEETPAGEW) -> u32 {
    module::guard(1, || {
        if msg == PSPCB_RELEASE && !ppsp.is_null() {
            // SAFETY: lParam is the Box<State> pointer set in `add`; released exactly once here.
            unsafe {
                let raw = (*ppsp).lParam.0 as *mut State;
                if !raw.is_null() {
                    (*raw).cancel.store(true, Ordering::Relaxed);
                    drop(Box::from_raw(raw));
                }
            }
            module::release();
        }
        1
    })
}

fn send(h: HWND, msg: u32, w: usize, l: isize) -> isize {
    // SAFETY: messages to our own child controls with valid arguments.
    unsafe { SendMessageW(h, msg, Some(WPARAM(w)), Some(LPARAM(l))).0 }
}

fn dlu(hwnd: HWND, x: i32, y: i32, w: i32, h: i32) -> RECT {
    let mut r = RECT { left: x, top: y, right: x + w, bottom: y + h };
    // SAFETY: valid dialog and RECT.
    unsafe {
        let _ = MapDialogRect(hwnd, &mut r);
    }
    r
}

fn child(parent: HWND, class: &str, text: &str, style: u32, ex: u32, id: i32, r: RECT) -> HWND {
    let (c, t) = (wide(class), wide(text));
    // SAFETY: standard child creation; strings outlive the call.
    unsafe {
        let h = CreateWindowExW(
            WINDOW_EX_STYLE(ex),
            PCWSTR(c.as_ptr()),
            PCWSTR(t.as_ptr()),
            WINDOW_STYLE(style) | WS_CHILD | WS_VISIBLE,
            r.left,
            r.top,
            r.right - r.left,
            r.bottom - r.top,
            Some(parent),
            Some(HMENU(id as usize as *mut _)),
            Some(crate::dll_instance()),
            None,
        )
        .unwrap_or_default();
        let font = SendMessageW(parent, WM_GETFONT, None, None);
        SendMessageW(h, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
        h
    }
}

fn set_text(h: HWND, s: &str) {
    let w = wide(s);
    // SAFETY: string outlives the call.
    unsafe {
        let _ = SetWindowTextW(h, PCWSTR(w.as_ptr()));
    }
}

fn file_label(st: &State) -> String {
    if st.files.len() == 1 {
        st.files[0].file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
    } else {
        format!("{} files", st.files.len())
    }
}

fn init(hwnd: HWND, st: &State) {
    let s = st.s;
    let heading = child(hwnd, "STATIC", s.calculating, 0x80 | 0x4000, 0, ID_HEADING, dlu(hwnd, 7, 7, 213, 10));
    let list =
        child(hwnd, "SysListView32", "", 0x1 | 0x8 | 0x4000 /*REPORT|SHOWSELALWAYS|NOSORTHEADER*/ | WS_TABSTOP.0, 0x200, ID_LIST, dlu(hwnd, 7, 20, 213, 118));
    let ex = LVS_EX_FULLROWSELECT | LVS_EX_DOUBLEBUFFER | LVS_EX_LABELTIP;
    send(list, LVM_SETEXTENDEDLISTVIEWSTYLE, ex as usize, ex as isize);
    let explorer = wide("Explorer");
    // SAFETY: theme string outlives the call.
    unsafe {
        let _ = SetWindowTheme(list, PCWSTR(explorer.as_ptr()), PCWSTR::null());
    }
    let r = dlu(hwnd, 0, 0, 70, 10);
    let total = dlu(hwnd, 0, 0, 213, 10);
    for (i, (title, cx)) in [(s.col_algo, r.right - r.left), (s.col_value, total.right - total.left - (r.right - r.left) - 24)].iter().enumerate() {
        let mut t = wide(title);
        let col = LVCOLUMNW { mask: LVCF_TEXT | LVCF_WIDTH, cx: *cx, pszText: PWSTR(t.as_mut_ptr()), ..Default::default() };
        send(list, LVM_INSERTCOLUMNW, i, &col as *const _ as isize);
    }
    child(hwnd, "STATIC", s.compare, 0x80, 0, ID_CAPTION, dlu(hwnd, 7, 144, 213, 9));
    let edit = child(hwnd, "EDIT", "", WS_TABSTOP.0 | WS_BORDER.0 | 0x80 /*ES_AUTOHSCROLL*/, 0, ID_EDIT, dlu(hwnd, 7, 155, 213, 13));
    let result = child(hwnd, "STATIC", "", 0x80 | 0x4000, 0, ID_RESULT, dlu(hwnd, 7, 172, 213, 10));
    child(hwnd, "BUTTON", s.copy_all, WS_TABSTOP.0, 0, ID_COPY, dlu(hwnd, 7, 191, 72, 14));
    child(hwnd, "BUTTON", s.open_app, WS_TABSTOP.0, 0, ID_OPEN, dlu(hwnd, 84, 191, 100, 14));
    *st.ctl.borrow_mut() = Some(Controls { heading, list, edit, result });
}

/// Sendable window handle for the worker.
#[derive(Clone, Copy)]
struct PageHandle(isize);
impl PageHandle {
    fn post<T>(&self, msg: u32, w: usize, payload: Option<Box<T>>) {
        let raw = payload.map(Box::into_raw).unwrap_or(std::ptr::null_mut());
        // SAFETY: if posting fails (page gone) we reclaim the payload.
        unsafe {
            if PostMessageW(Some(HWND(self.0 as *mut _)), msg, WPARAM(w), LPARAM(raw as isize)).is_err() && !raw.is_null() {
                drop(Box::from_raw(raw));
            }
        }
    }
}

fn start(hwnd: HWND, st: &State) {
    if st.started.replace(true) {
        return;
    }
    let files = st.files.clone();
    let cancel = Arc::clone(&st.cancel);
    let page = PageHandle(hwnd.0 as isize);
    let module_ref = ModuleRef::new(); // keeps the DLL loaded while the thread runs
    std::thread::spawn(move || {
        let _m = module_ref;
        module::guard((), || {
            for (index, f) in files.iter().enumerate() {
                if cancel.load(Ordering::Relaxed) {
                    return;
                }
                let total = std::fs::metadata(f).map(|m| m.len()).unwrap_or(0).max(1);
                let last = AtomicU64::new(u64::MAX);
                let progress = |done: u64| {
                    let pct = done * 100 / total;
                    if last.swap(pct, Ordering::Relaxed) != pct {
                        page.post::<()>(WM_PROGRESS, pct as usize, None);
                    }
                };
                let result = hash_file(f, &ALGOS, Some(&progress), Some(&cancel)).map_err(|e| e.to_string());
                if cancel.load(Ordering::Relaxed) {
                    return;
                }
                page.post(WM_RESULT, 0, Some(Box::new(Outcome { index, result })));
            }
        });
    });
}

fn on_result(st: &State, o: Outcome) {
    let ctl = st.ctl.borrow();
    let Some(c) = ctl.as_ref() else { return };
    let multi = st.files.len() > 1;
    let name = st.files[o.index].file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let rows: Vec<(String, String)> = match o.result {
        Ok(ds) => {
            let v =
                ds.iter().map(|d| (if multi { format!("{name} — {}", d.algorithm.name()) } else { d.algorithm.name().to_string() }, d.hex.clone())).collect();
            st.digests.borrow_mut().extend(ds.into_iter().map(|d| (o.index, d)));
            v
        }
        Err(e) => vec![(name.clone(), format!("{}: {e}", st.s.error))],
    };
    for (a, v) in rows {
        let mut first = wide(&a);
        let item = LVITEMW { mask: LVIF_TEXT, iItem: i32::MAX, pszText: PWSTR(first.as_mut_ptr()), ..Default::default() };
        let row = send(c.list, LVM_INSERTITEMW, 0, &item as *const _ as isize);
        let mut val = wide(&v);
        let sub = LVITEMW { iSubItem: 1, pszText: PWSTR(val.as_mut_ptr()), ..Default::default() };
        send(c.list, LVM_SETITEMTEXTW, row as usize, &sub as *const _ as isize);
    }
    st.done_files.set(st.done_files.get() + 1);
    if st.done_files.get() >= st.files.len() {
        set_text(c.heading, &file_label(st));
    }
    compare(st);
}

fn edit_text(h: HWND) -> String {
    let mut buf = [0u16; 512];
    // SAFETY: valid buffer.
    let n = unsafe { GetWindowTextW(h, &mut buf) } as usize;
    from_wide(&buf[..n])
}

fn compare(st: &State) {
    let ctl = st.ctl.borrow();
    let Some(c) = ctl.as_ref() else { return };
    let input = edit_text(c.edit);
    if input.trim().is_empty() {
        set_text(c.result, "");
        return;
    }
    let Some(hex) = normalize_hex(&input) else {
        set_text(c.result, st.s.invalid);
        return;
    };
    let digests = st.digests.borrow();
    if let Some((i, d)) = digests.iter().find(|(_, d)| d.hex == hex) {
        let who = if st.files.len() > 1 {
            format!(" — {}", st.files[*i].file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())
        } else {
            String::new()
        };
        set_text(c.result, &format!("{} {}{who}", st.s.matches, d.algorithm.name()));
    } else if st.done_files.get() < st.files.len() {
        set_text(c.result, st.s.calculating);
    } else {
        set_text(c.result, st.s.no_match);
    }
}

fn copy_all(hwnd: HWND, st: &State) {
    let multi = st.files.len() > 1;
    let lines: Vec<String> = st
        .digests
        .borrow()
        .iter()
        .map(|(i, d)| {
            let name = st.files[*i].file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            if multi { format!("{} ({name}) = {}", d.algorithm.bsd_tag(), d.hex) } else { format!("{}: {}", d.algorithm.name(), d.hex) }
        })
        .collect();
    if !lines.is_empty()
        && lbf_win::clipboard::set_text(Some(hwnd), &(lines.join("\r\n") + "\r\n"))
        && let Some(c) = st.ctl.borrow().as_ref()
    {
        set_text(c.result, st.s.copied);
    }
}

fn open_app(st: &State) {
    let mut buf = [0u16; 1024];
    // SAFETY: valid buffer; module handle of this DLL.
    let n = unsafe { GetModuleFileNameW(Some(HMODULE(crate::dll_instance().0)), &mut buf) } as usize;
    let dll = PathBuf::from(from_wide(&buf[..n]));
    let exe = dll.with_file_name("lbfhash.exe");
    let args: Vec<String> = st.files.iter().map(|p| p.display().to_string()).collect();
    let _ = lbf_win::process::shell_execute(None, "open", &exe.display().to_string(), &args);
}

unsafe extern "system" fn dlg_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> isize {
    module::guard(0, || {
        // SAFETY: GWLP_USERDATA holds the State pointer from WM_INITDIALOG until the page is released.
        unsafe {
            if msg == WM_INITDIALOG {
                let psp = &*(lparam.0 as *const PROPSHEETPAGEW);
                let st = psp.lParam.0 as *const State;
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, st as isize);
                init(hwnd, &*st);
                return 1;
            }
            let st = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const State;
            let Some(st) = st.as_ref() else { return 0 };
            match msg {
                WM_NOTIFY => {
                    let nm = &*(lparam.0 as *const NMHDR);
                    if nm.code == PSN_SETACTIVE {
                        start(hwnd, st);
                        SetWindowLongPtrW(hwnd, WINDOW_LONG_PTR_INDEX(DWLP_MSGRESULT as i32), 0);
                        return 1;
                    }
                    0
                }
                WM_COMMAND => {
                    let id = (wparam.0 & 0xFFFF) as i32;
                    let code = ((wparam.0 >> 16) & 0xFFFF) as u32;
                    match (id, code) {
                        (ID_EDIT, 0x0300) => compare(st),
                        (ID_COPY, 0) => copy_all(hwnd, st),
                        (ID_OPEN, 0) => open_app(st),
                        _ => {}
                    }
                    0
                }
                WM_PROGRESS => {
                    if let Some(c) = st.ctl.borrow().as_ref() {
                        let prefix = if st.files.len() > 1 { format!("{}/{} ", st.done_files.get() + 1, st.files.len()) } else { String::new() };
                        set_text(c.heading, &format!("{prefix}{} {}%", st.s.calculating, wparam.0));
                    }
                    1
                }
                WM_RESULT => {
                    let o = *Box::from_raw(lparam.0 as *mut Outcome);
                    on_result(st, o);
                    1
                }
                WM_DESTROY => {
                    st.cancel.store(true, Ordering::Relaxed);
                    0
                }
                _ => 0,
            }
        }
    })
}
