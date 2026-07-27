use crate::core::value::Value;
use crate::database::state::Database;
use crate::storage::wal::WalEntry;
use crate::vector::model::{VectorCollection, VectorEntry};
use crate::vector::similarity::cosine_similarity;

impl Database {
    pub fn create_vector_collection(
        &mut self,
        name: String,
        dimension: usize,
    ) -> Result<(), String> {
        self.wal_append(&WalEntry::CreateVector {
            database: self.name.clone(),
            name: name.clone(),
            dimension,
        });
        self.create_vector_collection_no_wal(name, dimension)
    }

    pub fn create_vector_collection_no_wal(
        &mut self,
        name: String,
        dimension: usize,
    ) -> Result<(), String> {
        if self.vectors.contains_key(&name) {
            return Err(format!("Vector collection '{}' already exists", name));
        }
        self.vectors
            .insert(name.clone(), VectorCollection::new(name, dimension));
        Ok(())
    }

    pub fn insert_vector(
        &mut self,
        collection_name: &str,
        table_ref: Option<String>,
        row_id: Option<Value>,
        vector: Vec<f32>,
    ) -> Result<(), String> {
        self.wal_append(&WalEntry::InsertVector {
            database: self.name.clone(),
            collection_name: collection_name.to_string(),
            table_ref: table_ref.clone(),
            row_id: row_id.clone(),
            vector: vector.clone(),
        });
        self.insert_vector_no_wal(collection_name, table_ref, row_id, vector)
    }

    pub fn insert_vector_no_wal(
        &mut self,
        collection_name: &str,
        table_ref: Option<String>,
        row_id: Option<Value>,
        vector: Vec<f32>,
    ) -> Result<(), String> {
        if let (Some(ref table), Some(ref id)) = (&table_ref, &row_id) {
            self.validate_foreign_key(table, id)?;
        }

        let collection = self
            .vectors
            .get_mut(collection_name)
            .ok_or_else(|| format!("Vector collection '{}' not found", collection_name))?;

        if vector.len() != collection.dimension {
            return Err(format!(
                "Vector dimension mismatch: expected {}, got {}",
                collection.dimension,
                vector.len()
            ));
        }

        let entry = VectorEntry {
            table_ref,
            row_id,
            vector,
            metadata: std::collections::HashMap::new(),
        };

        collection.entries.push(entry);
        Ok(())
    }

    pub fn get_vector_collection(&self, name: &str) -> Result<&VectorCollection, String> {
        self.vectors
            .get(name)
            .ok_or_else(|| format!("Vector collection '{}' not found", name))
    }

    pub fn find_similar_vectors(
        &self,
        collection_name: &str,
        target_vector: &[f32],
        limit: Option<usize>,
    ) -> Result<Vec<(f32, &VectorEntry)>, String> {
        let collection = self.get_vector_collection(collection_name)?;

        if collection.dimension != target_vector.len() {
            return Err(format!(
                "Dimension mismatch: collection has {}, target has {}",
                collection.dimension,
                target_vector.len()
            ));
        }

        let mut results: Vec<(f32, &VectorEntry)> = collection
            .entries
            .iter()
            .map(|entry| (cosine_similarity(&entry.vector, target_vector), entry))
            .collect();

        results.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));

        if let Some(l) = limit {
            results.truncate(l);
        }

        Ok(results)
    }
}
