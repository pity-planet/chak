//! The window of Windows that sends files to a device nearby, by mail or to an app: what AirDrop is on the Mac.

use ol_core::{AppError, AppResult};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::channel;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::{factory, implement, w, Interface, Ref, HSTRING, PCWSTR};
use windows::ApplicationModel::DataTransfer::{DataRequestedEventArgs, DataTransferManager};
use windows::Foundation::TypedEventHandler;
use windows::Storage::{IStorageItem, StorageFile, StorageFolder};
use windows::Win32::Foundation::{E_BOUNDS, POINT};
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED, RO_INIT_SINGLETHREADED};
use windows::Win32::UI::Shell::IDataTransferManagerInterop;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_collections::{IIterable, IIterable_Impl, IIterator, IIterator_Impl};

/// So long the files stay on offer.
const MOST: Duration = Duration::from_secs(300);

/// A file or a folder as the system hands it from one app to the next.
#[derive(Clone)]
enum Thing {
    File(StorageFile),
    Folder(StorageFolder),
}
// SAFETY: the system documents files and folders as agile: any thread may use them.
unsafe impl Send for Thing {}
// SAFETY: as above.
unsafe impl Sync for Thing {}
impl Thing {
    fn item(&self) -> windows::core::Result<IStorageItem> {
        match self {
            Self::File(f) => f.cast(),
            Self::Folder(f) => f.cast(),
        }
    }
}
/// The list the system goes through, on the thread that made it.
#[implement(IIterable<IStorageItem>)]
struct Things(Vec<Thing>);
impl IIterable_Impl<IStorageItem> for Things_Impl {
    fn First(&self) -> windows::core::Result<IIterator<IStorageItem>> {
        Ok(Walk { all: self.0.clone(), at: AtomicUsize::new(0) }.into())
    }
}
#[implement(IIterator<IStorageItem>)]
struct Walk {
    all: Vec<Thing>,
    at: AtomicUsize,
}
impl IIterator_Impl<IStorageItem> for Walk_Impl {
    fn Current(&self) -> windows::core::Result<IStorageItem> {
        self.all.get(self.at.load(Ordering::SeqCst)).ok_or_else(|| windows::core::Error::from(E_BOUNDS))?.item()
    }
    fn HasCurrent(&self) -> windows::core::Result<bool> {
        Ok(self.at.load(Ordering::SeqCst) < self.all.len())
    }
    fn MoveNext(&self) -> windows::core::Result<bool> {
        let next = (self.at.load(Ordering::SeqCst) + 1).min(self.all.len());
        self.at.store(next, Ordering::SeqCst);
        self.HasCurrent()
    }
    fn GetMany(&self, to: &mut [Option<IStorageItem>]) -> windows::core::Result<u32> {
        let rest = &self.all[self.at.load(Ordering::SeqCst)..];
        let n = rest.len().min(to.len());
        for (slot, item) in to.iter_mut().zip(rest) {
            *slot = Some(item.item()?);
        }
        self.at.fetch_add(n, Ordering::SeqCst);
        Ok(n as u32)
    }
}
fn items(paths: &[PathBuf]) -> Vec<Thing> {
    let one = |p: &PathBuf| {
        let path = HSTRING::from(p.as_os_str());
        if p.is_dir() {
            Some(Thing::Folder(StorageFolder::GetFolderFromPathAsync(&path).ok()?.join().ok()?))
        } else {
            Some(Thing::File(StorageFile::GetFileFromPathAsync(&path).ok()?.join().ok()?))
        }
    };
    paths.iter().filter_map(one).collect()
}

/// Opens it for these files, near the pointer. It goes on by itself then.
pub fn show(paths: Vec<PathBuf>) -> AppResult<()> {
    let failed = || AppError::internal("공유 창을 열지 못했습니다.");
    let title = match paths.as_slice() {
        [one] => one.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        all => format!("파일 {}개", all.len()),
    };
    // Asked for away from the thread with the window: that one must never wait.
    let found = std::thread::spawn(move || {
        // SAFETY: a new thread that ends here.
        let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
        items(&paths)
    });
    let found = found.join().map_err(|_| failed())?;
    if found.is_empty() {
        return Err(AppError::invalid("공유할 수 없는 파일입니다."));
    }
    let (tell, told) = channel();
    std::thread::spawn(move || {
        // SAFETY: the window, its handler and its messages all belong to this thread, which ends with them.
        unsafe {
            let _ = RoInitialize(RO_INIT_SINGLETHREADED);
            let mut p = POINT::default();
            let _ = GetCursorPos(&mut p);
            // It lies under the pointer, which must not meet it.
            let ex = WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_TRANSPARENT;
            let Ok(h) =
                CreateWindowExW(ex, w!("STATIC"), PCWSTR::null(), WS_POPUP, p.x, p.y, 1, 1, None, None, None, None)
            else {
                return;
            };
            let _ = SetLayeredWindowAttributes(h, windows::Win32::Foundation::COLORREF(0), 1, LWA_ALPHA);
            let _ = ShowWindow(h, SW_SHOW);
            crate::windows::to_front(h);
            let done = Arc::new(AtomicBool::new(false));
            let open = || -> windows::core::Result<DataTransferManager> {
                let interop: IDataTransferManagerInterop =
                    factory::<DataTransferManager, IDataTransferManagerInterop>()?;
                let manager: DataTransferManager = interop.GetForWindow(h)?;
                let (end, gone) = (done.clone(), done.clone());
                manager.DataRequested(&TypedEventHandler::new(move |_, args: Ref<'_, DataRequestedEventArgs>| {
                    let Some(args) = args.as_ref() else { return Ok(()) };
                    let data = args.Request()?.Data()?;
                    data.Properties()?.SetTitle(&HSTRING::from(&title))?;
                    let list: IIterable<IStorageItem> = Things(found.clone()).into();
                    data.SetStorageItemsReadOnly(&list)?;
                    let (end, gone) = (end.clone(), gone.clone());
                    data.ShareCompleted(&TypedEventHandler::new(move |_, _| {
                        end.store(true, Ordering::SeqCst);
                        Ok(())
                    }))?;
                    data.ShareCanceled(&TypedEventHandler::new(move |_, _| {
                        gone.store(true, Ordering::SeqCst);
                        Ok(())
                    }))?;
                    Ok(())
                }))?;
                interop.ShowShareUIForWindow(h)?;
                Ok(manager)
            };
            let manager = open();
            if let Err(e) = &manager {
                eprintln!("share: {:#x}", e.code().0);
            }
            let _ = tell.send(manager.is_ok());
            let start = Instant::now();
            let mut away = false;
            while manager.is_ok() && !done.load(Ordering::SeqCst) && start.elapsed() < MOST {
                crate::overlay::pump();
                // The keyboard comes back here when the person closes it without a choice.
                let ours = GetForegroundWindow() == h;
                if away && ours {
                    break;
                }
                away |= !ours;
            }
            crate::windows::give_back();
            let _ = DestroyWindow(h);
        }
    });
    if told.recv_timeout(Duration::from_secs(5)).unwrap_or(false) {
        Ok(())
    } else {
        Err(failed())
    }
}
