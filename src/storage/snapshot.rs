use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

use crate::database::state::Database;

const BINARY_MAGIC: &[u8; 8] = b"BRAINMDB";

impl Database {
    /// New binary snapshots use `.mdb`; legacy JSON lives in `.mdf`.
    pub fn binary_snapshot_path(path: &str) -> PathBuf {
        Path::new(path).with_extension("mdb")
    }

    pub fn save_to_file(&self, path: &str) -> io::Result<()> {
        let bin_path = Self::binary_snapshot_path(path);
        let tmp_path = bin_path.with_extension("mdb.tmp");

        let encoded = bincode::serialize(self)
            .map_err(|e| io::Error::new(io::ErrorKind::Other, e))?;
        let compressed = zstd::encode_all(&encoded[..], 3)
            .map_err(|e| io::Error::new(io::ErrorKind::Other, e))?;

        {
            let file = File::create(&tmp_path)?;
            let mut writer = BufWriter::new(file);
            writer.write_all(BINARY_MAGIC)?;
            writer.write_all(&compressed)?;
            writer.flush()?;
            writer.get_ref().sync_all()?;
        }

        if bin_path.exists() {
            fs::remove_file(&bin_path)?;
        }
        fs::rename(&tmp_path, &bin_path)?;
        Ok(())
    }

    pub fn load_from_file(path: &str) -> io::Result<Self> {
        let bin_path = Self::binary_snapshot_path(path);
        if bin_path.exists() {
            return Self::load_binary(&bin_path);
        }

        let json_path = Path::new(path);
        if json_path.exists() {
            return Self::load_json(json_path);
        }

        Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("snapshot not found: {} / {}", bin_path.display(), path),
        ))
    }

    fn load_binary(path: &Path) -> io::Result<Self> {
        let file = File::open(path)?;
        let mut reader = BufReader::new(file);
        let mut magic = [0u8; 8];
        reader.read_exact(&mut magic)?;
        if &magic != BINARY_MAGIC {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid binary snapshot magic",
            ));
        }

        let mut compressed = Vec::new();
        reader.read_to_end(&mut compressed)?;
        let encoded = zstd::decode_all(&compressed[..])
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        let mut db: Self = bincode::deserialize(&encoded)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        db.rebuild_runtime_indexes();
        Ok(db)
    }

    fn load_json(path: &Path) -> io::Result<Self> {
        let file = File::open(path)?;
        let reader = BufReader::new(file);
        let mut db: Self = serde_json::from_reader(reader)?;
        db.rebuild_runtime_indexes();
        Ok(db)
    }
}
