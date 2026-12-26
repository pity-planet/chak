use ol_core::{vault::SecretVault, AppError, AppResult};
use security_framework::passwords::{delete_generic_password, get_generic_password, set_generic_password};

const ERR_SEC_ITEM_NOT_FOUND: i32 = -25300;

/// Generic passwords in the login keychain under one service name.
pub struct KeychainVault {
    service: String,
}

impl KeychainVault {
    pub fn new(service: impl Into<String>) -> Self {
        Self { service: service.into() }
    }
}

fn fail(e: security_framework::base::Error) -> AppError {
    AppError::internal(format!("키체인에 접근하지 못했습니다 ({}).", e.code()))
}

impl SecretVault for KeychainVault {
    fn set(&self, account: &str, secret: &[u8]) -> AppResult<()> {
        set_generic_password(&self.service, account, secret).map_err(fail)
    }
    fn get(&self, account: &str) -> AppResult<Option<Vec<u8>>> {
        match get_generic_password(&self.service, account) {
            Ok(v) => Ok(Some(v)),
            Err(e) if e.code() == ERR_SEC_ITEM_NOT_FOUND => Ok(None),
            Err(e) => Err(fail(e)),
        }
    }
    fn delete(&self, account: &str) -> AppResult<()> {
        match delete_generic_password(&self.service, account) {
            Err(e) if e.code() != ERR_SEC_ITEM_NOT_FOUND => Err(fail(e)),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Uses the real login keychain with a unique service name and removes the item afterwards.
    #[test]
    fn keychain_round_trip() {
        let v = KeychainVault::new(format!("operating-layer-test-{}", std::process::id()));
        assert_eq!(v.get("a").unwrap(), None);
        v.set("a", b"one").unwrap();
        v.set("a", b"two").unwrap();
        let read = v.get("a");
        v.delete("a").unwrap();
        assert_eq!(read.unwrap().as_deref(), Some(&b"two"[..]));
        assert_eq!(v.get("a").unwrap(), None);
        v.delete("a").unwrap();
    }
}
