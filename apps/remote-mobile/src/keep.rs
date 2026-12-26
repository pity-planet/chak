//! What the phone remembers: its own key and the computers it has been paired with.

use ol_core::{AppError, AppResult};
use ol_remote::client::Computer;
use ol_remote::Identity;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Known {
    pub computers: Vec<Computer>,
    /// The one in use, by position.
    pub current: usize,
}

pub struct Keep(PathBuf);

fn failed<E>(_: E) -> AppError {
    AppError::internal("휴대폰에 저장하지 못했습니다.")
}

/// Written beside the old file first, so a crash never leaves half of one.
fn save(file: &Path, data: &[u8]) -> AppResult<()> {
    let temp = file.with_extension("new");
    std::fs::write(&temp, data).map_err(failed)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&temp, std::fs::Permissions::from_mode(0o600)).map_err(failed)?;
    }
    std::fs::rename(&temp, file).map_err(failed)
}

impl Keep {
    pub fn open(dir: PathBuf) -> AppResult<Self> {
        std::fs::create_dir_all(&dir).map_err(failed)?;
        Ok(Self(dir))
    }

    pub fn known(&self) -> Known {
        let text = std::fs::read(self.0.join("computers.json")).unwrap_or_default();
        serde_json::from_slice(&text).unwrap_or_default()
    }
    pub fn save_known(&self, k: &Known) -> AppResult<()> {
        save(&self.0.join("computers.json"), &serde_json::to_vec(k).map_err(failed)?)
    }

    /// iOS keeps the key in the Keychain. Android and test builds keep it in the app's private folder, which other
    /// apps cannot read.
    pub fn identity(&self) -> AppResult<Identity> {
        if let Some(id) = self.load_key().as_deref().and_then(Identity::from_bytes) {
            return Ok(id);
        }
        let id = Identity::new()?;
        self.save_key(&id.to_bytes())?;
        Ok(id)
    }

    #[cfg(target_os = "ios")]
    fn load_key(&self) -> Option<Vec<u8>> {
        security_framework::passwords::get_generic_password("operating-layer-remote", "phone").ok()
    }
    #[cfg(target_os = "ios")]
    fn save_key(&self, b: &[u8]) -> AppResult<()> {
        security_framework::passwords::set_generic_password("operating-layer-remote", "phone", b).map_err(failed)
    }
    #[cfg(not(target_os = "ios"))]
    fn load_key(&self) -> Option<Vec<u8>> {
        std::fs::read(self.0.join("phone.key")).ok()
    }
    #[cfg(not(target_os = "ios"))]
    fn save_key(&self, b: &[u8]) -> AppResult<()> {
        save(&self.0.join("phone.key"), b)
    }
}
