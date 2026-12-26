use ol_core::{vault::SecretVault, AppError, AppResult};
use windows::core::{HSTRING, PWSTR};
use windows::Win32::Foundation::ERROR_NOT_FOUND;
use windows::Win32::Security::Credentials::{
    CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC,
};

/// Generic credentials in Windows Credential Manager.
pub struct CredentialVault {
    service: String,
}

impl CredentialVault {
    pub fn new(service: impl Into<String>) -> Self {
        Self { service: service.into() }
    }
    fn target(&self, account: &str) -> HSTRING {
        HSTRING::from(format!("{}/{account}", self.service))
    }
}

fn fail(e: windows::core::Error) -> AppError {
    AppError::internal(format!("Windows 자격 증명 관리자에 접근하지 못했습니다 ({:#x}).", e.code().0))
}
fn missing(e: &windows::core::Error) -> bool {
    e.code() == ERROR_NOT_FOUND.to_hresult()
}

impl SecretVault for CredentialVault {
    fn set(&self, account: &str, secret: &[u8]) -> AppResult<()> {
        let target = self.target(account);
        let mut blob = secret.to_vec();
        let cred = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: PWSTR(target.as_ptr().cast_mut()),
            CredentialBlobSize: u32::try_from(blob.len()).map_err(|_| AppError::invalid("값이 너무 깁니다."))?,
            CredentialBlob: blob.as_mut_ptr(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            ..Default::default()
        };
        // SAFETY: `cred` points at `target` and `blob`, both alive for the call; the API only reads them.
        unsafe { CredWriteW(&cred, 0) }.map_err(fail)
    }

    fn get(&self, account: &str) -> AppResult<Option<Vec<u8>>> {
        let mut out: *mut CREDENTIALW = std::ptr::null_mut();
        // SAFETY: on success `out` is an allocation that is read once and then released with CredFree.
        unsafe {
            match CredReadW(&self.target(account), CRED_TYPE_GENERIC, None, &mut out) {
                Err(e) if missing(&e) => Ok(None),
                Err(e) => Err(fail(e)),
                Ok(()) => {
                    let c = &*out;
                    let value = if c.CredentialBlobSize == 0 {
                        Vec::new()
                    } else {
                        std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize).to_vec()
                    };
                    CredFree(out.cast());
                    Ok(Some(value))
                }
            }
        }
    }

    fn delete(&self, account: &str) -> AppResult<()> {
        // SAFETY: the target string outlives the call.
        match unsafe { CredDeleteW(&self.target(account), CRED_TYPE_GENERIC, None) } {
            Err(e) if !missing(&e) => Err(fail(e)),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credential_round_trip() -> AppResult<()> {
        let v = CredentialVault::new(format!("operating-layer-test-{}", std::process::id()));
        v.set("a", b"two")?;
        let read = v.get("a");
        v.delete("a")?;
        assert_eq!(read?.as_deref(), Some(&b"two"[..]));
        assert_eq!(v.get("a")?, None);
        Ok(())
    }
}
