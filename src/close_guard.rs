//! Win32 subclass for the title-bar close request. All calls run on the UI thread.
//! The window owns one Arc reference until WM_NCDESTROY.
use std::{ffi::c_void, sync::{Arc, atomic::{AtomicBool, Ordering}}};

#[derive(Default)]
pub struct CloseState {
    dirty: AtomicBool,
    busy: AtomicBool,
    prompting: AtomicBool,
}
impl CloseState {
    pub fn update(&self, dirty: bool, busy: bool) {
        self.dirty.store(dirty, Ordering::Relaxed);
        self.busy.store(busy, Ordering::Relaxed);
    }
}
type Hwnd = *mut c_void;
type SubclassProc = unsafe extern "system" fn(Hwnd, u32, usize, isize, usize, usize) -> isize;
#[link(name = "comctl32")]
extern "system" {
    fn SetWindowSubclass(hwnd: Hwnd, proc: SubclassProc, id: usize, data: usize) -> i32;
    fn RemoveWindowSubclass(hwnd: Hwnd, proc: SubclassProc, id: usize) -> i32;
    fn DefSubclassProc(hwnd: Hwnd, msg: u32, wparam: usize, lparam: isize) -> isize;
}
#[link(name = "user32")]
extern "system" {
    fn MessageBoxW(hwnd: Hwnd, text: *const u16, caption: *const u16, flags: u32) -> i32;
}
const WM_CLOSE: u32 = 0x0010;
const WM_NCDESTROY: u32 = 0x0082;
const ID: usize = 1;
fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain(Some(0)).collect() }

pub fn install(hwnd: Hwnd, state: Arc<CloseState>) -> bool {
    if hwnd.is_null() { return false; }
    let data = Arc::into_raw(state) as usize;
    // SAFETY: Reactor supplies the live owning HWND on its UI thread.
    unsafe {
        if SetWindowSubclass(hwnd, close_proc, ID, data) != 0 { true }
        else { drop(Arc::from_raw(data as *const CloseState)); false }
    }
}

unsafe extern "system" fn close_proc(hwnd: Hwnd, msg: u32, wp: usize, lp: isize, id: usize, data: usize) -> isize {
    if msg == WM_NCDESTROY {
        RemoveWindowSubclass(hwnd, close_proc, id);
        drop(Arc::from_raw(data as *const CloseState));
        return DefSubclassProc(hwnd, msg, wp, lp);
    }
    if msg == WM_CLOSE {
        // Hold a local reference across the modal message loop.
        Arc::increment_strong_count(data as *const CloseState);
        let state = Arc::from_raw(data as *const CloseState);
        if state.prompting.swap(true, Ordering::Relaxed) { return 0; }
        let busy = state.busy.load(Ordering::Relaxed);
        let dirty = state.dirty.load(Ordering::Relaxed);
        let title = wide("Voice Clock Studio");
        let allow = if busy {
            let text = wide("処理中です。処理終了またはキャンセル後に閉じてください。");
            MessageBoxW(hwnd, text.as_ptr(), title.as_ptr(), 0x30);
            false
        } else if dirty {
            let text = wide("未保存の変更があります。保存せずに終了しますか？");
            // MB_OKCANCEL | MB_ICONWARNING | MB_DEFBUTTON2
            MessageBoxW(hwnd, text.as_ptr(), title.as_ptr(), 0x131) == 1
        } else { true };
        state.prompting.store(false, Ordering::Relaxed);
        if !allow { return 0; }
    }
    DefSubclassProc(hwnd, msg, wp, lp)
}

/// Owner-bound native confirmation; Cancel is the default choice.
pub fn confirm_save(hwnd: Hwnd) -> i32 {
    let title = wide("未保存の変更");
    let text = wide("変更を保存しますか？\nはい: 保存して続行 / いいえ: 破棄して続行 / キャンセル: 編集を続ける");
    // MB_YESNOCANCEL | MB_ICONWARNING | MB_DEFBUTTON3
    unsafe { MessageBoxW(hwnd, text.as_ptr(), title.as_ptr(), 0x233) }
}
