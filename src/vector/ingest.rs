use base64::Engine;

use crate::core::value::DataType;
use crate::database::state::Database;

impl Database {
    fn process_image_file(
        &self,
        file_path: &str,
        storage_path: &str,
    ) -> Result<(String, String), String> {
        use std::fs;
        use std::path::Path;

        let image_data = fs::read(file_path)
            .map_err(|e| format!("Failed to read image file '{}': {}", file_path, e))?;

        let base64_data = base64::engine::general_purpose::STANDARD.encode(&image_data);

        fs::create_dir_all(storage_path).map_err(|e| {
            format!(
                "Failed to create storage directory '{}': {}",
                storage_path, e
            )
        })?;

        let original_filename = Path::new(file_path)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("image.dat");

        let timestamp = chrono::Utc::now().timestamp();
        let new_filename = format!("{}_{}", timestamp, original_filename);
        let dest_path = Path::new(storage_path).join(&new_filename);

        fs::copy(file_path, &dest_path)
            .map_err(|e| format!("Failed to copy image to storage: {}", e))?;

        let stored_path = dest_path
            .to_str()
            .ok_or_else(|| "Invalid storage path".to_string())?
            .to_string();

        Ok((base64_data, stored_path))
    }

    fn ensure_vector_collection(
        &mut self,
        table_name: &str,
        dimension: usize,
    ) -> Result<String, String> {
        let collection_name = format!("{}_vectors", table_name);
        if !self.vectors.contains_key(&collection_name) {
            self.create_vector_collection(collection_name.clone(), dimension)?;
        }
        Ok(collection_name)
    }

    pub fn insert_row_with_vectorization(
        &mut self,
        table_name: &str,
        mut values: Vec<String>,
        add_vector: bool,
        vectorizer: Option<&dyn crate::vector::vectorizer::ImageVectorizer>,
        storage_path: &str,
        vector_dimension: usize,
    ) -> Result<(), String> {
        let mut image_col_idx = None;
        let mut generated_vector: Option<Vec<f32>> = None;

        if add_vector {
            let table = self.get_table(table_name)?;

            if values.len() < table.schema.columns.len() {
                values.push(String::new());
            }

            for (idx, col) in table.schema.columns.iter().enumerate() {
                if col.data_type == DataType::Image {
                    image_col_idx = Some(idx);
                    break;
                }
            }

            if let Some(img_idx) = image_col_idx {
                if img_idx < values.len() {
                    let file_path_idx = if img_idx > 0 { img_idx - 1 } else { 0 };
                    let file_path = values[file_path_idx].clone();

                    let (base64_data, stored_path) =
                        self.process_image_file(&file_path, storage_path)?;

                    values[file_path_idx] = stored_path;
                    values[img_idx] = base64_data;

                    if let Some(vec_gen) = vectorizer {
                        generated_vector = Some(vec_gen.vectorize_image(&file_path)?);
                    }
                }
            }
        }

        self.insert_row(table_name, values.clone())?;

        if let Some(vector) = generated_vector {
            let collection_name = self.ensure_vector_collection(table_name, vector_dimension)?;

            let table = self.get_table(table_name)?;
            let last_row = table.rows.last().cloned();
            let _ = table;

            if let Some(row) = last_row {
                if let Some(id) = row.values.get(0).cloned() {
                    self.insert_vector(
                        &collection_name,
                        Some(table_name.to_string()),
                        Some(id),
                        vector,
                    )?;
                }
            }
        }

        Ok(())
    }
}
