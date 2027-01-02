//! WebView2 runs in processes of its own. If one of them fails, the window stays and nothing in it works any more, so this
//! writes it down and builds the window again.
use super::journal;
use crate::{state::now_ms, tray};
use std::sync::atomic::{AtomicI64, Ordering};
use tauri::{AppHandle, WebviewWindow};
use webview2_com::{
    Microsoft::Web::WebView2::Win32::{
        ICoreWebView2ProcessFailedEventArgs, ICoreWebView2ProcessFailedEventArgs2, COREWEBVIEW2_PROCESS_FAILED_KIND,
        COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED, COREWEBVIEW2_PROCESS_FAILED_KIND_GPU_PROCESS_EXITED,
        COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED,
    },
    ProcessFailedEventHandler,
};
use windows::core::Interface;

/// How the diary calls such a failure.
pub const PAGE: &str = "Window";
/// A page that fails again this soon would do so forever.
const AGAIN_AFTER: i64 = 60_000;

fn describe(args: &ICoreWebView2ProcessFailedEventArgs) -> (COREWEBVIEW2_PROCESS_FAILED_KIND, i32) {
    let (mut kind, mut code) = (COREWEBVIEW2_PROCESS_FAILED_KIND::default(), 0);
    unsafe {
        let _ = args.ProcessFailedKind(&mut kind);
        if let Ok(more) = args.cast::<ICoreWebView2ProcessFailedEventArgs2>() {
            let _ = more.ExitCode(&mut code);
        }
    }
    (kind, code)
}

fn failed(app: &AppHandle, kind: COREWEBVIEW2_PROCESS_FAILED_KIND, code: i32) {
    let what = match kind {
        COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED => "WebView2 ended",
        COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED => "the page ended",
        // WebView2 starts this one again by itself. It is worth a line, as it points to the graphics driver.
        COREWEBVIEW2_PROCESS_FAILED_KIND_GPU_PROCESS_EXITED => return journal::note("WebView2 graphics process ended", &format!("code {code:#x}")),
        _ => return,
    };
    journal::fault(PAGE, &format!("{what}, code {code:#x}"));
    static LAST: AtomicI64 = AtomicI64::new(0);
    let now = now_ms();
    if now - LAST.swap(now, Ordering::SeqCst) > AGAIN_AFTER {
        tray::rebuild(app);
    }
}

pub fn watch(app: &AppHandle, window: &WebviewWindow) {
    let app = app.clone();
    let _ = window.with_webview(move |v| unsafe {
        let Ok(core) = v.controller().CoreWebView2() else { return };
        let handler = ProcessFailedEventHandler::create(Box::new(move |_, args| {
            if let Some(a) = args {
                let (kind, code) = describe(&a);
                failed(&app, kind, code);
            }
            Ok(())
        }));
        let _ = core.add_ProcessFailed(&handler, &mut 0);
    });
}
