use super::*;
use std::io::Write;
use std::time::SystemTime;
/// Dedicated directory. Only atlas-<digest>.jpg entries are managed.
pub struct Cache {
    dir: PathBuf,
    max: u64,
}
impl Cache {
    pub fn open(dir: &Path, max_bytes: u64) -> AppResult<Self> {
        fs::create_dir_all(dir).map_err(io)?;
        if !dir.symlink_metadata().map_err(io)?.is_dir() {
            return Err(AppError::invalid("미리보기를 저장할 폴더를 열 수 없습니다."));
        }
        let c = Self { dir: dir.canonicalize().map_err(io)?, max: max_bytes };
        c.trim(0)?;
        Ok(c)
    }
    fn safe(&self) -> AppResult<()> {
        if self.dir.canonicalize().map_err(io)? != self.dir {
            return Err(AppError::invalid("미리보기 폴더의 위치가 바뀌었습니다."));
        }
        Ok(())
    }
    fn path(&self, id: &str, s: &Seen, side: u32) -> PathBuf {
        let key =
            Sha256::digest(format!("{}:{}:{}:{}:{}:{}", id.len(), id, s.size, s.modified_unix, s.sha256_head, side));
        self.dir.join(format!("atlas-{}.jpg", hex(&key)))
    }
    fn trim(&self, reserve: u64) -> AppResult<()> {
        self.safe()?;
        let mut files = vec![];
        let mut total = reserve;
        for e in self.dir.read_dir().map_err(io)? {
            let e = e.map_err(io)?;
            let name = e.file_name();
            let Some(key) = name.to_str().and_then(|v| v.strip_prefix("atlas-")).and_then(|v| v.strip_suffix(".jpg"))
            else {
                continue;
            };
            if key.len() != 64 || !key.bytes().all(|b| b.is_ascii_hexdigit()) || !e.file_type().map_err(io)?.is_file() {
                continue;
            }
            let m = e.metadata().map_err(io)?;
            total = total.saturating_add(m.len());
            files.push((m.modified().map_err(io)?, e.path(), m.len()));
        }
        files.sort();
        for (_, p, size) in files {
            if total <= self.max {
                break;
            }
            self.safe()?;
            fs::remove_file(p).map_err(io)?;
            total -= size
        }
        Ok(())
    }
    pub fn get(&self, id: &str, s: &Seen, side: u32) -> Option<Vec<u8>> {
        self.safe().ok()?;
        let p = self.path(id, s, side);
        let m = p.symlink_metadata().ok()?;
        if !m.is_file() || m.len() > self.max.min(256 << 20) {
            return None;
        }
        let data = fs::read(&p).ok()?;
        preview::jpeg(&data).ok()?;
        if let Ok(file) = File::options().write(true).open(p) {
            let _ = file.set_modified(SystemTime::now());
        }
        Some(data)
    }
    pub fn put(&mut self, id: &str, s: &Seen, side: u32, data: &[u8]) -> AppResult<()> {
        if data.len() as u64 > self.max {
            return Ok(());
        }
        preview::jpeg(data)?;
        self.safe()?;
        let p = self.path(id, s, side);
        if p.symlink_metadata().is_ok_and(|m| m.is_file()) {
            fs::remove_file(&p).map_err(io)?
        }
        self.trim(data.len() as u64)?;
        let mut file = File::create_new(&p).map_err(io)?;
        file.write_all(data).map_err(io)
    }
}
