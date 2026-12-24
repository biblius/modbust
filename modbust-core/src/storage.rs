//! Persistence of [`Device`] profiles and their [`RequestTemplate`]s in SQLite.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sqlx::sqlite::{SqliteConnectOptions, SqlitePool, SqlitePoolOptions};

use crate::device::{Device, DeviceDraft, DeviceId, ValidationError};
use crate::function::FunctionCode;
use crate::template::{RequestTemplate, TemplateDraft, TemplateError, TemplateId};
use crate::transport::TcpParams;

const DATABASE_FILE: &str = "modbust.db";

static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

#[derive(Debug, Clone, thiserror::Error)]
pub enum StorageError {
    #[error(transparent)]
    Invalid(#[from] ValidationError),

    #[error(transparent)]
    InvalidTemplate(#[from] TemplateError),

    #[error("device not found")]
    NotFound,

    #[error("saved request not found")]
    TemplateNotFound,

    #[error("a device named {0:?} already exists")]
    DuplicateName(String),

    #[error("this device already has a request named {0:?}")]
    DuplicateTemplateName(String),

    #[error("stored record is corrupt: {0}")]
    Corrupt(String),

    #[error("could not determine a data directory")]
    NoDataDir,

    #[error("could not create {path}: {source}")]
    CreateDir {
        path: PathBuf,
        source: Arc<std::io::Error>,
    },

    #[error("database migration failed: {0}")]
    Migration(Arc<sqlx::migrate::MigrateError>),

    #[error("database error: {0}")]
    Database(Arc<sqlx::Error>),
}

impl From<sqlx::Error> for StorageError {
    fn from(error: sqlx::Error) -> Self {
        match error {
            sqlx::Error::RowNotFound => Self::NotFound,
            other => Self::Database(Arc::new(other)),
        }
    }
}

/// `modbust/modbust.db` in the platform data directory (`~/.local/share` on
/// Linux, `~/Library/Application Support` on macOS, the roaming `AppData` folder
/// on Windows).
pub fn default_database_path() -> Result<PathBuf, StorageError> {
    dirs::data_dir()
        .map(|dir| dir.join("modbust").join(DATABASE_FILE))
        .ok_or(StorageError::NoDataDir)
}

#[derive(sqlx::FromRow)]
struct DeviceRow {
    id: i64,
    name: String,
    host: String,
    port: i64,
    unit_id: i64,
    response_timeout_ms: i64,
}

impl TryFrom<DeviceRow> for Device {
    type Error = StorageError;

    fn try_from(row: DeviceRow) -> Result<Self, Self::Error> {
        let corrupt = |field: &str, value: i64| {
            StorageError::Corrupt(format!("device {} has invalid {field} {value}", row.id))
        };
        let port = u16::try_from(row.port).map_err(|_| corrupt("port", row.port))?;
        let unit_id = u8::try_from(row.unit_id).map_err(|_| corrupt("unit id", row.unit_id))?;
        let timeout_ms = u64::try_from(row.response_timeout_ms)
            .map_err(|_| corrupt("response timeout", row.response_timeout_ms))?;

        Ok(Device {
            id: DeviceId(row.id),
            name: row.name,
            connection: TcpParams {
                host: row.host,
                port,
                response_timeout: Duration::from_millis(timeout_ms),
            },
            unit_id,
        })
    }
}

#[derive(sqlx::FromRow)]
struct TemplateRow {
    id: i64,
    device_id: i64,
    name: String,
    function_code: i64,
    start_address: i64,
    quantity: i64,
    columns: i64,
    format: String,
}

impl TryFrom<TemplateRow> for RequestTemplate {
    type Error = StorageError;

    fn try_from(row: TemplateRow) -> Result<Self, Self::Error> {
        let corrupt = |field: &str, value: i64| {
            StorageError::Corrupt(format!(
                "saved request {} has invalid {field} {value}",
                row.id
            ))
        };
        let word =
            |field: &str, value: i64| u16::try_from(value).map_err(|_| corrupt(field, value));
        let function = u8::try_from(row.function_code)
            .ok()
            .and_then(FunctionCode::from_code)
            .ok_or_else(|| corrupt("function code", row.function_code))?;

        Ok(RequestTemplate {
            id: TemplateId(row.id),
            device_id: DeviceId(row.device_id),
            function,
            address: word("start address", row.start_address)?,
            quantity: word("quantity", row.quantity)?,
            columns: word("column count", row.columns)?,
            name: row.name,
            format: row.format,
        })
    }
}

/// Repository of saved devices, their request templates and the settings.
#[derive(Debug, Clone)]
pub struct DeviceStore {
    pool: SqlitePool,
}

impl DeviceStore {
    /// Opens (creating if needed) the database at `path` and applies migrations.
    pub async fn open(path: impl AsRef<Path>) -> Result<Self, StorageError> {
        let path = path.as_ref();
        if let Some(parent) = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            std::fs::create_dir_all(parent).map_err(|source| StorageError::CreateDir {
                path: parent.to_owned(),
                source: Arc::new(source),
            })?;
        }
        let options = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .foreign_keys(true);
        let pool = SqlitePoolOptions::new()
            .max_connections(4)
            .connect_with(options)
            .await?;
        Self::with_pool(pool).await
    }

    /// Opens the database at [`default_database_path`].
    pub async fn open_default() -> Result<Self, StorageError> {
        Self::open(default_database_path()?).await
    }

    /// Private database that lives as long as the store; useful for tests.
    pub async fn in_memory() -> Result<Self, StorageError> {
        let options = SqliteConnectOptions::new().in_memory(true);
        // Every in-memory connection is its own database, so pin exactly one.
        let pool = SqlitePoolOptions::new()
            .min_connections(1)
            .max_connections(1)
            .idle_timeout(None)
            .max_lifetime(None)
            .connect_with(options)
            .await?;
        Self::with_pool(pool).await
    }

    async fn with_pool(pool: SqlitePool) -> Result<Self, StorageError> {
        MIGRATOR
            .run(&pool)
            .await
            .map_err(|error| StorageError::Migration(Arc::new(error)))?;
        Ok(Self { pool })
    }

    pub async fn list(&self) -> Result<Vec<Device>, StorageError> {
        sqlx::query_as::<_, DeviceRow>(
            "SELECT id, name, host, port, unit_id, response_timeout_ms \
             FROM devices ORDER BY name COLLATE NOCASE, id",
        )
        .fetch_all(&self.pool)
        .await?
        .into_iter()
        .map(Device::try_from)
        .collect()
    }

    pub async fn get(&self, id: DeviceId) -> Result<Device, StorageError> {
        sqlx::query_as::<_, DeviceRow>(
            "SELECT id, name, host, port, unit_id, response_timeout_ms FROM devices WHERE id = ?",
        )
        .bind(id.0)
        .fetch_one(&self.pool)
        .await?
        .try_into()
    }

    /// Case-insensitive lookup by name.
    pub async fn find_by_name(&self, name: &str) -> Result<Option<Device>, StorageError> {
        sqlx::query_as::<_, DeviceRow>(
            "SELECT id, name, host, port, unit_id, response_timeout_ms FROM devices WHERE name = ?",
        )
        .bind(name.trim())
        .fetch_optional(&self.pool)
        .await?
        .map(Device::try_from)
        .transpose()
    }

    pub async fn create(&self, draft: DeviceDraft) -> Result<Device, StorageError> {
        let draft = draft.normalized()?;
        sqlx::query_as::<_, DeviceRow>(
            "INSERT INTO devices (name, host, port, unit_id, response_timeout_ms) \
             VALUES (?, ?, ?, ?, ?) \
             RETURNING id, name, host, port, unit_id, response_timeout_ms",
        )
        .bind(&draft.name)
        .bind(&draft.connection.host)
        .bind(i64::from(draft.connection.port))
        .bind(i64::from(draft.unit_id))
        .bind(timeout_ms(&draft))
        .fetch_one(&self.pool)
        .await
        .map_err(|error| map_unique_violation(error, &draft.name))?
        .try_into()
    }

    pub async fn update(&self, id: DeviceId, draft: DeviceDraft) -> Result<Device, StorageError> {
        let draft = draft.normalized()?;
        sqlx::query_as::<_, DeviceRow>(
            "UPDATE devices \
             SET name = ?, host = ?, port = ?, unit_id = ?, response_timeout_ms = ?, \
                 updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') \
             WHERE id = ? \
             RETURNING id, name, host, port, unit_id, response_timeout_ms",
        )
        .bind(&draft.name)
        .bind(&draft.connection.host)
        .bind(i64::from(draft.connection.port))
        .bind(i64::from(draft.unit_id))
        .bind(timeout_ms(&draft))
        .bind(id.0)
        .fetch_one(&self.pool)
        .await
        .map_err(|error| map_unique_violation(error, &draft.name))?
        .try_into()
    }

    pub async fn delete(&self, id: DeviceId) -> Result<(), StorageError> {
        let result = sqlx::query("DELETE FROM devices WHERE id = ?")
            .bind(id.0)
            .execute(&self.pool)
            .await?;
        if result.rows_affected() == 0 {
            return Err(StorageError::NotFound);
        }
        Ok(())
    }

    /// The request templates of a device, by name.
    pub async fn templates(
        &self,
        device_id: DeviceId,
    ) -> Result<Vec<RequestTemplate>, StorageError> {
        sqlx::query_as::<_, TemplateRow>(
            "SELECT id, device_id, name, function_code, start_address, quantity, columns, format \
             FROM request_templates WHERE device_id = ? ORDER BY name COLLATE NOCASE, id",
        )
        .bind(device_id.0)
        .fetch_all(&self.pool)
        .await?
        .into_iter()
        .map(RequestTemplate::try_from)
        .collect()
    }

    pub async fn create_template(
        &self,
        device_id: DeviceId,
        draft: TemplateDraft,
    ) -> Result<RequestTemplate, StorageError> {
        let draft = draft.normalized()?;
        sqlx::query_as::<_, TemplateRow>(
            "INSERT INTO request_templates \
             (device_id, name, function_code, start_address, quantity, columns, format) \
             VALUES (?, ?, ?, ?, ?, ?, ?) \
             RETURNING id, device_id, name, function_code, start_address, quantity, columns, format",
        )
        .bind(device_id.0)
        .bind(&draft.name)
        .bind(i64::from(draft.function.code()))
        .bind(i64::from(draft.address))
        .bind(i64::from(draft.quantity))
        .bind(i64::from(draft.columns))
        .bind(&draft.format)
        .fetch_one(&self.pool)
        .await
        .map_err(|error| map_template_error(error, &draft.name))?
        .try_into()
    }

    pub async fn update_template(
        &self,
        id: TemplateId,
        draft: TemplateDraft,
    ) -> Result<RequestTemplate, StorageError> {
        let draft = draft.normalized()?;
        sqlx::query_as::<_, TemplateRow>(
            "UPDATE request_templates \
             SET name = ?, function_code = ?, start_address = ?, quantity = ?, columns = ?, \
                 format = ?, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') \
             WHERE id = ? \
             RETURNING id, device_id, name, function_code, start_address, quantity, columns, format",
        )
        .bind(&draft.name)
        .bind(i64::from(draft.function.code()))
        .bind(i64::from(draft.address))
        .bind(i64::from(draft.quantity))
        .bind(i64::from(draft.columns))
        .bind(&draft.format)
        .bind(id.0)
        .fetch_one(&self.pool)
        .await
        .map_err(|error| map_template_error(error, &draft.name))?
        .try_into()
    }

    /// A remembered preference, or `None` if it was never stored.
    pub async fn setting(&self, key: &str) -> Result<Option<String>, StorageError> {
        Ok(
            sqlx::query_scalar::<_, String>("SELECT value FROM settings WHERE key = ?")
                .bind(key)
                .fetch_optional(&self.pool)
                .await?,
        )
    }

    /// Remembers `value` under `key`, replacing what was there.
    pub async fn set_setting(&self, key: &str, value: &str) -> Result<(), StorageError> {
        sqlx::query(
            "INSERT INTO settings (key, value) VALUES (?, ?) \
             ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        )
        .bind(key)
        .bind(value)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn close(&self) {
        self.pool.close().await;
    }
}

fn timeout_ms(draft: &DeviceDraft) -> i64 {
    i64::try_from(draft.connection.response_timeout.as_millis()).unwrap_or(i64::MAX)
}

fn map_unique_violation(error: sqlx::Error, name: &str) -> StorageError {
    let unique = error
        .as_database_error()
        .is_some_and(|db| db.is_unique_violation());
    if unique {
        StorageError::DuplicateName(name.to_owned())
    } else {
        error.into()
    }
}

fn map_template_error(error: sqlx::Error, name: &str) -> StorageError {
    if matches!(error, sqlx::Error::RowNotFound) {
        return StorageError::TemplateNotFound;
    }
    match error.as_database_error() {
        Some(db) if db.is_unique_violation() => {
            StorageError::DuplicateTemplateName(name.to_owned())
        }
        // The only foreign key is the device.
        Some(db) if db.is_foreign_key_violation() => StorageError::NotFound,
        _ => error.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A uniquely named directory under the system temp dir, removed on drop.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let path =
                std::env::temp_dir().join(format!("modbust-test-{}-{id}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn draft(name: &str) -> DeviceDraft {
        DeviceDraft::new(
            name,
            TcpParams::new("192.168.1.10", 1502).with_response_timeout(Duration::from_millis(750)),
        )
        .with_unit_id(17)
    }

    #[tokio::test]
    async fn crud_round_trip() {
        let store = DeviceStore::in_memory().await.unwrap();

        let created = store.create(draft("  Boiler PLC ")).await.unwrap();
        assert_eq!(created.name, "Boiler PLC");
        assert_eq!(created.connection.host, "192.168.1.10");
        assert_eq!(created.connection.port, 1502);
        assert_eq!(
            created.connection.response_timeout,
            Duration::from_millis(750)
        );
        assert_eq!(created.unit_id, 17);

        assert_eq!(store.get(created.id).await.unwrap(), created);
        assert_eq!(
            store.find_by_name("boiler plc").await.unwrap(),
            Some(created.clone())
        );

        let mut changed = created.draft();
        changed.connection.port = 502;
        changed.unit_id = 255;
        let updated = store.update(created.id, changed).await.unwrap();
        assert_eq!(updated.connection.port, 502);
        assert_eq!(updated.unit_id, 255);

        store.delete(created.id).await.unwrap();
        assert!(matches!(
            store.get(created.id).await,
            Err(StorageError::NotFound)
        ));
        assert!(matches!(
            store.delete(created.id).await,
            Err(StorageError::NotFound)
        ));
    }

    #[tokio::test]
    async fn names_are_unique_case_insensitively() {
        let store = DeviceStore::in_memory().await.unwrap();
        store.create(draft("PLC")).await.unwrap();
        assert!(matches!(
            store.create(draft("plc")).await,
            Err(StorageError::DuplicateName(_))
        ));

        let other = store.create(draft("Other")).await.unwrap();
        assert!(matches!(
            store.update(other.id, draft("Plc")).await,
            Err(StorageError::DuplicateName(_))
        ));
    }

    #[tokio::test]
    async fn lists_sorted_by_name() {
        let store = DeviceStore::in_memory().await.unwrap();
        for name in ["charlie", "Alpha", "bravo"] {
            store.create(draft(name)).await.unwrap();
        }
        let names = store
            .list()
            .await
            .unwrap()
            .into_iter()
            .map(|device| device.name)
            .collect::<Vec<_>>();
        assert_eq!(names, ["Alpha", "bravo", "charlie"]);
    }

    #[tokio::test]
    async fn rejects_invalid_drafts() {
        let store = DeviceStore::in_memory().await.unwrap();
        assert!(matches!(
            store.create(draft("")).await,
            Err(StorageError::Invalid(ValidationError::EmptyName))
        ));
        assert!(store.list().await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn update_missing_device_is_not_found() {
        let store = DeviceStore::in_memory().await.unwrap();
        assert!(matches!(
            store.update(DeviceId(42), draft("ghost")).await,
            Err(StorageError::NotFound)
        ));
    }

    fn template(name: &str) -> TemplateDraft {
        TemplateDraft {
            name: name.into(),
            function: FunctionCode::ReadHoldingRegisters,
            address: 100,
            quantity: 8,
            columns: 4,
            format: "float-abcd".into(),
        }
    }

    #[tokio::test]
    async fn templates_round_trip() {
        let store = DeviceStore::in_memory().await.unwrap();
        let device = store.create(draft("PLC")).await.unwrap();

        let created = store
            .create_template(device.id, template(" Temperatures "))
            .await
            .unwrap();
        assert_eq!(created.device_id, device.id);
        assert_eq!(created.draft(), template("Temperatures"));

        let changed = TemplateDraft {
            function: FunctionCode::ReadCoils,
            address: 65535,
            quantity: 1,
            columns: 10,
            format: "hex".into(),
            ..created.draft()
        };
        let updated = store
            .update_template(created.id, changed.clone())
            .await
            .unwrap();
        assert_eq!((updated.id, updated.draft()), (created.id, changed));
        assert_eq!(store.templates(device.id).await.unwrap(), [updated]);
    }

    #[tokio::test]
    async fn templates_belong_to_one_device_and_go_with_it() {
        let store = DeviceStore::in_memory().await.unwrap();
        let first = store.create(draft("First")).await.unwrap();
        let second = store.create(draft("Second")).await.unwrap();
        for name in ["bravo", "Alpha"] {
            store
                .create_template(first.id, template(name))
                .await
                .unwrap();
        }
        // Names only have to be unique within a device.
        store
            .create_template(second.id, template("Alpha"))
            .await
            .unwrap();
        assert!(matches!(
            store.create_template(first.id, template("ALPHA")).await,
            Err(StorageError::DuplicateTemplateName(_))
        ));

        let names: Vec<_> = store
            .templates(first.id)
            .await
            .unwrap()
            .into_iter()
            .map(|template| template.name)
            .collect();
        assert_eq!(names, ["Alpha", "bravo"]);

        store.delete(first.id).await.unwrap();
        assert!(store.templates(first.id).await.unwrap().is_empty());
        assert_eq!(store.templates(second.id).await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn templates_need_an_existing_device_or_record() {
        let store = DeviceStore::in_memory().await.unwrap();
        assert!(matches!(
            store.create_template(DeviceId(42), template("x")).await,
            Err(StorageError::NotFound)
        ));
        assert!(matches!(
            store.update_template(TemplateId(42), template("x")).await,
            Err(StorageError::TemplateNotFound)
        ));
        assert!(matches!(
            store.create_template(DeviceId(42), template(" ")).await,
            Err(StorageError::InvalidTemplate(TemplateError::EmptyName))
        ));
    }

    #[tokio::test]
    async fn settings_round_trip() {
        let store = DeviceStore::in_memory().await.unwrap();
        assert_eq!(store.setting("function").await.unwrap(), None);

        store.set_setting("function", "3").await.unwrap();
        store.set_setting("format", "hex").await.unwrap();
        assert_eq!(
            store.setting("function").await.unwrap().as_deref(),
            Some("3")
        );
        assert_eq!(
            store.setting("format").await.unwrap().as_deref(),
            Some("hex")
        );

        // Setting again replaces rather than duplicating or failing.
        store.set_setting("function", "4").await.unwrap();
        assert_eq!(
            store.setting("function").await.unwrap().as_deref(),
            Some("4")
        );
        assert_eq!(
            store.setting("format").await.unwrap().as_deref(),
            Some("hex")
        );
    }

    #[tokio::test]
    async fn empty_setting_keys_are_rejected() {
        let store = DeviceStore::in_memory().await.unwrap();
        assert!(matches!(
            store.set_setting("", "x").await,
            Err(StorageError::Database(_))
        ));
    }

    #[tokio::test]
    async fn settings_do_not_touch_devices() {
        let store = DeviceStore::in_memory().await.unwrap();
        store.create(draft("PLC")).await.unwrap();
        store.set_setting("function", "3").await.unwrap();
        assert_eq!(store.list().await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn persists_to_file() {
        let dir = TempDir::new();
        let path = dir.path().join("nested").join("modbust.db");

        let store = DeviceStore::open(&path).await.unwrap();
        let created = store.create(draft("PLC")).await.unwrap();
        store.close().await;

        let reopened = DeviceStore::open(&path).await.unwrap();
        assert_eq!(reopened.list().await.unwrap(), vec![created]);
    }
}
