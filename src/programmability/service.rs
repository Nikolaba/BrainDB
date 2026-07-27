use crate::core::value::DataType;
use crate::database::state::Database;
use crate::programmability::model::{Function, Parameter, Procedure};
use crate::storage::wal::WalEntry;

impl Database {
    pub fn create_procedure(
        &mut self,
        name: String,
        parameters: Vec<Parameter>,
        body: String,
    ) -> Result<(), String> {
        self.wal_append(&WalEntry::CreateProcedure {
            database: self.name.clone(),
            name: name.clone(),
            parameters_json: serde_json::to_string(&parameters)
                .unwrap_or_else(|_| "[]".to_string()),
            body: body.clone(),
        });
        self.create_procedure_no_wal(name, parameters, body)
    }

    pub fn create_procedure_no_wal(
        &mut self,
        name: String,
        parameters: Vec<Parameter>,
        body: String,
    ) -> Result<(), String> {
        if self.procedures.contains_key(&name) {
            return Err(format!("Procedure '{}' already exists", name));
        }
        self.procedures.insert(
            name.clone(),
            Procedure {
                name,
                parameters,
                body,
            },
        );
        Ok(())
    }

    pub fn create_function(
        &mut self,
        name: String,
        parameters: Vec<Parameter>,
        return_type: DataType,
        body: String,
    ) -> Result<(), String> {
        self.wal_append(&WalEntry::CreateFunction {
            database: self.name.clone(),
            name: name.clone(),
            parameters_json: serde_json::to_string(&parameters)
                .unwrap_or_else(|_| "[]".to_string()),
            return_type_json: serde_json::to_string(&return_type)
                .unwrap_or_else(|_| "\"Int\"".to_string()),
            body: body.clone(),
        });
        self.create_function_no_wal(name, parameters, return_type, body)
    }

    pub fn create_function_no_wal(
        &mut self,
        name: String,
        parameters: Vec<Parameter>,
        return_type: DataType,
        body: String,
    ) -> Result<(), String> {
        if self.functions.contains_key(&name) {
            return Err(format!("Function '{}' already exists", name));
        }
        self.functions.insert(
            name.clone(),
            Function {
                name,
                parameters,
                return_type,
                body,
            },
        );
        Ok(())
    }

    pub fn prepare_procedure_statements(
        &self,
        name: &str,
        args: &[String],
    ) -> Result<Vec<String>, String> {
        let proc = self
            .procedures
            .get(name)
            .ok_or_else(|| format!("Procedure '{}' not found", name))?;

        if args.len() != proc.parameters.len() {
            return Err(format!(
                "Procedure '{}' expects {} arguments, got {}",
                name,
                proc.parameters.len(),
                args.len()
            ));
        }

        let mut body = proc.body.clone();
        let mut params = proc.parameters.clone();
        params.sort_by(|a, b| b.name.len().cmp(&a.name.len()));

        for p in params {
            if let Some(pos) = proc.parameters.iter().position(|x| x.name == p.name) {
                let arg_val = &args[pos];
                let target = format!("@{}", p.name);
                body = body.replace(&target, arg_val);
            }
        }

        Ok(body
            .split(';')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect())
    }
}
