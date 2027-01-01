use crate::logic::hash;
use ::windows::{
    core::{Interface, HSTRING, PWSTR},
    Win32::{
        Foundation::*,
        Graphics::{Gdi::*, Imaging::*},
        Storage::EnhancedStorage::{PKEY_AppUserModel_ID, PKEY_Link_TargetParsingPath},
        System::Com::*,
        UI::{
            Shell::*,
            WindowsAndMessaging::{SW_SHOWNOACTIVATE, SW_SHOWNORMAL},
        },
    },
};
use ol_core::{window::AppInfo, AppError, AppResult, ErrorCode};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Mutex, PoisonError};
use std::{
    collections::BTreeMap,
    collections::{HashMap, HashSet},
    sync::{mpsc, LazyLock, RwLock},
    time::{Duration, Instant},
};
type Index = HashMap<u64, Option<String>>;
static IDS: LazyLock<RwLock<Option<Index>>> = LazyLock::new(Default::default);
fn failure() -> AppError {
    AppError::internal("앱 정보를 처리하지 못했습니다.")
}

fn timeout() -> AppError {
    AppError::new(ErrorCode::Timeout, "앱이 응답하지 않습니다.")
}

pub fn shell<T: Send + 'static>(f: impl FnOnce(Instant) -> AppResult<T> + Send + 'static) -> AppResult<T> {
    let (tx, rx) = mpsc::channel();
    let limit = Duration::from_secs(5);
    let deadline = Instant::now() + limit;
    std::thread::Builder::new()
        .spawn(move || {
            // SAFETY: fresh STA; no COM objects cross threads.
            unsafe {
                let result = if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() {
                    let r = f(deadline);
                    CoUninitialize();
                    r
                } else {
                    Err(failure())
                };
                let _ = tx.send(result);
            }
        })
        .map_err(|_| failure())?;
    rx.recv_timeout(limit).map_err(|_| timeout())?
}

pub unsafe fn string(value: ::windows::core::Result<PWSTR>) -> Option<String> {
    let p = value.ok()?;
    if p.is_null() {
        return None;
    }
    // SAFETY: caller transfers a task-allocated shell string.
    unsafe {
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0.cast()));
        s.filter(|s| !s.trim().is_empty())
    }
}

fn enumerate(
    deadline: Instant,
    mut visit: impl FnMut(String, IShellItem, IShellItem2) -> AppResult<bool>,
) -> AppResult<()> {
    // SAFETY: all interfaces remain in this STA; Next receives one slot.
    unsafe {
        let folder: IShellItem =
            SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None).map_err(|_| failure())?;
        let iter: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems).map_err(|_| failure())?;
        loop {
            if Instant::now() >= deadline {
                return Err(timeout());
            }
            let mut slot = [None];
            iter.Next(&mut slot, None).map_err(|_| failure())?;
            let [Some(item)] = slot else { break };
            let Ok(props) = item.cast::<IShellItem2>() else { continue };
            let Some(id) = string(props.GetString(&PKEY_AppUserModel_ID)) else { continue };
            if !id.contains(['\\', '/', ':']) && visit(id, item, props)? {
                break;
            }
        }
    }
    Ok(())
}

/// What Start knows, and when it was read. Reading takes half a second, which is long for a page that has just opened.
static KNOWN: Mutex<Option<(Instant, Vec<AppInfo>)>> = Mutex::new(None);
/// At once what was known last; whatever is older than a moment is read again behind it, for the next time.
fn known() -> AppResult<Vec<AppInfo>> {
    static READING: AtomicBool = AtomicBool::new(false);
    let last = KNOWN.lock().unwrap_or_else(PoisonError::into_inner).clone();
    let Some((at, apps)) = last else { return catalog() };
    if at.elapsed() > Duration::from_secs(10) && !READING.swap(true, SeqCst) {
        std::thread::spawn(|| {
            let _ = catalog();
            READING.store(false, SeqCst);
        });
    }
    Ok(apps)
}
fn catalog() -> AppResult<Vec<AppInfo>> {
    shell(|deadline| {
        let mut apps = Vec::new();
        let mut index = Index::new();
        let mut seen = HashSet::new();
        enumerate(deadline, |id, item, props| {
            // SAFETY: successful shell calls transfer task strings.
            unsafe {
                if let Some(name) = string(item.GetDisplayName(SIGDN_NORMALDISPLAY)) {
                    if let Some(path) = string(props.GetString(&PKEY_Link_TargetParsingPath)) {
                        index
                            .entry(hash(&path))
                            .and_modify(|v| {
                                if v.as_ref() != Some(&id) {
                                    *v = None
                                }
                            })
                            .or_insert_with(|| Some(id.clone()));
                    }
                    if seen.insert(id.clone()) {
                        apps.push(AppInfo { id, name, running: false })
                    }
                }
            }
            Ok(false)
        })?;
        *IDS.write().map_err(|_| failure())? = Some(index);
        apps.sort_by_cached_key(|a| a.name.to_lowercase());
        *KNOWN.lock().unwrap_or_else(PoisonError::into_inner) = Some((Instant::now(), apps.clone()));
        Ok(apps)
    })
}

pub fn desktop_id(path: &str) -> String {
    static INIT: std::sync::Once = std::sync::Once::new();
    INIT.call_once(|| {
        if IDS.read().is_ok_and(|v| v.is_none()) {
            let _ = catalog();
        }
    });
    let key = hash(path);
    IDS.read().ok().and_then(|v| v.as_ref()?.get(&key)?.clone()).unwrap_or_else(|| {
        let id = format!("exe-{key:016x}");
        if let Ok(mut all) = LOOSE.write() {
            all.entry(id.clone()).or_insert_with(|| path.to_owned());
        }
        id
    })
}
/// Programs that Start does not know, seen since this app runs. Only for their pictures: they are never started from here.
static LOOSE: RwLock<BTreeMap<String, String>> = RwLock::new(BTreeMap::new());

pub fn list() -> AppResult<Vec<AppInfo>> {
    let mut apps = known()?;
    let running: HashSet<_> = crate::windows::list()?.into_iter().map(|w| w.app_id).collect();
    for a in &mut apps {
        a.running = running.contains(&a.id)
    }
    Ok(apps)
}

fn with_item<T: Send + 'static>(id: &str, f: impl Fn(&IShellItem) -> AppResult<T> + Send + 'static) -> AppResult<T> {
    let wanted = id.to_owned();
    shell(move |deadline| {
        // Asked for by its name it is there at once. Going through all apps takes long, and a page asks for many.
        if !wanted.contains(['\\', '/', ':']) {
            // SAFETY: a live, terminated name; the item stays in this apartment.
            let item: ::windows::core::Result<IShellItem> =
                unsafe { SHCreateItemFromParsingName(&HSTRING::from(format!("shell:AppsFolder\\{wanted}")), None) };
            if let Ok(item) = item {
                return f(&item);
            }
        }
        let mut result = None;
        enumerate(deadline, |id, item, _| {
            if id != wanted {
                return Ok(false);
            }
            // SAFETY: shell returns a task string.
            if unsafe { string(item.GetDisplayName(SIGDN_NORMALDISPLAY)) }.is_none() {
                return Ok(false);
            }
            if Instant::now() >= deadline {
                return Err(timeout());
            }
            result = Some(f(&item)?);
            Ok(true)
        })?;
        result.ok_or_else(|| AppError::new(ErrorCode::NotFound, "설치된 앱을 찾지 못했습니다."))
    })
}

/// `behind` leaves the keyboard where it is, as far as the app itself agrees.
pub fn launch(id: &str, behind: bool) -> AppResult<()> {
    with_item(id, move |item| {
        // SAFETY: PIDL comes directly from AppsFolder and lives through execution.
        unsafe {
            let pidl = SHGetIDListFromObject(item).map_err(|_| failure())?;
            let mut exec = SHELLEXECUTEINFOW {
                cbSize: size_of::<SHELLEXECUTEINFOW>() as _,
                fMask: SEE_MASK_IDLIST | SEE_MASK_FLAG_NO_UI | SEE_MASK_NOASYNC,
                lpIDList: pidl.cast(),
                nShow: if behind { SW_SHOWNOACTIVATE.0 } else { SW_SHOWNORMAL.0 },
                ..Default::default()
            };
            let r = ShellExecuteExW(&mut exec);
            CoTaskMemFree(Some(pidl.cast()));
            r.map_err(|_| AppError::internal("앱을 실행하지 못했습니다."))
        }
    })
}

pub fn reveal(path: &std::path::Path) -> AppResult<()> {
    let target = HSTRING::from(path);
    shell(move |_| {
        // SAFETY: the item list comes from the shell and is freed once after use.
        unsafe {
            let list = ILCreateFromPathW(&target);
            if list.is_null() {
                return Err(AppError::new(ErrorCode::NotFound, "파일을 찾지 못했습니다."));
            }
            let r = SHOpenFolderAndSelectItems(list, None, 0);
            ILFree(Some(list));
            r.map_err(|_| AppError::internal("탐색기에서 열지 못했습니다."))
        }
    })
}

/// The file of an app, where it has one that can be shown.
pub fn file_of(id: &str) -> Option<std::path::PathBuf> {
    if let Some(path) = LOOSE.read().ok().and_then(|all| all.get(id).cloned()) {
        return Some(path.into());
    }
    let path = with_item(id, |item| {
        // SAFETY: an interface of this thread; the shell returns a task string.
        unsafe {
            let item: IShellItem2 = item.cast().map_err(|_| failure())?;
            string(item.GetString(&PKEY_Link_TargetParsingPath)).ok_or_else(failure)
        }
    });
    path.ok().map(std::path::PathBuf::from).filter(|p| p.is_absolute() && p.exists())
}

pub fn icon(id: &str, size: u32) -> AppResult<Vec<u8>> {
    if !(1..=1024).contains(&size) {
        return Err(AppError::invalid("잘못된 아이콘 크기입니다."));
    }
    if let Some(path) = LOOSE.read().ok().and_then(|all| all.get(id).cloned()) {
        return shell(move |_| {
            // SAFETY: a terminated text, and an interface of this thread.
            let item: IShellItem =
                unsafe { SHCreateItemFromParsingName(&HSTRING::from(path), None) }.map_err(|_| failure())?;
            png(&item, size).map_err(|_| failure())
        });
    }
    with_item(id, move |item| png(item, size).map_err(|_| failure()))
}

fn png(item: &IShellItem, size: u32) -> ::windows::core::Result<Vec<u8>> {
    // SAFETY: STA-local WIC objects; release bitmap after copying and bound stream reads.
    unsafe {
        let images: IShellItemImageFactory = item.cast()?;
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let bitmap = images.GetImage(SIZE { cx: size as _, cy: size as _ }, SIIGBF_ICONONLY | SIIGBF_SCALEUP)?;
        let source = factory.CreateBitmapFromHBITMAP(bitmap, HPALETTE::default(), WICBitmapUsePremultipliedAlpha);
        let _ = DeleteObject(bitmap.into());
        let scaler = factory.CreateBitmapScaler()?;
        scaler.Initialize(&source?, size, size, WICBitmapInterpolationModeFant)?;
        let stream = SHCreateMemStream(None).ok_or(E_FAIL)?;
        let encoder = factory.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        encoder.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
        let frame = frame.ok_or(E_FAIL)?;
        frame.Initialize(None)?;
        frame.SetSize(size, size)?;
        let converted = WICConvertBitmapSource(&GUID_WICPixelFormat32bppBGRA, &scaler)?;
        let mut format = GUID_WICPixelFormat32bppBGRA;
        frame.SetPixelFormat(&mut format)?;
        frame.WriteSource(&converted, std::ptr::null())?;
        frame.Commit()?;
        encoder.Commit()?;
        stream.Seek(0, STREAM_SEEK_SET, None)?;
        let mut data = Vec::new();
        loop {
            let mut buf = [0u8; 8192];
            let mut n = 0;
            stream.Read(buf.as_mut_ptr().cast(), buf.len() as _, Some(&mut n)).ok()?;
            if n == 0 {
                break;
            }
            data.extend_from_slice(&buf[..n as usize])
        }
        Ok(data)
    }
}
