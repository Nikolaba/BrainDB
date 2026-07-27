use serde::{Deserialize, Serialize};

use crate::vector::config::VectorizationConfig;

pub use crate::vector::config::VectorizationConfig as SharedVectorizationConfig;

/// Configuration for AI-powered vectorization.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LegacyVectorizationConfig(pub VectorizationConfig);

/// Trait for vectorizing images.
pub trait ImageVectorizer: Send + Sync {
    fn vectorize_image(&self, image_path: &str) -> Result<Vec<f32>, String>;
}

/// Trait for vectorizing text.
pub trait TextVectorizer: Send + Sync {
    fn vectorize_text(&self, text: &str) -> Result<Vec<f32>, String>;
}

/// Stub implementation that generates random vectors for testing.
pub struct StubVectorizer {
    dimension: usize,
}

impl StubVectorizer {
    pub fn new(dimension: usize) -> Self {
        Self { dimension }
    }
}

impl ImageVectorizer for StubVectorizer {
    fn vectorize_image(&self, _image_path: &str) -> Result<Vec<f32>, String> {
        use rand::Rng;

        let mut rng = rand::thread_rng();
        let vector: Vec<f32> = (0..self.dimension)
            .map(|_| rng.gen_range(-1.0..1.0))
            .collect();
        Ok(vector)
    }
}

impl TextVectorizer for StubVectorizer {
    fn vectorize_text(&self, _text: &str) -> Result<Vec<f32>, String> {
        use rand::Rng;

        let mut rng = rand::thread_rng();
        let vector: Vec<f32> = (0..self.dimension)
            .map(|_| rng.gen_range(-1.0..1.0))
            .collect();
        Ok(vector)
    }
}
