//! The files of the phone that its own app for files shows as being on it. They are written and read there directly, piece by
//! piece, so that also a long film needs no room here.

use idevice::xpc::{Dictionary, XPCObject};
use idevice::{ReadWrite, RemoteXpcClient, RsdService};
use std::borrow::Cow;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The place that is called "On My iPhone" there.
const GROUP: &str = "group.com.apple.FileProvider.LocalStorage";
const ROOT: &str = "File Provider Storage";
/// Where everything from here comes to lie.
pub const FOLDER: &str = "Chak";
const PIECE: usize = 512 * 1024;
type Fault = String;

pub struct Files {
    line: RemoteXpcClient<Box<dyn ReadWrite>>,
    session: String,
}
impl RsdService for Files {
    fn rsd_service_name() -> Cow<'static, str> {
        "com.apple.coredevice.fileservice.control".into()
    }
    async fn from_stream(stream: Box<dyn ReadWrite>) -> Result<Self, idevice::IdeviceError> {
        let mut line = RemoteXpcClient::new(stream).await?;
        line.do_handshake().await?;
        Ok(Self { line, session: String::new() })
    }
}
fn text(s: &str) -> XPCObject {
    XPCObject::String(s.to_owned())
}
fn number(v: &plist::Value) -> Option<i64> {
    v.as_signed_integer().or_else(|| v.as_unsigned_integer().and_then(|n| i64::try_from(n).ok()))
}
impl Files {
    async fn ask(&mut self, all: Vec<(&str, XPCObject)>) -> Result<plist::Dictionary, Fault> {
        let mut d = Dictionary::new();
        for (k, v) in all {
            d.insert(k.to_owned(), v);
        }
        self.line.send_object(XPCObject::Dictionary(d), true).await.map_err(|e| format!("files: {e:?}"))?;
        let got = tokio::time::timeout(Duration::from_secs(20), self.line.recv_any()).await;
        let got = got.map_err(|_| "files: no answer")?.map_err(|e| format!("files: {e:?}"))?;
        let d = got.into_dictionary().ok_or("files: no answer that is one")?;
        if d.contains_key("EncodedError") {
            let why = d.get("LocalizedDescription").and_then(|v| v.as_string()).unwrap_or("refused");
            return Err(format!("files: {why}"));
        }
        Ok(d)
    }
    async fn act(&mut self, what: &str, mut more: Vec<(&str, XPCObject)>) -> Result<plist::Dictionary, Fault> {
        more.push(("Cmd", text("FileSystemOperation")));
        more.push(("OperationType", text(what)));
        let session = text(&self.session);
        more.push(("SessionID", session));
        self.ask(more).await
    }
    pub async fn begin(&mut self) -> Result<(), Fault> {
        let r = self
            .ask(vec![
                ("Cmd", text("CreateSession")),
                ("Domain", XPCObject::UInt64(2)),
                ("Identifier", text(GROUP)),
                ("Session", text("")),
                ("User", text("mobile")),
            ])
            .await?;
        self.session = r.get("NewSessionID").and_then(|v| v.as_string()).ok_or("files: no session")?.to_owned();
        Ok(())
    }
    pub async fn list(&mut self, at: &str) -> Result<Vec<String>, Fault> {
        let id = crate::link::number().to_string();
        let session = text(&self.session);
        let r = self
            .ask(vec![
                ("Cmd", text("RetrieveDirectoryList")),
                ("MessageUUID", text(&id)),
                ("Path", text(at)),
                ("SessionID", session),
            ])
            .await?;
        let all = r.get("FileList").and_then(|v| v.as_array()).ok_or("files: no list")?;
        Ok(all.iter().filter_map(|v| v.as_string().map(str::to_owned)).collect())
    }
    async fn open(&mut self, at: &str, flags: i64) -> Result<i64, Fault> {
        let more = vec![("Path", text(at)), ("Flags", XPCObject::Int64(flags)), ("Mode", XPCObject::UInt64(0o644))];
        let r = self.act("OpenFile", more).await?;
        r.get("FileDescriptor").and_then(number).ok_or_else(|| "files: not opened".into())
    }
    async fn close(&mut self, f: i64) {
        let _ = self.act("CloseFile", vec![("FileDescriptor", XPCObject::Int64(f))]).await;
    }
    /// Into the folder of this app there, under a name that is free. Says that name.
    pub async fn put(&mut self, from: &Path) -> Result<String, Fault> {
        let folder = format!("{ROOT}/{FOLDER}");
        // It may be there already.
        let _ = self.act("CreateDirectory", vec![("Path", text(&folder))]).await;
        let there = self.list(&folder).await.unwrap_or_default();
        let name = free(&from.file_name().unwrap_or_default().to_string_lossy(), &there);
        let mut file = std::fs::File::open(from).map_err(|e| format!("files: {:?}", e.kind()))?;
        let at = format!("{folder}/{name}");
        // To write, to make it, and never over another one, in the numbers of that system.
        let f = self.open(&at, 0x0001 | 0x0200 | 0x0800).await?;
        let r = async {
            let (mut piece, mut done) = (vec![0u8; PIECE], 0u64);
            loop {
                let n = file.read(&mut piece).map_err(|e| format!("files: {:?}", e.kind()))?;
                if n == 0 {
                    return Ok(());
                }
                let more = vec![
                    ("FileDescriptor", XPCObject::Int64(f)),
                    ("Offset", XPCObject::UInt64(done)),
                    ("FileData", XPCObject::Data(piece[..n].to_vec())),
                ];
                self.act("WriteFile", more).await?;
                done += n as u64;
            }
        }
        .await;
        self.close(f).await;
        if r.is_err() {
            // Half a file is none.
            let _ = self.act("RemoveFile", vec![("Path", text(&at))]).await;
        }
        r.map(|()| name)
    }
    /// From the folder of this app there into this one here.
    pub async fn get(&mut self, name: &str, into: &Path) -> Result<PathBuf, Fault> {
        let f = self.open(&format!("{ROOT}/{FOLDER}/{name}"), 0).await?;
        let to = (0..1000)
            .map(|n| into.join(numbered(name, n)))
            .find(|p| !p.exists())
            .ok_or("files: no name is free here")?;
        let half = to.with_extension("part");
        let r = async {
            let mut out = std::fs::File::create(&half).map_err(|e| format!("files: {:?}", e.kind()))?;
            let mut done = 0u64;
            loop {
                let more = vec![
                    ("FileDescriptor", XPCObject::Int64(f)),
                    ("Offset", XPCObject::UInt64(done)),
                    ("Length", XPCObject::Int64(PIECE as i64)),
                ];
                let r = self.act("ReadFile", more).await?;
                let piece = r.get("FileData").and_then(|v| v.as_data()).unwrap_or_default();
                if piece.is_empty() {
                    return Ok(());
                }
                out.write_all(piece).map_err(|e| format!("files: {:?}", e.kind()))?;
                done += piece.len() as u64;
            }
        }
        .await;
        self.close(f).await;
        let r = r.and_then(|()| std::fs::rename(&half, &to).map_err(|e| format!("files: {:?}", e.kind())));
        if r.is_err() {
            let _ = std::fs::remove_file(&half);
        }
        r.map(|()| to)
    }
    /// What lies in that folder there.
    pub async fn there(&mut self) -> Vec<String> {
        self.list(&format!("{ROOT}/{FOLDER}")).await.unwrap_or_default()
    }
}
fn numbered(name: &str, n: usize) -> String {
    match (n, name.rsplit_once('.').filter(|(a, _)| !a.is_empty())) {
        (0, _) => name.to_owned(),
        (n, Some((a, b))) => format!("{a} {}.{b}", n + 1),
        (n, None) => format!("{name} {}", n + 1),
    }
}
fn free(name: &str, there: &[String]) -> String {
    (0..).map(|n| numbered(name, n)).find(|n| !there.contains(n)).unwrap_or_default()
}
/// Only looks whether it goes, with a file made for that.
pub fn probe(keys: &crate::pair::Keys, dir: &Path) {
    let Ok(rt) = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build() else { return };
    let r: Result<(), Fault> = rt.block_on(async {
        let to = crate::link::find(keys, Duration::from_secs(10)).await.ok_or("not found")?;
        let mut way = crate::link::Way::ready(keys, to, dir).await?;
        let mut f: Files = way.service().await?;
        f.begin().await?;
        eprintln!("near: the place opens, {} things at its top", f.list(".").await?.len());
        eprintln!("near: {} things on it", f.list(ROOT).await.map(|l| l.len() as i64).unwrap_or(-1));
        let own = std::env::temp_dir().join("chak-trial.txt");
        let what = vec![b'c'; 3 << 20];
        std::fs::write(&own, &what).map_err(|e| e.to_string())?;
        let t = std::time::Instant::now();
        let name = f.put(&own).await?;
        eprintln!("near: 3 MB there in {} ms as {name}", t.elapsed().as_millis());
        let t = std::time::Instant::now();
        let back = f.get(&name, &std::env::temp_dir()).await?;
        let same = std::fs::read(&back).is_ok_and(|b| b == what);
        eprintln!("near: and back in {} ms, the same: {same}", t.elapsed().as_millis());
        let gone = f.act("RemoveFile", vec![("Path", text(&format!("{ROOT}/{FOLDER}/{name}")))]).await.is_ok();
        let _ = (std::fs::remove_file(&own), std::fs::remove_file(&back));
        eprintln!("near: taken away again: {gone}");
        Ok(())
    });
    if let Err(e) = r {
        eprintln!("near: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_name_that_is_taken_gets_a_number() {
        let there = ["a.txt".to_owned(), "a 2.txt".to_owned(), "b".to_owned()];
        assert_eq!(free("a.txt", &there), "a 3.txt");
        assert_eq!((free("b", &there), free("c.d", &there)), ("b 2".to_owned(), "c.d".to_owned()));
        assert_eq!(numbered(".hidden", 1), ".hidden 2");
    }
}
