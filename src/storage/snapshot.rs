use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Write};
use std::path::Path;

use crate::database::state::Database;

impl Database {
    pub fn save_to_file(&self, path: &str) -> io::Result<()> {
        let path = Path::new(path);
        let tmp_path = path.with_extension("tmp");

        {
            let file = File::create(&tmp_path)?;
            let mut writer = BufWriter::new(file);
            serde_json::to_writer(&mut writer, self)?;
            writer.flush()?;
            writer.get_ref().sync_all()?;
        }

        // On Windows, rename over an existing file can fail — remove first.
        if path.exists() {
            fs::remove_file(path)?;
        }
        fs::rename(&tmp_path, path)?;
        Ok(())
    }

    pub fn load_from_file(path: &str) -> io::Result<Self> {
        let file = File::open(path)?;
        let reader = BufReader::new(file);
        let mut db: Self = serde_json::from_reader(reader)?;
        db.rebuild_runtime_indexes();
        Ok(db)
    }
}
