//! History CLI runs plus direct SQLite access, used to interrupt a commit with a trigger.
#![allow(dead_code, reason = "each test binary uses only a part of this module")]

use crate::support::{Fixture, json_lines, read, success};
use rusqlite::{Connection, Params, functions::FunctionFlags};
use serde_json::Value;
use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
    process::Output,
};

pub struct Library<'a> {
    pub fixture: &'a Fixture,
    pub database: PathBuf,
    /// Extra environment for the next commands, used by the fault preload.
    pub environment: Vec<(String, PathBuf)>,
}

impl<'a> Library<'a> {
    pub fn new(fixture: &'a Fixture, name: &str) -> Self {
        Self {
            fixture,
            database: fixture.path(name),
            environment: Vec::new(),
        }
    }
    pub fn output(&self, action: &str, arguments: &[&dyn AsRef<OsStr>]) -> Output {
        self.fixture
            .command()
            .args(["history-manage", action])
            .arg(&self.database)
            .args(arguments.iter().map(|value| value.as_ref()))
            .envs(self.environment.iter().map(|(name, value)| (name, value)))
            .output()
            .unwrap()
    }
    #[track_caller]
    pub fn run(&self, action: &str, arguments: &[&dyn AsRef<OsStr>]) -> Vec<Value> {
        success(self.output(action, arguments))
    }
    #[track_caller]
    pub fn fail(&self, action: &str, arguments: &[&dyn AsRef<OsStr>]) -> Vec<Value> {
        let output = self.output(action, arguments);
        assert!(!output.status.success(), "{action} falsely succeeded");
        assert!(!output.stderr.is_empty() && output.stderr.len() <= 65536);
        json_lines(&output)
    }
    #[track_caller]
    pub fn pending(&self) -> Value {
        self.run("pending-move", &[])[0]["pending"].clone()
    }
    /// The schema's triggers call this function on every write to the trash table.
    pub fn connection(&self) -> Connection {
        let connection = Connection::open(&self.database).unwrap();
        connection
            .create_scalar_function(
                "screenshots_stamp_identity",
                1,
                FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
                |context| {
                    let payload: Value = serde_json::from_str(&context.get::<String>(0)?).unwrap();
                    let stamp = &payload["stamp"];
                    let device = stamp["device"].as_u64().unwrap();
                    Ok(match stamp["file_id"].as_array() {
                        Some(id) => format!(
                            "w:{device:016x}:{}",
                            id.iter()
                                .map(|byte| format!("{:02x}", byte.as_u64().unwrap()))
                                .collect::<String>()
                        ),
                        None => format!(
                            "u:{device:016x}:{:016x}",
                            stamp["inode"].as_u64().unwrap()
                        ),
                    })
                },
            )
            .unwrap();
        connection
    }
    #[track_caller]
    pub fn sql(&self, statement: &str) {
        self.connection().execute_batch(statement).unwrap();
    }
    #[track_caller]
    pub fn query<T: rusqlite::types::FromSql>(&self, sql: &str, values: impl Params) -> Vec<T> {
        let connection = self.connection();
        let mut statement = connection.prepare(sql).unwrap();
        let rows = statement.query_map(values, |row| row.get(0)).unwrap();
        rows.map(Result::unwrap).collect()
    }
    pub fn ids(&self) -> Vec<String> {
        self.query::<i64>("SELECT id FROM captures ORDER BY id", [])
            .iter()
            .map(i64::to_string)
            .collect()
    }
}

/// A 3×2 PNG whose fully transparent pixel still has color.
pub fn png(path: &Path) -> Vec<u8> {
    let pixels = [
        1, 12, 123, 0, 9, 8, 7, 255, 4, 3, 2, 127, 1, 12, 123, 0, 9, 8, 7, 255, 4, 3, 2, 127,
    ];
    image::RgbaImage::from_raw(3, 2, pixels.to_vec())
        .unwrap()
        .save(path)
        .unwrap();
    read(path)
}
