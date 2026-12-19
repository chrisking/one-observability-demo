//! Configuration, following `PetAdoptionsService` in the original:
//! - `APP_PET_SEARCH_URL` and `APP_RDS_SECRET_ARN` from the environment; if either is
//!   missing, both are looked up in SSM Parameter Store at startup.
//! - Before each petsearch lookup, the SSM parameters are refreshed once
//!   `CONFIG_REFRESH_INTERVAL` seconds (default 300, `-1` disables) have passed since the
//!   last successful fetch. The last fetch starts at the epoch, so the first lookup always
//!   refreshes, and SSM values override the environment, as in the original.
//! - The database secret comes from Secrets Manager (or `/app/local-secret.json` when the
//!   secret id is `local-secret`), fetched on first use and refreshed on the same interval.

use std::future::Future;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{anyhow, Context as _};
use serde_json::Value;

use crate::appsignals;
use tokio::sync::Mutex;

pub const PARAM_RDS_SECRET_ARN: &str = "/petstore/rdssecretarn";
pub const PARAM_SEARCH_API_URL: &str = "/petstore/searchapiurl";
pub const LOCAL_SECRET_ID: &str = "local-secret"; // pragma: allowlist secret
pub const LOCAL_SECRET_PATH: &str = "/app/local-secret.json"; // pragma: allowlist secret
pub const DEFAULT_REFRESH_INTERVAL: i64 = 300;

/// Where configuration comes from. The real implementation is [`AwsBackend`].
pub trait ConfigBackend: Send + Sync + 'static {
    /// SSM `GetParameters`: the (name, value) pairs that exist.
    fn get_parameters(
        &self,
        names: &[&str],
    ) -> impl Future<Output = anyhow::Result<Vec<(String, String)>>> + Send;
    /// Secrets Manager `GetSecretValue`: the `SecretString`.
    fn get_secret_string(
        &self,
        secret_id: &str,
    ) -> impl Future<Output = anyhow::Result<String>> + Send;
    /// Contents of the local secret file.
    fn read_local_secret(&self) -> impl Future<Output = anyhow::Result<String>> + Send;
}

/// Parse `CONFIG_REFRESH_INTERVAL` like Python's `int()`.
pub fn parse_refresh_interval(raw: Option<&str>) -> anyhow::Result<i64> {
    match raw {
        None => Ok(DEFAULT_REFRESH_INTERVAL),
        Some(s) => s
            .trim()
            .replace('_', "")
            .parse::<i64>()
            .map_err(|e| anyhow!("invalid CONFIG_REFRESH_INTERVAL {s:?}: {e}")),
    }
}

/// `refresh_interval != -1 and now - last > refresh_interval`
pub fn refresh_due(interval: i64, now: f64, last: f64) -> bool {
    interval != -1 && now - last > interval as f64
}

pub fn unix_now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

/// Database connection settings taken from the secret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DbSettings {
    pub host: String,
    pub port: u16,
    pub username: String,
    pub password: String,
    pub dbname: String,
}

impl std::fmt::Display for DbSettings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "postgresql://{}:***@{}:{}/{}",
            self.username, self.host, self.port, self.dbname
        )
    }
}

/// Python's `str()` of a JSON value, as used in the original's f-string.
fn py_str(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Bool(true) => "True".into(),
        Value::Bool(false) => "False".into(),
        Value::Null => "None".into(),
        other => other.to_string(),
    }
}

impl DbSettings {
    pub fn from_secret(secret: &Value) -> anyhow::Result<Self> {
        let obj = secret
            .as_object()
            .ok_or_else(|| anyhow!("database secret is not a JSON object"))?;
        let get = |k: &str| obj.get(k).map(py_str).ok_or_else(|| anyhow!("'{k}'"));
        let username = get("username")?;
        let password = get("password")?;
        let host = get("host")?;
        let port_raw = obj.get("port").map(py_str).unwrap_or_else(|| "5432".into());
        let dbname = get("dbname")?;
        let port = port_raw
            .parse::<u16>()
            .map_err(|_| anyhow!("invalid port number: \"{port_raw}\""))?;
        Ok(Self {
            host,
            port,
            username,
            password,
            dbname,
        })
    }
}

#[derive(Debug, Default)]
struct Params {
    pet_search_url: Option<String>,
    rds_secret_arn: Option<String>,
    last_fetch: f64,
}

#[derive(Debug, Default)]
struct SecretCache {
    data: Option<Value>,
    last_fetch: f64,
}

impl SecretCache {
    /// Python's `not self._cached_secret_data`: None or an empty value.
    fn is_empty(&self) -> bool {
        match &self.data {
            None | Some(Value::Null) => true,
            Some(Value::Object(m)) => m.is_empty(),
            Some(Value::Array(a)) => a.is_empty(),
            Some(Value::String(s)) => s.is_empty(),
            Some(Value::Bool(b)) => !b,
            Some(Value::Number(n)) => n.as_f64() == Some(0.0),
        }
    }
}

pub type Clock = Arc<dyn Fn() -> f64 + Send + Sync>;

pub struct ConfigManager<B: ConfigBackend> {
    backend: B,
    refresh_interval: i64,
    // Plain data behind short-lived std locks, never held across an await.
    params: std::sync::Mutex<Params>,
    secret: std::sync::Mutex<SecretCache>,
    // Single-flight gates: one task talks to AWS at a time, without blocking readers
    // of the cached data.
    params_gate: Mutex<()>,
    secret_gate: Mutex<()>,
    clock: Clock,
}

fn lock<T>(m: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl<B: ConfigBackend> ConfigManager<B> {
    pub async fn new(
        backend: B,
        env_pet_search_url: Option<String>,
        env_rds_secret_arn: Option<String>,
        refresh_interval: i64,
        clock: Clock,
    ) -> Self {
        // Python treats empty strings as unset (`if not ...`).
        let env_url = env_pet_search_url.filter(|s| !s.is_empty());
        let env_arn = env_rds_secret_arn.filter(|s| !s.is_empty());
        let need_ssm = env_url.is_none() || env_arn.is_none();
        let mgr = Self {
            backend,
            refresh_interval,
            params: std::sync::Mutex::new(Params {
                pet_search_url: env_url,
                rds_secret_arn: env_arn,
                last_fetch: 0.0,
            }),
            secret: std::sync::Mutex::new(SecretCache::default()),
            params_gate: Mutex::new(()),
            secret_gate: Mutex::new(()),
            clock,
        };
        if need_ssm {
            mgr.fetch_parameters().await;
        }
        mgr
    }

    /// Fetch from SSM without holding any data lock across the network call.
    async fn fetch_parameters(&self) {
        match self
            .backend
            .get_parameters(&[PARAM_RDS_SECRET_ARN, PARAM_SEARCH_API_URL])
            .await
        {
            Ok(values) => {
                {
                    let mut p = lock(&self.params);
                    for (name, value) in values {
                        match name.as_str() {
                            PARAM_RDS_SECRET_ARN => p.rds_secret_arn = Some(value),
                            PARAM_SEARCH_API_URL => p.pet_search_url = Some(value),
                            _ => {}
                        }
                    }
                    p.last_fetch = (self.clock)();
                }
                tracing::info!("Parameter Store values refreshed");
            }
            Err(e) => tracing::error!("Failed to fetch from Parameter Store: {e:#}"),
        }
    }

    fn params_due(&self) -> bool {
        let last = lock(&self.params).last_fetch;
        refresh_due(self.refresh_interval, (self.clock)(), last)
    }

    /// The petsearch base URL, refreshing the SSM parameters first when due. While another
    /// task is already refreshing, the current value is used instead of waiting.
    pub async fn pet_search_url(&self) -> Option<String> {
        if self.params_due() {
            if let Ok(_gate) = self.params_gate.try_lock() {
                if self.params_due() {
                    self.fetch_parameters().await;
                }
            }
        }
        lock(&self.params).pet_search_url.clone()
    }

    async fn fetch_secret(&self) -> anyhow::Result<()> {
        let secret_id = lock(&self.params).rds_secret_arn.clone();
        let raw = match secret_id.as_deref() {
            Some(LOCAL_SECRET_ID) => self.backend.read_local_secret().await?,
            Some(id) => self.backend.get_secret_string(id).await?,
            None => return Err(anyhow!("database secret id is not configured")),
        };
        let data = serde_json::from_str(&raw).context("database secret is not valid JSON")?;
        {
            let mut cache = lock(&self.secret);
            cache.data = Some(data);
            cache.last_fetch = (self.clock)();
        }
        tracing::info!("Database secret refreshed");
        Ok(())
    }

    /// (empty, due)
    fn secret_state(&self) -> (bool, bool) {
        let c = lock(&self.secret);
        (
            c.is_empty(),
            refresh_due(self.refresh_interval, (self.clock)(), c.last_fetch),
        )
    }

    /// Database settings from the (cached, refreshed when due) secret.
    pub async fn db_settings(&self) -> anyhow::Result<DbSettings> {
        let result = async {
            let (empty, due) = self.secret_state();
            if empty {
                // Nothing cached to fall back on: wait our turn (the fetch is time-bounded).
                let _gate = self.secret_gate.lock().await;
                let (empty, due) = self.secret_state();
                if empty || due {
                    self.fetch_secret().await?;
                }
            } else if due {
                // Keep serving the cached secret while one task refreshes it.
                if let Ok(_gate) = self.secret_gate.try_lock() {
                    if self.secret_state().1 {
                        self.fetch_secret().await?;
                    }
                }
            }
            DbSettings::from_secret(lock(&self.secret).data.as_ref().unwrap_or(&Value::Null))
        }
        .await;
        match &result {
            Ok(s) => tracing::info!("Generated connection string for host: {}", s.host),
            Err(e) => tracing::error!("Failed to get database connection string: {e:#}"),
        }
        result
    }
}

/// An AWS SDK error as boto3 words it: service errors as
/// "An error occurred (Code) when calling the Op operation: message".
fn sdk_error<E, R>(operation: &str, err: aws_sdk_ssm::error::SdkError<E, R>) -> anyhow::Error
where
    E: aws_sdk_ssm::error::ProvideErrorMetadata + std::error::Error + Send + Sync + 'static,
    R: std::fmt::Debug + Send + Sync + 'static,
{
    match err.as_service_error() {
        Some(se) => anyhow!(
            "An error occurred ({}) when calling the {operation} operation: {}",
            se.code().unwrap_or("Unknown"),
            se.message().unwrap_or_default()
        ),
        None => anyhow!("{}", aws_sdk_ssm::error::DisplayErrorContext(&err)),
    }
}

/// 4xx responses are errors; anything else that failed is a fault.
fn sdk_outcome<E>(
    err: &aws_sdk_ssm::error::SdkError<E, aws_sdk_ssm::config::http::HttpResponse>,
) -> appsignals::Outcome {
    match err.raw_response().map(|r| r.status().as_u16()) {
        Some(code) => match appsignals::Outcome::from_status(code) {
            appsignals::Outcome::Ok => appsignals::Outcome::Fault,
            other => other,
        },
        None => appsignals::Outcome::Fault,
    }
}

/// SSM and Secrets Manager through the AWS SDK. `AWS_ENDPOINT_URL`, region and
/// credentials come from the standard environment, as with boto3.
pub struct AwsBackend {
    ssm: aws_sdk_ssm::Client,
    secrets: aws_sdk_secretsmanager::Client,
}

impl AwsBackend {
    pub async fn from_env() -> Self {
        // Bound every call so a black-holed endpoint can't wedge callers.
        let timeouts = aws_config::timeout::TimeoutConfig::builder()
            .connect_timeout(std::time::Duration::from_secs(10))
            .operation_attempt_timeout(std::time::Duration::from_secs(30))
            .operation_timeout(std::time::Duration::from_secs(60))
            .build();
        let conf = aws_config::defaults(aws_config::BehaviorVersion::latest())
            .timeout_config(timeouts)
            .load()
            .await;
        Self {
            ssm: aws_sdk_ssm::Client::new(&conf),
            secrets: aws_sdk_secretsmanager::Client::new(&conf),
        }
    }
}

impl ConfigBackend for AwsBackend {
    async fn get_parameters(&self, names: &[&str]) -> anyhow::Result<Vec<(String, String)>> {
        let mut req = self.ssm.get_parameters();
        for n in names {
            req = req.names(*n);
        }
        let remote = appsignals::Remote::new("AWS::SSM", "GetParameters");
        let out = appsignals::observe("SSM.GetParameters", &remote, req.send(), sdk_outcome)
            .await
            .map_err(|e| sdk_error("GetParameters", e))?;
        Ok(out
            .parameters()
            .iter()
            .filter_map(|p| Some((p.name()?.to_string(), p.value()?.to_string())))
            .collect())
    }

    async fn get_secret_string(&self, secret_id: &str) -> anyhow::Result<String> {
        let remote = appsignals::secrets_manager_remote(secret_id);
        let call = self.secrets.get_secret_value().secret_id(secret_id).send();
        let out = appsignals::observe("SecretsManager.GetSecretValue", &remote, call, sdk_outcome)
            .await
            .map_err(|e| sdk_error("GetSecretValue", e))?;
        out.secret_string()
            .map(str::to_string)
            .ok_or_else(|| anyhow!("'SecretString'"))
    }

    async fn read_local_secret(&self) -> anyhow::Result<String> {
        tokio::fs::read_to_string(LOCAL_SECRET_PATH)
            .await
            .with_context(|| format!("reading {LOCAL_SECRET_PATH}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

    #[derive(Default, Clone)]
    struct Fake {
        ssm_calls: Arc<AtomicUsize>,
        secret_calls: Arc<AtomicUsize>,
        ssm_fails: bool,
        secret: Arc<std::sync::Mutex<String>>,
    }

    impl ConfigBackend for Fake {
        async fn get_parameters(&self, _: &[&str]) -> anyhow::Result<Vec<(String, String)>> {
            self.ssm_calls.fetch_add(1, Ordering::SeqCst);
            if self.ssm_fails {
                return Err(anyhow!("ssm down"));
            }
            Ok(vec![
                (PARAM_SEARCH_API_URL.into(), "http://ssm/api/search?".into()),
                (PARAM_RDS_SECRET_ARN.into(), "ssm-secret".into()),
            ])
        }
        async fn get_secret_string(&self, id: &str) -> anyhow::Result<String> {
            assert_eq!(id, "ssm-secret");
            self.secret_calls.fetch_add(1, Ordering::SeqCst);
            Ok(self.secret.lock().unwrap().clone())
        }
        async fn read_local_secret(&self) -> anyhow::Result<String> {
            Ok(r#"{"username":"u","password":"p","host":"local","dbname":"d"}"#.into())
        }
    }

    fn clock(t: &Arc<AtomicU64>) -> Clock {
        let t = t.clone();
        Arc::new(move || t.load(Ordering::SeqCst) as f64)
    }

    #[test]
    fn refresh_interval_parsing() {
        assert_eq!(parse_refresh_interval(None).unwrap(), 300);
        assert_eq!(parse_refresh_interval(Some(" 60 ")).unwrap(), 60);
        assert_eq!(parse_refresh_interval(Some("-1")).unwrap(), -1);
        assert!(parse_refresh_interval(Some("5m")).is_err());
    }

    #[test]
    fn refresh_due_rules() {
        assert!(refresh_due(300, 1000.0, 0.0));
        assert!(!refresh_due(300, 1000.0, 800.0));
        assert!(!refresh_due(300, 1100.0, 800.0)); // strictly greater
        assert!(!refresh_due(-1, 1e12, 0.0));
    }

    #[test]
    fn secret_parsing() {
        let s = DbSettings::from_secret(&json!({
            "engine": "postgres", "host": "postgres", "port": 5432, "dbname": "adoptions",
            "username": "petadmin", "password": "unused"
        }))
        .unwrap();
        assert_eq!(s.port, 5432);
        assert_eq!(s.host, "postgres");
        assert!(!s.to_string().contains("unused"));
        let s = DbSettings::from_secret(
            &json!({"host":"h","dbname":"d","username":"u","password":"p","port":"6543"}),
        )
        .unwrap();
        assert_eq!(s.port, 6543);
        let s = DbSettings::from_secret(
            &json!({"host":"h","dbname":"d","username":"u","password":"p"}),
        )
        .unwrap();
        assert_eq!(s.port, 5432);
        let e =
            DbSettings::from_secret(&json!({"host":"h","dbname":"d","password":"p"})).unwrap_err();
        assert_eq!(e.to_string(), "'username'");
        assert!(DbSettings::from_secret(&json!([1])).is_err());
    }

    #[test]
    fn env_set_still_refreshes_from_ssm_on_first_lookup() {
        tokio_test::block_on(async {
            let fake = Fake::default();
            let t = Arc::new(AtomicU64::new(10_000));
            let m = ConfigManager::new(
                fake.clone(),
                Some("http://env/api/search?".into()),
                Some("env-secret".into()),
                300,
                clock(&t),
            )
            .await;
            assert_eq!(fake.ssm_calls.load(Ordering::SeqCst), 0);
            assert_eq!(
                m.pet_search_url().await.as_deref(),
                Some("http://ssm/api/search?")
            );
            assert_eq!(fake.ssm_calls.load(Ordering::SeqCst), 1);
            t.store(10_200, Ordering::SeqCst);
            m.pet_search_url().await;
            assert_eq!(fake.ssm_calls.load(Ordering::SeqCst), 1);
            t.store(10_301, Ordering::SeqCst);
            m.pet_search_url().await;
            assert_eq!(fake.ssm_calls.load(Ordering::SeqCst), 2);
        });
    }

    #[test]
    fn missing_env_fetches_ssm_at_startup_and_failures_keep_env() {
        tokio_test::block_on(async {
            let fake = Fake::default();
            let t = Arc::new(AtomicU64::new(10_000));
            let m = ConfigManager::new(fake.clone(), None, None, -1, clock(&t)).await;
            assert_eq!(fake.ssm_calls.load(Ordering::SeqCst), 1);
            assert_eq!(
                m.pet_search_url().await.as_deref(),
                Some("http://ssm/api/search?")
            );
            assert_eq!(fake.ssm_calls.load(Ordering::SeqCst), 1); // -1 disables refresh

            let failing = Fake {
                ssm_fails: true,
                ..Fake::default()
            };
            let m = ConfigManager::new(
                failing.clone(),
                Some("http://env/?".into()),
                Some("x".into()),
                300,
                clock(&t),
            )
            .await;
            assert_eq!(m.pet_search_url().await.as_deref(), Some("http://env/?"));
            assert_eq!(m.pet_search_url().await.as_deref(), Some("http://env/?"));
            // A failed fetch doesn't reset the timer, so every lookup retries.
            assert_eq!(failing.ssm_calls.load(Ordering::SeqCst), 2);
        });
    }

    #[test]
    fn secret_cached_and_refreshed_on_interval() {
        tokio_test::block_on(async {
            let fake = Fake::default();
            *fake.secret.lock().unwrap() =
                r#"{"username":"u","password":"p","host":"h1","dbname":"d"}"#.into();
            let t = Arc::new(AtomicU64::new(10_000));
            let m = ConfigManager::new(fake.clone(), None, None, 300, clock(&t)).await;
            assert_eq!(m.db_settings().await.unwrap().host, "h1");
            *fake.secret.lock().unwrap() =
                r#"{"username":"u","password":"p","host":"h2","dbname":"d"}"#.into();
            assert_eq!(m.db_settings().await.unwrap().host, "h1");
            assert_eq!(fake.secret_calls.load(Ordering::SeqCst), 1);
            t.store(10_301, Ordering::SeqCst);
            assert_eq!(m.db_settings().await.unwrap().host, "h2");
            assert_eq!(fake.secret_calls.load(Ordering::SeqCst), 2);
        });
    }

    #[test]
    fn local_secret_reads_file() {
        tokio_test::block_on(async {
            let t = Arc::new(AtomicU64::new(10_000));
            let m = ConfigManager::new(
                Fake::default(),
                Some("u".into()),
                Some("local-secret".into()),
                -1,
                clock(&t),
            )
            .await;
            assert_eq!(m.db_settings().await.unwrap().host, "local");
        });
    }
}
