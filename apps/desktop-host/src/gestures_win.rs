//! Strokes on the trackpad are not read on Windows yet. What depends on them asks here, and is told that nothing listens.

use ol_core::AppResult;
use tauri::AppHandle;

#[allow(clippy::unnecessary_wraps)]
pub fn refresh(_: &AppHandle) -> AppResult<()> {
    Ok(())
}
