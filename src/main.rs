use std::error::Error;

use BrainDB_NEW::app;

#[actix_web::main]
async fn main() -> Result<(), Box<dyn Error>> {
    app::run_from_args(std::env::args().collect()).await
}
