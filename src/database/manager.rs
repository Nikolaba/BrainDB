use std::collections::HashMap;
use std::io;
use std::path::Path;

use crate::database::config::DatabaseConfig;
use crate::database::state::Database;
use crate::storage::wal;

pub struct DatabaseManager {
    pub config: DatabaseConfig,
    pub databases: HashMap<String, Database>,
    config_path: Option<String>,
}

impl DatabaseManager {
    pub fn new() -> Self {
        Self::from_config(DatabaseConfig::new(), None)
    }

    pub fn new_with_config_path(config_path: impl Into<String>) -> Self {
        Self::from_config(DatabaseConfig::new(), Some(config_path.into()))
    }

    pub fn load_or_new(config_path: &str) -> Self {
        Self::load_from_config(config_path)
            .unwrap_or_else(|_| Self::new_with_config_path(config_path.to_string()))
    }

    fn from_config(config: DatabaseConfig, config_path: Option<String>) -> Self {
        let mut databases = HashMap::new();

        let mut master_db = Database::new("master".to_string());
        master_db.wal_path = Some("./master.wal".to_string());
        databases.insert("master".to_string(), master_db);

        Self {
            config,
            databases,
            config_path,
        }
    }

    pub fn load_from_config(config_path: &str) -> io::Result<Self> {
        let config = DatabaseConfig::load_from_file(config_path)?;

        let mut databases = HashMap::new();

        for db_info in &config.databases {
            let mut db = match Database::load_from_file(&db_info.data_file) {
                Ok(mut loaded_db) => {
                    loaded_db.name = db_info.name.clone();
                    loaded_db
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    Database::new(db_info.name.clone())
                }
                Err(e) => {
                    eprintln!(
                        "[FATAL] Failed to load snapshot '{}' for database '{}': {}",
                        db_info.data_file, db_info.name, e
                    );
                    return Err(e);
                }
            };

            let wal_path = Path::new(&db_info.data_file).with_extension("wal");
            let wal_path_str = wal_path.to_string_lossy().to_string();
            db.wal_path = Some(wal_path_str.clone());

            match wal::read_wal(&wal_path_str) {
                Ok(entries) => {
                    let to_replay = wal::entries_to_replay(&entries, &db_info.name);
                    if !to_replay.is_empty() {
                        println!(
                            "[WAL] Replaying {} entries for database '{}'",
                            to_replay.len(),
                            db_info.name
                        );
                        wal::replay_wal(&mut db, &to_replay);
                    }
                }
                Err(e) => eprintln!("[WAL] Failed to read WAL for '{}': {}", db_info.name, e),
            }

            databases.insert(db_info.name.clone(), db);
        }

        Ok(Self {
            config,
            databases,
            config_path: Some(config_path.to_string()),
        })
    }

    pub fn create_database(&mut self, name: String, path: Option<String>) -> Result<(), String> {
        self.config.add_database(name.clone(), path)?;
        let mut db = Database::new(name.clone());

        if let Some(db_info) = self.config.get_database(&name) {
            let wal_path = Path::new(&db_info.data_file).with_extension("wal");
            db.wal_path = Some(wal_path.to_string_lossy().to_string());
        }

        self.databases.insert(name, db);
        Ok(())
    }

    pub fn drop_database(&mut self, name: &str) -> Result<(), String> {
        let data_file = self
            .config
            .get_database(name)
            .map(|db| db.data_file.clone());
        self.config.remove_database(name)?;
        let db_opt = self.databases.remove(name);

        if let Some(data_file) = data_file {
            let _ = std::fs::remove_file(&data_file);
            let mdb = Path::new(&data_file).with_extension("mdb");
            let _ = std::fs::remove_file(&mdb);
            let wal = Path::new(&data_file).with_extension("wal");
            let _ = std::fs::remove_file(&wal);
            let walpos = Path::new(&data_file).with_extension("walpos");
            let _ = std::fs::remove_file(&walpos);
        }

        if let Some(db) = db_opt {
            if let Some(ref wal_p) = db.wal_path {
                let _ = std::fs::remove_file(wal_p);
                let _ = std::fs::remove_file(wal::walpos_path(wal_p));
            }
        }

        Ok(())
    }

    pub fn use_database(&mut self, name: String) -> Result<(), String> {
        self.config.set_current(name)
    }

    pub fn get_current_database(&self) -> Option<&Database> {
        self.databases.get(&self.config.current_database)
    }

    pub fn get_current_database_mut(&mut self) -> Option<&mut Database> {
        self.databases.get_mut(&self.config.current_database)
    }

    pub fn save_current_database(&mut self) -> io::Result<()> {
        let current_name = self.config.current_database.clone();

        if let Some(db) = self.databases.get(&current_name) {
            if let Some(db_info) = self
                .config
                .databases
                .iter_mut()
                .find(|d| d.name == current_name)
            {
                db.save_to_file(&db_info.data_file)?;

                let size_path = Database::binary_snapshot_path(&db_info.data_file);
                if let Ok(metadata) = std::fs::metadata(&size_path) {
                    db_info.update_size(metadata.len());
                } else if let Ok(metadata) = std::fs::metadata(&db_info.data_file) {
                    db_info.update_size(metadata.len());
                }

                if let Some(ref wal_p) = db.wal_path {
                    if let Err(e) = wal::checkpoint_and_truncate(wal_p, &current_name) {
                        eprintln!(
                            "[WAL] Failed to checkpoint/truncate '{}': {}",
                            wal_p, e
                        );
                    }
                }
            }
        }

        Ok(())
    }

    pub fn save_config(&self) -> io::Result<()> {
        match &self.config_path {
            Some(config_path) => self.config.save_to_file(config_path),
            None => Ok(()),
        }
    }

    pub fn save_all(&mut self) -> io::Result<()> {
        for (name, db) in &self.databases {
            if let Some(db_info) = self.config.databases.iter_mut().find(|d| &d.name == name) {
                db.save_to_file(&db_info.data_file)?;

                let size_path = Database::binary_snapshot_path(&db_info.data_file);
                if let Ok(metadata) = std::fs::metadata(&size_path) {
                    db_info.update_size(metadata.len());
                } else if let Ok(metadata) = std::fs::metadata(&db_info.data_file) {
                    db_info.update_size(metadata.len());
                }

                if let Some(ref wal_p) = db.wal_path {
                    if let Err(e) = wal::checkpoint_and_truncate(wal_p, name) {
                        eprintln!(
                            "[WAL] Failed to checkpoint/truncate '{}': {}",
                            wal_p, e
                        );
                    }
                }
            }
        }

        self.save_config()?;
        Ok(())
    }
}
