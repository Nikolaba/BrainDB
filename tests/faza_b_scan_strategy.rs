use BrainDB_NEW::core::value::{DataType, Value};
use BrainDB_NEW::parser::WhereCondition;
use BrainDB_NEW::table::model::{Column, ScanStrategy, Table, TableSchema};

fn sample_table() -> Table {
    let schema = TableSchema {
        name: "demo.users".into(),
        columns: vec![
            Column {
                name: "id".into(),
                data_type: DataType::Int,
                is_primary_key: true,
            },
            Column {
                name: "name".into(),
                data_type: DataType::Varchar(50),
                is_primary_key: false,
            },
        ],
    };
    let mut table = Table::new(schema);
    table.rows.push(BrainDB_NEW::table::model::Row {
        values: vec![Value::Int(5), Value::Varchar("Alice".into())],
    });
    table.rows.push(BrainDB_NEW::table::model::Row {
        values: vec![Value::Int(6), Value::Varchar("Bob".into())],
    });
    table.rebuild_pk_index();
    table
}

#[test]
fn scan_strategy_pk_equality_is_primary_key_lookup() {
    let table = sample_table();
    let cond = WhereCondition {
        column: "id".into(),
        operator: "=".into(),
        value: "5".into(),
    };
    match table.scan_strategy(Some(&cond)) {
        ScanStrategy::PrimaryKeyLookup(Value::Int(5)) => {}
        other => panic!("expected PrimaryKeyLookup(Int(5)), got {:?}", other),
    }
    let rows = table.collect_rows_for_scan(&table.scan_strategy(Some(&cond)), Some(&cond));
    assert_eq!(rows.len(), 1);
}

#[test]
fn scan_strategy_non_pk_is_full_table() {
    let table = sample_table();
    let cond = WhereCondition {
        column: "name".into(),
        operator: "=".into(),
        value: "Alice".into(),
    };
    assert!(matches!(
        table.scan_strategy(Some(&cond)),
        ScanStrategy::FullTable
    ));
}
