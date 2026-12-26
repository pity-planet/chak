use std::path::Path;
use windows::{core::HSTRING, Win32::UI::Shell::*};

pub struct Target {
    source: ITransferSource,
    item: IShellItem,
    bin: IShellItem,
}
impl Target {
    pub fn prepare(path: &Path) -> Option<Self> {
        // SAFETY: bind only the selected filesystem item's parent and the OS recycle folder in this STA.
        unsafe {
            let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None).ok()?;
            let source = item.GetParent().ok()?.BindToHandler(None, &BHID_Transfer).ok()?;
            let bin = SHGetKnownFolderItem(&FOLDERID_RecycleBinFolder, KF_FLAG_DEFAULT, None).ok()?;
            Some(Self { source, item, bin })
        }
    }
    pub fn recycle(self) -> bool {
        // The generic delete verb can fall back to permanent deletion. Never invoke
        // RemoveItem, even if the provider cannot implement RecycleItem.
        // SAFETY: all three Shell interfaces are live on their creating apartment.
        unsafe { self.source.RecycleItem(&self.item, &self.bin, TSF_NORMAL.0 as u32) }.is_ok()
    }
}
