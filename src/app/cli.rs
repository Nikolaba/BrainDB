use std::error::Error;

use rustyline::error::ReadlineError;
use rustyline::DefaultEditor;

use crate::database::manager::DatabaseManager;
use crate::execution::executor::execute_sql;

pub fn start_cli() -> Result<(), Box<dyn Error>> {
    println!("Database Engine Starting...");
    println!("Supported commands:");
    println!("  create database dbname [at 'path']");
    println!("  drop database dbname");
    println!("  use database dbname");
    println!("  create table schema.tablename (id int, name nvarchar(50), ...)");
    println!("  create graph edge schema.edgename");
    println!("  create vector schema.vectorname");
    println!("  select * from schema.tablename");
    println!("  select * from graph schema.graphname");
    println!("  select * from vector schema.vectorname");
    println!("  select * from sys.databases");
    println!("  select * from sys.files");
    println!("  select * from sys.tables");
    println!("  select * from sys.columns");
    println!("  select * from sys.graphs");
    println!("  select * from sys.vectors");
    println!("  loadToStorage");
    println!("  run 'C:\\path\\to\\script.bql'");
    println!("  exit");

    let mut db_manager = DatabaseManager::load_or_new("brain_config.json");

    println!("Current database: {}", db_manager.config.current_database);

    let mut rl = DefaultEditor::new()?;

    loop {
        let readline = rl.readline(">> ");
        let line = match readline {
            Ok(line) => {
                let _ = rl.add_history_entry(line.as_str());
                line
            }
            Err(ReadlineError::Interrupted) => {
                println!("CTRL-C");
                println!("Saving all databases...");
                let _ = db_manager.save_all();
                break;
            }
            Err(ReadlineError::Eof) => {
                println!("CTRL-D");
                println!("Saving all databases...");
                let _ = db_manager.save_all();
                break;
            }
            Err(err) => {
                println!("Error: {:?}", err);
                break;
            }
        };

        let result = execute_sql(&mut db_manager, &line);

        if result.success {
            if !result.message.is_empty() {
                println!("{}", result.message);
            }
            if let (Some(columns), Some(rows)) = (&result.columns, &result.rows) {
                if !columns.is_empty() {
                    println!("{}", columns.join(" | "));
                }
                for row in rows {
                    println!("{}", row.join(" | "));
                }
            }
        } else {
            println!("Error: {}", result.message);
        }

        if result.should_exit {
            break;
        }
    }

    Ok(())
}
