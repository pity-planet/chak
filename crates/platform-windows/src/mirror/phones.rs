//! A separate credential for each phone. Publish the index only after its entry exists.
use super::{vault, Keys, SecretVault, KEYS};
use ol_core::{AppError, AppResult};
use sha2::{Digest, Sha256};
use std::sync::Mutex;

const INDEX: &str = "near.phones";
static UPDATE: Mutex<()> = Mutex::new(());
#[derive(Clone, PartialEq, Eq, Debug)]
struct Entry {
    slot: String,
    usb: String,
    label: String,
}
fn bad() -> AppError {
    AppError::internal("아이폰 페어링 정보를 읽을 수 없습니다.")
}
fn fingerprint(id: &str) -> String {
    let normalized = id.replace('-', "").to_ascii_lowercase();
    Sha256::digest(normalized.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}
fn encode(list: &[Entry]) -> Vec<u8> {
    list.iter().map(|e| format!("{}\t{}\t{}\n", e.slot, e.usb, e.label)).collect::<String>().into_bytes()
}
fn decode(raw: &[u8]) -> AppResult<Vec<Entry>> {
    let mut list = Vec::new();
    for row in std::str::from_utf8(raw).map_err(|_| bad())?.lines() {
        let mut parts = row.split('\t');
        let slot = parts.next().ok_or_else(bad)?;
        let usb = parts.next().ok_or_else(bad)?;
        let label = parts.next().ok_or_else(bad)?;
        if parts.next().is_some()
            || !(slot == KEYS || (slot.len() == 64 && slot.bytes().all(|c| c.is_ascii_hexdigit())))
            || (!usb.is_empty() && (usb.len() != 64 || !usb.bytes().all(|c| c.is_ascii_hexdigit())))
        {
            return Err(bad());
        }
        list.push(Entry { slot: slot.into(), usb: usb.into(), label: label.into() });
    }
    if list.is_empty() {
        return Err(bad());
    }
    Ok(list)
}
fn list(v: &impl SecretVault) -> AppResult<Vec<Entry>> {
    if let Some(b) = v.get(INDEX)? {
        return decode(&b);
    }
    if let Some(b) = v.get(KEYS)? {
        let old = Keys::from_bytes(&b).ok_or_else(bad)?;
        if old.paired() {
            return Ok(vec![Entry { slot: KEYS.into(), usb: String::new(), label: "iPhone".into() }]);
        }
    }
    Ok(Vec::new())
}
fn account(slot: &str) -> String {
    if slot == KEYS {
        KEYS.into()
    } else {
        format!("near.{slot}")
    }
}
pub fn keys() -> AppResult<Option<Keys>> {
    current(&vault())
}
fn current(v: &impl SecretVault) -> AppResult<Option<Keys>> {
    let slot = list(v)?.into_iter().next().map_or_else(|| KEYS.into(), |e| account(&e.slot));
    v.get(&slot)?.map(|b| Keys::from_bytes(&b).ok_or_else(bad)).transpose()
}
pub fn phones() -> AppResult<Vec<(String, String)>> {
    Ok(list(&vault())?.into_iter().map(|e| (e.slot, e.label)).collect())
}
pub fn known(id: &str) -> bool {
    let hash = fingerprint(id);
    list(&vault()).map_or(true, |all| all.iter().any(|e| e.usb == hash))
}
fn promote(all: &mut Vec<Entry>, slot: &str) -> AppResult<()> {
    let pos = all.iter().position(|e| e.slot == slot).ok_or_else(bad)?;
    let entry = all.remove(pos);
    all.insert(0, entry);
    Ok(())
}
pub fn choose_phone(slot: &str) -> AppResult<()> {
    let _lock = UPDATE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    select(&vault(), slot)
}
fn select(v: &impl SecretVault, slot: &str) -> AppResult<()> {
    let mut all = list(v)?;
    promote(&mut all, slot)?;
    if !v.get(&account(slot))?.and_then(|b| Keys::from_bytes(&b)).is_some_and(|k| k.paired()) {
        return Err(bad());
    }
    v.set(INDEX, &encode(&all))
}
pub fn keep(k: &Keys) -> AppResult<()> {
    remember(k, "iPhone", "")
}
pub fn remember(k: &Keys, label: &str, usb: &str) -> AppResult<()> {
    let _lock = UPDATE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    store(&vault(), k, label, usb)
}
fn store(v: &impl SecretVault, k: &Keys, label: &str, usb: &str) -> AppResult<()> {
    let mut all = list(v)?;
    let peer = k.file().alt_irk().ok_or_else(bad)?;
    let mut usb = if usb.is_empty() { String::new() } else { fingerprint(usb) };
    let mut slot = fingerprint(k.file().identifier());
    for e in &all {
        let prior = v.get(&account(&e.slot))?.and_then(|b| Keys::from_bytes(&b)).ok_or_else(bad)?;
        if prior.file().alt_irk() == Some(peer) || (!usb.is_empty() && e.usb == usb) {
            if usb.is_empty() {
                usb.clone_from(&e.usb)
            }
            slot = e.slot.clone();
            break;
        }
    }
    let label: String = label.chars().filter(|c| !c.is_control()).take(32).collect();
    let label = if label.trim().is_empty() { "iPhone".to_string() } else { label };
    let entry = Entry { slot: slot.clone(), usb, label };
    if let Some(existing) = all.iter_mut().find(|e| e.slot == slot) {
        *existing = entry;
    } else {
        all.push(entry);
    }
    let index = encode(&all);
    if index.len() > 2560 {
        return Err(AppError::internal("아이폰 목록을 저장할 공간이 부족합니다."));
    }
    let target = account(&slot);
    let previous = v.get(&target)?;
    v.set(&target, &k.to_bytes())?;
    if let Err(e) = v.set(INDEX, &index) {
        // Only remove a new unpublished record. Never delete the previous credential.
        if let Some(old) = previous {
            v.set(&target, &old)?;
        } else {
            v.delete(&target)?;
        }
        return Err(e);
    }
    Ok(())
}

#[test]
fn phone_order_and_legacy() {
    let old = Entry { slot: KEYS.into(), usb: String::new(), label: "iPhone".into() };
    let new = Entry { slot: fingerprint("host"), usb: fingerprint("AB-CD"), label: "아이폰".into() };
    let mut all = decode(&encode(&[new.clone(), old.clone()])).unwrap();
    assert_eq!(decode(&encode(std::slice::from_ref(&old))).unwrap().len(), 1);
    assert_eq!(decode(&encode(&all)).unwrap()[0].slot, new.slot);
    assert_eq!(new.usb, fingerprint("abcd"));
    assert!(promote(&mut all, "absent").is_err());
    promote(&mut all, KEYS).unwrap();
    assert_eq!(all, [old, new]);
    assert!(decode(b"invalid").is_err());
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    #[derive(Default)]
    struct Memory(Mutex<HashMap<String, Vec<u8>>>);
    impl SecretVault for Memory {
        fn get(&self, key: &str) -> AppResult<Option<Vec<u8>>> {
            Ok(self.0.lock().unwrap().get(key).cloned())
        }
        fn set(&self, key: &str, b: &[u8]) -> AppResult<()> {
            self.0.lock().unwrap().insert(key.into(), b.to_vec());
            Ok(())
        }
        fn delete(&self, key: &str) -> AppResult<()> {
            self.0.lock().unwrap().remove(key);
            Ok(())
        }
    }
    fn synthetic(i: u8) -> Keys {
        let k = Keys::new("test");
        let mut file = k.file().clone();
        file.alt_irk = Some(vec![i; 16]);
        let mut bytes = k.to_bytes();
        bytes.truncate(16);
        bytes.extend(file.to_bytes());
        Keys::from_bytes(&bytes).unwrap()
    }
    #[test]
    fn old_and_new_keys_survive_selection() {
        let v = Memory::default();
        let first = synthetic(1);
        let second = synthetic(2);
        v.set(KEYS, &first.to_bytes()).unwrap();
        assert_eq!(current(&v).unwrap().unwrap().file().identifier(), first.file().identifier());
        store(&v, &second, "same", "id-2").unwrap();
        let entries = list(&v).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].slot, KEYS);
        select(&v, &entries[1].slot).unwrap();
        store(&v, &first, "same", "id-1").unwrap();
        assert_eq!(current(&v).unwrap().unwrap().file().identifier(), second.file().identifier());
        assert_eq!(list(&v).unwrap().len(), 2);
        select(&v, KEYS).unwrap();
        assert_eq!(current(&v).unwrap().unwrap().file().identifier(), first.file().identifier());
    }
}
