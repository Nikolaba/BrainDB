use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VectorizationConfig {
    pub image_storage_path: String,
    pub image_vector_dimension: usize,
    pub text_vector_dimension: usize,
    pub model_path: String,
}

impl Default for VectorizationConfig {
    fn default() -> Self {
        Self {
            image_storage_path: "./images".to_string(),
            image_vector_dimension: 512,
            text_vector_dimension: 768,
            model_path: "./models".to_string(),
        }
    }
}
