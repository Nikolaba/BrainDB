use std::collections::HashMap;

use crate::core::value::Value;
use crate::database::state::Database;
use crate::graph::model::{Edge, Graph};
use crate::storage::wal::WalEntry;

impl Database {
    pub fn create_graph(&mut self, name: String) -> Result<(), String> {
        self.wal_append(&WalEntry::CreateGraph {
            database: self.name.clone(),
            name: name.clone(),
        });
        self.create_graph_no_wal(name)
    }

    pub fn create_graph_no_wal(&mut self, name: String) -> Result<(), String> {
        if self.graphs.contains_key(&name) {
            return Err(format!("Graph '{}' already exists", name));
        }
        self.graphs.insert(name.clone(), Graph::new(name));
        Ok(())
    }

    pub fn insert_edge(
        &mut self,
        graph_name: &str,
        from_table: &str,
        from_id: Value,
        relationship: &str,
        to_table: &str,
        to_id: Value,
    ) -> Result<(), String> {
        self.wal_append(&WalEntry::InsertEdge {
            database: self.name.clone(),
            graph_name: graph_name.to_string(),
            from_table: from_table.to_string(),
            from_id: from_id.clone(),
            relationship: relationship.to_string(),
            to_table: to_table.to_string(),
            to_id: to_id.clone(),
        });
        self.insert_edge_no_wal(
            graph_name,
            from_table,
            from_id,
            relationship,
            to_table,
            to_id,
        )
    }

    pub fn insert_edge_no_wal(
        &mut self,
        graph_name: &str,
        from_table: &str,
        from_id: Value,
        relationship: &str,
        to_table: &str,
        to_id: Value,
    ) -> Result<(), String> {
        self.validate_foreign_key(from_table, &from_id)?;
        self.validate_foreign_key(to_table, &to_id)?;

        let graph = self
            .graphs
            .get_mut(graph_name)
            .ok_or_else(|| format!("Graph '{}' not found", graph_name))?;

        let edge = Edge {
            from_table: from_table.to_string(),
            from_id,
            relationship: relationship.to_string(),
            to_table: to_table.to_string(),
            to_id,
            properties: HashMap::new(),
        };

        graph.edges.push(edge);
        Ok(())
    }

    pub fn get_graph(&self, name: &str) -> Result<&Graph, String> {
        self.graphs
            .get(name)
            .ok_or_else(|| format!("Graph '{}' not found", name))
    }

    pub fn find_related_nodes(
        &self,
        graph_name: &str,
        relationship: &str,
        source_id: &Value,
    ) -> Result<Vec<(&str, Value)>, String> {
        let graph = self.get_graph(graph_name)?;
        let mut related_nodes = Vec::new();

        for edge in &graph.edges {
            if edge.relationship == relationship {
                if &edge.from_id == source_id {
                    related_nodes.push((edge.to_table.as_str(), edge.to_id.clone()));
                } else if &edge.to_id == source_id {
                    related_nodes.push((edge.from_table.as_str(), edge.from_id.clone()));
                }
            }
        }

        Ok(related_nodes)
    }
}
