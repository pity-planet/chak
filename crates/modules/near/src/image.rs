//! The screen and the touches of a phone are served by a small image of Apple for developers, which Xcode puts on the phone on
//! a Mac. Here it is fetched once and put on through the open way. Apple signs it for this one phone and the phone checks it,
//! so that a file that somebody changed is refused. It is gone when the phone starts anew, and then it is put on again.

use idevice::http;
use idevice::services::cryptexd::{install_ddi, Cryptex1Assets};
use idevice::tss::select_cryptex_build_identity;
use std::path::Path;
use std::time::Duration;

const FROM: &str =
    "https://raw.githubusercontent.com/doronz88/DeveloperDiskImage/main/PersonalizedImages/Xcode_iOS_DDI_Cryptex";
const PARTS: [&str; 5] =
    ["Image.dmg", "Image.dmg.trustcache", "Image.dmg.cryptex_info", "Image.dmg.root_hash", "BuildManifest.plist"];
type Fault = String;

/// Local presence only. The phone verifies the signature when the image is mounted.
pub fn cached(dir: &Path) -> bool {
    PARTS.iter().all(|name| dir.join(name).metadata().is_ok_and(|m| m.is_file() && m.len() > 0))
}

/// One part of it, from the folder or, the first time, from the net.
async fn part(dir: &Path, name: &str) -> Result<Vec<u8>, Fault> {
    let at = dir.join(name);
    if let Ok(b) = std::fs::read(&at) {
        return Ok(b);
    }
    let got = tokio::time::timeout(Duration::from_secs(180), http::get(format!("{FROM}/{name}"))).await;
    let got = got.map_err(|_| format!("{name}: too slow"))?.map_err(|e| format!("{name}: {e:?}"))?;
    let whole = got.header("content-length").and_then(|n| n.parse::<usize>().ok()).is_none_or(|n| n == got.body.len());
    if got.status != 200 || !whole {
        return Err(format!("{name}: answer {} with {} bytes", got.status, got.body.len()));
    }
    // Never half a file under its own name.
    let half = dir.join(format!("{name}.part"));
    let kept = std::fs::create_dir_all(dir).and_then(|()| std::fs::write(&half, &got.body));
    kept.and_then(|()| std::fs::rename(&half, &at)).map_err(|e| format!("{name}: {:?}", e.kind()))?;
    Ok(got.body)
}
// The settings button and the first screen share temporary files and a retry path.
static DOWNLOAD: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Prefetch from settings. Personalization still needs the actual phone.
pub fn prepare(dir: &Path) -> Result<(), String> {
    let _guard = DOWNLOAD.try_lock().map_err(|_| "busy".to_owned())?;
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
    runtime.block_on(load(dir)).map(drop)
}

async fn load(dir: &Path) -> Result<Cryptex1Assets, Fault> {
    let [image, trust, info, hash, manifest] = PARTS;
    let (image, trust, info, hash, manifest) =
        tokio::try_join!(part(dir, image), part(dir, trust), part(dir, info), part(dir, hash), part(dir, manifest))?;
    let all: plist::Dictionary = plist::from_bytes(&manifest).map_err(|e| format!("manifest: {e:?}"))?;
    let own = select_cryptex_build_identity(&all).map_err(|e| format!("manifest: {e:?}"))?.clone();
    Ok(Cryptex1Assets::from_parts(image, trust, info, hash, own))
}
/// Puts it on. What the phone offers has to be asked for again afterwards.
pub async fn put(way: &mut crate::link::Way, dir: &Path) -> Result<(), Fault> {
    let _guard = DOWNLOAD.lock().await;
    let first = match load(dir).await {
        Ok(a) => way.install(&a).await,
        Err(e) => Err(e),
    };
    let Err(e) = first else { return Ok(()) };
    if matches!(e.as_str(), "locked" | "developer-off") {
        return Err(e);
    }
    // Perhaps there is a newer one for a newer phone.
    eprintln!("near: image: {e}");
    for p in PARTS {
        let _ = std::fs::remove_file(dir.join(p));
    }
    way.install(&load(dir).await?).await
}
impl crate::link::Way {
    async fn install(&mut self, a: &Cryptex1Assets) -> Result<(), Fault> {
        let (line, offers) = self.parts();
        let done = tokio::time::timeout(Duration::from_secs(120), install_ddi(line, offers, a)).await;
        done.map_err(|_| "it takes too long".to_owned())?.map(|_| ()).map_err(crate::link::device_fault)
    }
}
