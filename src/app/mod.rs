pub mod cli;
pub mod web;

use std::error::Error;

pub async fn run_from_args(args: Vec<String>) -> Result<(), Box<dyn Error>> {
    if args.len() > 1 && args[1] == "--web" {
        web::start_web_server().await
    } else {
        cli::start_cli()
    }
}
