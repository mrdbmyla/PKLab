use std::time::Duration;

use rusqlite::types::{Assign, Value as Sql, ValueRef};
use rusqlite::{Connection, OpenFlags, Params, ToSql};

use crate::error::{Error, Result};
use crate::value::{Dict, Value};

pub fn connect(path: &str) -> Result<Connection> {
    let db = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    db.busy_timeout(Duration::from_secs(5))?;
    db.execute_batch("PRAGMA foreign_keys = ON")?;
    db.execute_batch("PRAGMA synchronous = NORMAL")?;
    Ok(db)
}

pub fn exec(db: &Connection, sql: &str, params: impl Params) -> Result<usize> {
    Ok(db.prepare(sql)?.execute(params)?)
}

pub fn rows(db: &Connection, sql: &str, params: impl Params) -> Result<Vec<Dict>> {
    let mut statement = db.prepare(sql)?;
    let names: Vec<String> = statement.column_names().map(str::to_string).collect();
    let mut cursor = statement.query(params)?;
    let mut found = Vec::new();
    while let Some(row) = cursor.next()? {
        let mut entry = Dict::new();
        for (index, name) in names.iter().enumerate() {
            let value = match row.get_ref(index)? {
                ValueRef::Null => Value::Null,
                ValueRef::Integer(value) => Value::Int(value),
                ValueRef::Real(value) => Value::Float(value),
                ValueRef::Text(_) => Value::Str(row.get(index)?),
                ValueRef::Blob(_) => return Err(Error::Crash("column type")),
            };
            entry.set(name, value);
        }
        found.push(entry);
    }
    Ok(found)
}

pub fn row(db: &Connection, sql: &str, params: impl Params) -> Result<Option<Dict>> {
    Ok(rows(db, sql, params)?.into_iter().next())
}

pub fn exists(db: &Connection, sql: &str, params: impl Params) -> Result<bool> {
    Ok(db.prepare(sql)?.exists(params)?)
}

pub fn count(db: &Connection, sql: &str, params: impl Params) -> Result<i64> {
    Ok(db.prepare(sql)?.query_row(params, |row| row.get(0))?)
}

pub fn has_column(db: &Connection, table: &str, column: &str) -> Result<bool> {
    let columns = rows(db, &format!("PRAGMA table_info({table})"), [])?;
    Ok(columns
        .iter()
        .any(|entry| entry.get("name").equals_str(column)))
}

pub struct Bound(Sql);

impl ToSql for Bound {
    fn to_sql(&self, to: Assign<'_>) -> rusqlite::Result<()> {
        self.0.to_sql(to)
    }
}

pub fn bind(value: &Value) -> Result<Bound> {
    Ok(Bound(match value {
        Value::Null => Sql::Null,
        Value::Bool(flag) => Sql::Integer(i64::from(*flag)),
        Value::Int(value) => Sql::Integer(*value),
        Value::Float(value) => Sql::Real(*value),
        Value::Str(text) => Sql::Text(text.clone()),
        Value::Big(_) => return Err(Error::Crash("integer too large for SQLite")),
        Value::Odd(_) => return Err(Error::Invalid),
        Value::List(_) | Value::Dict(_) => {
            return Err(Error::Storage(rusqlite::Error::InvalidQuery));
        }
    }))
}
