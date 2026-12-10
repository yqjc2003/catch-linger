use crate::assets::{image_mime, LocalImage, MAX_IMAGE};
use base64::{engine::general_purpose::STANDARD, Engine};
use ring::digest::{digest, SHA256};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Debug, Serialize, Deserialize)]
pub struct ImageRef {
    pub source: String,
    pub mime: String,
    pub hash: String,
    pub size: usize,
}

fn content_hash(bytes: &[u8]) -> String {
    digest(&SHA256, bytes)
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub fn valid_hash(hash: &str) -> bool {
    hash.len() == 64
        && hash
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

impl ImageRef {
    fn validate(&self) -> Result<(), String> {
        if !valid_hash(&self.hash)
            || !(1..=MAX_IMAGE).contains(&self.size)
            || !matches!(
                self.mime.as_str(),
                "image/png" | "image/jpeg" | "image/gif" | "image/webp"
            )
        {
            return Err("图片索引无效".into());
        }
        Ok(())
    }

    fn verify(&self, bytes: &[u8]) -> Result<(), String> {
        self.validate()?;
        if bytes.len() != self.size
            || image_mime(bytes) != Some(self.mime.as_str())
            || content_hash(bytes) != self.hash
        {
            return Err(format!("图片校验失败：{}", self.hash));
        }
        Ok(())
    }

    fn path(&self, dir: &Path) -> Result<PathBuf, String> {
        self.validate()?;
        Ok(dir.join("assets").join(&self.hash[..2]).join(&self.hash))
    }

    fn cached(&self, dir: &Path) -> Result<Vec<u8>, String> {
        use std::io::Read;
        let file = fs::File::open(self.path(dir)?).map_err(|e| e.to_string())?;
        let mut bytes = Vec::with_capacity(self.size);
        file.take(self.size as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        self.verify(&bytes)?;
        Ok(bytes)
    }

    fn store(&self, dir: &Path, bytes: &[u8]) -> Result<(), String> {
        self.verify(bytes)?;
        if self.cached(dir).is_ok() {
            return Ok(());
        }
        let path = self.path(dir)?;
        let parent = path.parent().ok_or("图片目录无效")?;
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        let temp = parent.join(format!(".{}.tmp", uuid::Uuid::new_v4()));
        let result = (|| {
            let mut file = fs::File::create_new(&temp)?;
            file.write_all(bytes)?;
            file.sync_all()?;
            drop(file);
            fs::rename(&temp, &path)
        })();
        if let Err(e) = result {
            let _ = fs::remove_file(&temp);
            if self.cached(dir).is_err() {
                return Err(format!("无法保存图片：{e}"));
            }
        }
        Ok(())
    }

    pub async fn bytes(&self, dir: &Path) -> Result<Vec<u8>, String> {
        self.validate()?;
        if let Ok(bytes) = self.cached(&dir) {
            return Ok(bytes);
        }
        let baidu_first = fs::read(dir.join("image-provider")).is_ok_and(|p| p == b"baidu");
        let mut errors = Vec::new();
        for baidu in [baidu_first, !baidu_first] {
            let (name, result) = if baidu {
                ("百度网盘", crate::baidu_auth::fetch_image(dir, self).await)
            } else {
                ("WebDAV", crate::webdav::fetch_image(dir, self).await)
            };
            match result.and_then(|bytes| {
                self.store(dir, &bytes)?;
                Ok(bytes)
            }) {
                Ok(bytes) => return Ok(bytes),
                Err(e) => errors.push(format!("{name}：{e}")),
            }
        }
        Err(format!(
            "无法补齐图片 {}（{}）",
            self.hash,
            errors.join("，")
        ))
    }

    pub async fn hydrate(&self, dir: &Path) -> Result<LocalImage, String> {
        Ok(LocalImage {
            source: self.source.clone(),
            mime: self.mime.clone(),
            data: STANDARD.encode(self.bytes(dir).await?),
        })
    }
}

pub fn save(dir: &Path, source: String, mime: String, bytes: &[u8]) -> Result<ImageRef, String> {
    let image = ImageRef {
        source,
        mime,
        hash: content_hash(bytes),
        size: bytes.len(),
    };
    image.store(dir, bytes)?;
    Ok(image)
}

pub fn refs(conn: &Connection, id: Option<i64>) -> Result<Vec<ImageRef>, String> {
    let sql = if id.is_some() {
        "SELECT source,mime,hash,size FROM image_refs WHERE item_id=?1"
    } else {
        "SELECT '',mime,hash,size FROM image_refs GROUP BY hash,mime,size"
    };
    let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(rusqlite::params_from_iter(id), |r| {
            Ok(ImageRef {
                source: r.get(0)?,
                mime: r.get(1)?,
                hash: r.get(2)?,
                size: r.get(3)?,
            })
        })
        .map_err(|e| e.to_string())?;
    let mut images = Vec::new();
    for row in rows {
        let image = row.map_err(|e| e.to_string())?;
        image.validate()?;
        images.push(image);
    }
    Ok(images)
}

pub const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS image_refs (
    item_id INTEGER NOT NULL, source TEXT NOT NULL, mime TEXT NOT NULL,
    hash TEXT NOT NULL, size INTEGER NOT NULL, PRIMARY KEY(item_id,source))";

pub fn legacy(conn: &Connection) -> Result<bool, String> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('item_images') WHERE name='data')",
        [],
        |r| r.get::<_, bool>(0),
    )
    .map_err(|e| e.to_string())
}

pub fn migrate(conn: &Connection, dir: &Path) -> Result<(), String> {
    if !legacy(conn)? {
        return Ok(());
    }
    let tx = rusqlite::Transaction::new_unchecked(conn, rusqlite::TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;
    if !legacy(conn)? {
        return Ok(());
    }
    let clock: i64 = tx
        .query_row("SELECT updated_ms FROM sync_clock WHERE id=1", [], |r| {
            r.get(0)
        })
        .map_err(|e| e.to_string())?;
    tx.execute_batch(SCHEMA).map_err(|e| e.to_string())?;
    {
        let mut stmt = tx
            .prepare("SELECT item_id,source,mime,data FROM item_images")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get::<_, Vec<u8>>(3)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        for row in rows {
            let (id, source, mime, data) = row.map_err(|e| e.to_string())?;
            let image = save(dir, source, mime, &data)?;
            image.cached(dir)?;
            insert(&tx, id, &image)?;
        }
    }
    tx.execute_batch("DROP TABLE item_images")
        .map_err(|e| e.to_string())?;
    crate::initialize_sync_clock(&tx)?;
    tx.execute("UPDATE sync_clock SET updated_ms=?1 WHERE id=1", [clock])
        .map_err(|e| e.to_string())?;
    tx.commit().map_err(|e| e.to_string())?;
    conn.execute_batch("VACUUM")
        .map_err(|e| format!("图片已迁移，压实数据库失败：{e}"))
}

pub fn insert(conn: &Connection, id: i64, image: &ImageRef) -> Result<(), String> {
    conn.execute(
        "INSERT INTO image_refs(item_id,source,mime,hash,size) VALUES (?1,?2,?3,?4,?5)",
        params![id, image.source, image.mime, image.hash, image.size],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn prepare_restore(path: &Path, dir: &Path) -> Result<Connection, String> {
    let conn = Connection::open(path).map_err(|e| e.to_string())?;
    migrate(&conn, dir)?;
    refs(&conn, None)?;
    Ok(conn)
}

pub fn snapshot_refs(path: &Path) -> Result<Vec<ImageRef>, String> {
    let conn = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|e| e.to_string())?;
    refs(&conn, None)
}

// A portable backup embeds one verified copy per hash in the exported snapshot only.
pub fn pack(conn: &Connection, dir: &Path) -> Result<(), String> {
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    tx.execute_batch("CREATE TABLE backup_assets(hash TEXT PRIMARY KEY,data BLOB NOT NULL)")
        .map_err(|e| e.to_string())?;
    for image in refs(&tx, None)? {
        let bytes = tauri::async_runtime::block_on(image.bytes(dir))?;
        tx.execute(
            "INSERT INTO backup_assets VALUES (?1,?2)",
            params![image.hash, bytes],
        )
        .map_err(|e| e.to_string())?;
    }
    tx.commit().map_err(|e| e.to_string())
}

pub fn unpack(conn: &Connection, dir: &Path) -> Result<(), String> {
    for image in refs(conn, None)? {
        let bytes: Vec<u8> = conn
            .query_row(
                "SELECT data FROM backup_assets WHERE hash=?1 AND length(data)=?2",
                params![image.hash, image.size],
                |r| r.get(0),
            )
            .map_err(|_| format!("完整备份缺少图片：{}", image.hash))?;
        image.store(dir, &bytes)?;
    }
    conn.execute_batch("DROP TABLE backup_assets; VACUUM")
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn legacy_fixture() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        crate::initialize_database(&db).unwrap();
        db.execute_batch("CREATE TABLE item_images(item_id INTEGER,source TEXT,mime TEXT,data BLOB);
            INSERT INTO item_images VALUES (1,'one','image/png',x'89504e470d0a1a0a'),(2,'two','image/png',x'89504e470d0a1a0a');
            UPDATE sync_clock SET updated_ms=123").unwrap();
        db
    }

    #[test]
    fn legacy_images_deduplicate_and_portable_backup_restores_without_cloud() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let db = legacy_fixture();
        migrate(&db, &dir).unwrap();
        migrate(&db, &dir).unwrap();
        assert!(!legacy(&db).unwrap());
        assert_eq!(
            db.query_row("SELECT updated_ms FROM sync_clock", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            123
        );
        assert_eq!(refs(&db, Some(2)).unwrap()[0].source, "two");
        let images = refs(&db, None).unwrap();
        assert_eq!(images.len(), 1);
        let image = &images[0];
        let file = image.path(&dir).unwrap();
        let bytes = fs::read(&file).unwrap();
        assert_eq!(fs::read_dir(file.parent().unwrap()).unwrap().count(), 1);
        let html =
            crate::markdown::render_refs("![alt](one)", &refs(&db, Some(1)).unwrap()).unwrap();
        assert!(html.contains(&format!("pagehub-image:{}", image.hash)));
        pack(&db, &dir).unwrap();
        assert_eq!(
            db.query_row("SELECT count(*) FROM backup_assets", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            1
        );
        fs::remove_file(&file).unwrap();
        unpack(&db, &dir).unwrap();
        assert_eq!(image.cached(&dir).unwrap(), bytes);
        fs::write(&file, b"damaged!").unwrap();
        assert!(pack(&db, &dir).is_err());
        assert!(db.prepare("SELECT * FROM backup_assets").is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn corrupt_migration_and_incomplete_archive_leave_recoverable_input() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let db = legacy_fixture();
        db.execute("UPDATE item_images SET data=x'ffff' WHERE item_id=2", [])
            .unwrap();
        assert!(migrate(&db, &dir).is_err());
        assert!(legacy(&db).unwrap());
        assert_eq!(
            db.query_row("SELECT count(*) FROM item_images", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            2
        );
        assert!(refs(&db, None).unwrap().is_empty());
        db.execute("DELETE FROM item_images WHERE item_id=2", [])
            .unwrap();
        migrate(&db, &dir).unwrap();
        db.execute_batch("CREATE TABLE backup_assets(hash TEXT,data BLOB)")
            .unwrap();
        assert!(unpack(&db, &dir).is_err());
        db.execute(
            "INSERT INTO backup_assets SELECT hash,zeroblob(size) FROM image_refs",
            [],
        )
        .unwrap();
        assert!(unpack(&db, &dir).is_err());
        assert!(db.prepare("SELECT * FROM backup_assets").is_ok());
        assert!(!valid_hash("../assets"));
        fs::remove_dir_all(dir).unwrap();
    }
}
