//! The search itself, as the original's `SearchController` does it: validate the pet type,
//! delay bunny searches, read the table name from SSM (cached), run one DynamoDB Scan with
//! an EQ condition per non-empty filter, and build each pet's image URL from the images CDN
//! URL in SSM (cached).

use std::collections::HashMap;
use std::future::Future;
use std::time::Duration;

use opentelemetry::trace::{FutureExt as _, Status, TraceContextExt as _, Tracer as _};
use opentelemetry::{Context, KeyValue};
use serde::Serialize;

use crate::params::ParameterRefreshManager;
use crate::query::{image_key, is_empty_parameter, is_known_pet_type, SearchParams};
use crate::telemetry::tracer;

/// How long a bunny search is held, on purpose, so the workshop shows it in traces.
pub const BUNNY_DELAY: Duration = Duration::from_millis(3000);

/// One DynamoDB attribute value, as far as the search reads it: a string, or something else
/// (which the original's `getS()` reads as `null`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Attr {
    S(String),
    Other,
}

impl Attr {
    fn s(&self) -> Option<String> {
        match self {
            Attr::S(s) => Some(s.clone()),
            Attr::Other => None,
        }
    }
}

pub type Item = HashMap<String, Attr>;

/// The AWS calls the search makes.
pub trait Backend: Send + Sync + 'static {
    /// SSM `GetParameter` (without decryption): the parameter's value.
    fn get_parameter(&self, name: &str) -> impl Future<Output = anyhow::Result<String>> + Send;
    /// One DynamoDB `Scan` page of `table` with an EQ string condition per filter.
    fn scan(
        &self,
        table: &str,
        filters: &[(&'static str, String)],
    ) -> impl Future<Output = anyhow::Result<Vec<Item>>> + Send;
}

/// A pet as the API returns it. Fields the table holds as non-strings are `null`, as in
/// the original.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Pet {
    pub petid: Option<String>,
    pub availability: Option<String>,
    pub cuteness_rate: Option<String>,
    pub petcolor: Option<String>,
    pub pettype: Option<String>,
    pub price: Option<String>,
    pub peturl: String,
}

#[derive(Debug)]
pub enum SearchResult {
    Pets(Vec<Pet>),
    /// The pet type is not one of puppy, kitten, bunny: the 404 message.
    UnknownPetType(String),
}

/// The SSM parameter names, `<PETSEARCH_PARAM_PREFIX>/<name>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParameterNames {
    pub images_cdn_url: String,
    pub s3_bucket: String,
    pub dynamodb_table: String,
}

impl ParameterNames {
    /// From the trimmed values of the four `PETSEARCH_*` variables.
    pub fn new(prefix: &str, images_cdn_url: &str, s3_bucket: &str, table: &str) -> Self {
        Self {
            images_cdn_url: format!("{prefix}/{images_cdn_url}"),
            s3_bucket: format!("{prefix}/{s3_bucket}"),
            dynamodb_table: format!("{prefix}/{table}"),
        }
    }
}

pub struct SearchService<B: Backend> {
    backend: B,
    refresh: ParameterRefreshManager,
    names: ParameterNames,
    bunny_delay: Duration,
}

/// Run `fut` in an INTERNAL span named `name`, a child of the current context.
async fn in_span<T, F>(name: &'static str, attrs: Vec<KeyValue>, fut: F) -> anyhow::Result<T>
where
    F: Future<Output = anyhow::Result<T>>,
{
    let tracer = tracer();
    let span = tracer
        .span_builder(name)
        .with_attributes(attrs)
        .start(&tracer);
    let cx = Context::current_with_span(span);
    let result = fut.with_context(cx.clone()).await;
    if let Err(e) = &result {
        cx.span().set_status(Status::error(format!("{e:#}")));
    }
    cx.span().end();
    result
}

impl<B: Backend> SearchService<B> {
    pub fn new(backend: B, refresh: ParameterRefreshManager, names: ParameterNames) -> Self {
        tracing::info!(
            "Using SSM parameter names: ImagesCDN={}, S3Bucket={}, DynamoDBTable={}",
            names.images_cdn_url,
            names.s3_bucket,
            names.dynamodb_table
        );
        Self {
            backend,
            refresh,
            names,
            bunny_delay: BUNNY_DELAY,
        }
    }

    #[cfg(test)]
    fn with_bunny_delay(mut self, delay: Duration) -> Self {
        self.bunny_delay = delay;
        self
    }

    /// `getSSMParameter`: the cached value, or a fresh one once it is due.
    async fn ssm_parameter(&self, name: &str) -> anyhow::Result<String> {
        let fut = async {
            tracing::info!("Attempting to retrieve SSM parameter: {name}");
            if !self.refresh.should_refresh(name) {
                tracing::debug!("Using cached value for SSM parameter: {name}");
                if let Some(v) = self.refresh.cached(name) {
                    return Ok(v);
                }
            }
            match self.backend.get_parameter(name).await {
                Ok(value) => {
                    let shown: String = value.chars().take(50).collect();
                    tracing::info!(
                        "Successfully retrieved SSM parameter '{name}' with value: {shown}..."
                    );
                    self.refresh.cache(name, value.clone());
                    Ok(value)
                }
                Err(e) => {
                    tracing::error!("Error retrieving SSM parameter '{name}': {e:#}");
                    let cx = Context::current();
                    let span = cx.span();
                    span.set_attribute(KeyValue::new("error", true));
                    span.set_attribute(KeyValue::new("error.parameter_name", name.to_string()));
                    Err(e.context(format!("Failed to retrieve SSM parameter: {name}")))
                }
            }
        };
        in_span(
            "Get parameter from Systems Manager or cache",
            Vec::new(),
            fut,
        )
        .await
    }

    /// `getPetUrl`: `<images CDN URL>/<folder>/<image>.jpg`.
    async fn pet_url(&self, pet_type: &str, image: &str) -> anyhow::Result<String> {
        let fut = async {
            let cdn = self.ssm_parameter(&self.names.images_cdn_url).await?;
            let key = image_key(pet_type, image);
            let url = format!("{cdn}/{key}");
            let cx = Context::current();
            let span = cx.span();
            span.set_attribute(KeyValue::new("pet.url.petType", pet_type.to_string()));
            span.set_attribute(KeyValue::new("pet.url.image", image.to_string()));
            span.set_attribute(KeyValue::new("pet.url.key", key));
            span.set_attribute(KeyValue::new("pet.url.cloudFrontUrl", url.clone()));
            Ok(url)
        };
        let result = in_span("Get Pet URL", Vec::new(), fut).await;
        if result.is_err() {
            tracing::error!(
                "Error while building CloudFront URL for petType '{pet_type}', image '{image}'"
            );
        }
        result
    }

    /// `mapToPet`: a missing attribute fails the search (the original's NullPointerException).
    async fn map_to_pet(&self, item: &Item) -> anyhow::Result<Pet> {
        let get = |name: &str| -> anyhow::Result<Option<String>> {
            item.get(name)
                .map(Attr::s)
                .ok_or_else(|| anyhow::anyhow!("pet item has no '{name}' attribute"))
        };
        let petid = get("petid")?;
        let availability = get("availability")?;
        let cuteness_rate = get("cuteness_rate")?;
        let petcolor = get("petcolor")?;
        let pettype = get("pettype")?;
        let price = get("price")?;
        let image = get("image")?;
        let Some(pet_type) = pettype.as_deref() else {
            anyhow::bail!("pet item has a non-string 'pettype'");
        };
        let peturl = self
            .pet_url(pet_type, image.as_deref().unwrap_or("null"))
            .await?;
        Ok(Pet {
            petid,
            availability,
            cuteness_rate,
            petcolor,
            pettype,
            price,
            peturl,
        })
    }

    pub async fn search(&self, params: &SearchParams) -> anyhow::Result<SearchResult> {
        let user_id = params.resolved_user_id().to_string();
        tracing::info!(
            "Search request received - userId: '{}', petType: '{}', petTypeAlias: '{}', petColor: '{}', petColorAlias: '{}', petId: '{}', petIdAlias: '{}'",
            user_id, params.pet_type, params.pet_type_alias, params.pet_color,
            params.pet_color_alias, params.pet_id, params.pet_id_alias
        );
        let query = params.query();
        let tracer = tracer();
        let span = tracer.start("Scanning DynamoDB Table");
        let cx = Context::current_with_span(span);

        let pet_type = query.validated_pet_type();
        let pet_color = query.normalized_pet_color();
        let pet_id = query.normalized_pet_id();
        tracing::info!(
            "Search query validated - userId: '{user_id}', validatedPetType: '{pet_type}', normalizedPetColor: '{pet_color}', normalizedPetId: '{pet_id}'"
        );

        if !is_empty_parameter(&pet_type) && !is_known_pet_type(&pet_type) {
            tracing::warn!(
                "Invalid pet type requested by userId '{user_id}' - petType: '{pet_type}', returning 404 error"
            );
            let message = format!("{pet_type} pet type not found");
            let span = cx.span();
            span.set_attribute(KeyValue::new("error", true));
            span.set_attribute(KeyValue::new("error.userId", user_id));
            span.set_attribute(KeyValue::new("error.message", message.clone()));
            span.end();
            return Ok(SearchResult::UnknownPetType(message));
        }

        if pet_type == "bunny" {
            tracing::info!(
                "Intentional delay triggered for userId '{user_id}' searching for bunny pets"
            );
            tokio::time::sleep(self.bunny_delay).await;
            tracing::info!("Delay completed for userId '{user_id}' bunny search");
        }

        let span = cx.span();
        for (k, v) in [
            ("search.pettype", &pet_type),
            ("search.petcolor", &pet_color),
            ("search.petid", &pet_id),
            ("search.userid", &user_id),
            ("search.input.pettype", &params.pet_type),
            ("search.input.pettype_alias", &params.pet_type_alias),
            ("search.input.petcolor", &params.pet_color),
            ("search.input.petcolor_alias", &params.pet_color_alias),
            ("search.input.petid", &params.pet_id),
            ("search.input.petid_alias", &params.pet_id_alias),
            ("search.input.userid", &params.user_id),
            ("search.input.userid_alias", &params.user_id_alias),
        ] {
            span.set_attribute(KeyValue::new(k, v.clone()));
        }

        let scan = async {
            let table = self.ssm_parameter(&self.names.dynamodb_table).await?;
            let mut filters = Vec::new();
            for (name, value) in [
                ("pettype", &pet_type),
                ("petcolor", &pet_color),
                ("petid", &pet_id),
            ] {
                if !value.is_empty() {
                    Context::current()
                        .span()
                        .set_attribute(KeyValue::new(name, value.clone()));
                    filters.push((name, value.clone()));
                }
            }
            if let Some(availability) = params.availability_filter() {
                Context::current()
                    .span()
                    .set_attribute(KeyValue::new("availability", availability.to_string()));
                filters.push(("availability", availability.to_string()));
            }
            let items = self.backend.scan(&table, &filters).await?;
            let mut pets = Vec::with_capacity(items.len());
            for item in &items {
                pets.push(self.map_to_pet(item).await?);
            }
            Ok::<_, anyhow::Error>(pets)
        };
        let result = scan.with_context(cx.clone()).await;
        let span = cx.span();
        match &result {
            Ok(pets) => {
                tracing::info!(
                    "Search completed successfully for userId '{user_id}' - returning {} pets",
                    pets.len()
                );
                crate::metrics::record_pets_returned(pets.len());
            }
            Err(e) => {
                tracing::error!(
                    "Error while searching for userId '{user_id}' with parameters - petType: '{pet_type}', petColor: '{pet_color}', petId: '{pet_id}': {e:#}"
                );
                span.set_status(Status::error(format!("{e:#}")));
                span.set_attribute(KeyValue::new("error.userId", user_id.clone()));
            }
        }
        span.end();
        result.map(SearchResult::Pets)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::params::system_clock;
    use std::sync::Mutex;

    type ScanCall = (String, Vec<(&'static str, String)>);

    #[derive(Default)]
    struct Fake {
        params: HashMap<String, String>,
        items: Vec<Item>,
        calls: Mutex<Vec<String>>,
        scans: Mutex<Vec<ScanCall>>,
    }

    impl Backend for std::sync::Arc<Fake> {
        async fn get_parameter(&self, name: &str) -> anyhow::Result<String> {
            self.calls.lock().unwrap().push(name.to_string());
            self.params
                .get(name)
                .cloned()
                .ok_or_else(|| anyhow::anyhow!("ParameterNotFound"))
        }

        async fn scan(
            &self,
            table: &str,
            filters: &[(&'static str, String)],
        ) -> anyhow::Result<Vec<Item>> {
            self.scans
                .lock()
                .unwrap()
                .push((table.to_string(), filters.to_vec()));
            Ok(self
                .items
                .iter()
                .filter(|i| {
                    filters
                        .iter()
                        .all(|(k, v)| i.get(*k) == Some(&Attr::S(v.clone())))
                })
                .cloned()
                .collect())
        }
    }

    fn item(id: &str, ty: &str, color: &str, image: &str) -> Item {
        [
            ("petid", id),
            ("availability", "yes"),
            ("cuteness_rate", "5"),
            ("petcolor", color),
            ("pettype", ty),
            ("price", "99"),
            ("image", image),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), Attr::S(v.to_string())))
        .collect()
    }

    fn service(items: Vec<Item>) -> (std::sync::Arc<Fake>, SearchService<std::sync::Arc<Fake>>) {
        let fake = std::sync::Arc::new(Fake {
            params: [
                ("/petstore/dynamodbtablename", "Pets"),
                ("/petstore/imagescdnurl", "https://cdn.example"),
            ]
            .into_iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
            items,
            ..Default::default()
        });
        let names = ParameterNames::new(
            "/petstore",
            "imagescdnurl",
            "s3bucketname",
            "dynamodbtablename",
        );
        let svc = SearchService::new(
            fake.clone(),
            ParameterRefreshManager::new(300_000, system_clock()),
            names,
        )
        .with_bunny_delay(Duration::from_millis(50));
        (fake, svc)
    }

    fn pets(r: SearchResult) -> Vec<Pet> {
        match r {
            SearchResult::Pets(p) => p,
            SearchResult::UnknownPetType(m) => panic!("unexpected 404: {m}"),
        }
    }

    #[tokio::test]
    async fn builds_one_scan_with_eq_filters_and_urls_in_scan_order() {
        let (fake, svc) = service(vec![
            item("002", "kitten", "black", "k2"),
            item("001", "puppy", "brown", "p1"),
            item("003", "bunny", "white", "b1"),
        ]);
        let all = pets(svc.search(&SearchParams::default()).await.unwrap());
        let ids: Vec<_> = all.iter().map(|p| p.petid.clone().unwrap()).collect();
        assert_eq!(ids, ["002", "001", "003"]);
        assert_eq!(all[1].peturl, "https://cdn.example/puppies/p1.jpg");
        assert_eq!(all[2].peturl, "https://cdn.example/bunnies/b1.jpg");

        let params =
            SearchParams::from_query(Some("pettype=%20PUPPY&pet_color=Brown&petid=%20001%20"));
        let found = pets(svc.search(&params).await.unwrap());
        assert_eq!(found.len(), 1);
        let scans = fake.scans.lock().unwrap();
        assert_eq!(scans.len(), 2);
        assert_eq!(scans[0], ("Pets".to_string(), vec![]));
        assert_eq!(
            scans[1].1,
            vec![
                ("pettype", "puppy".to_string()),
                ("petcolor", "brown".to_string()),
                ("petid", "001".to_string())
            ]
        );
        // Both parameters were read once and then served from the cache.
        assert_eq!(
            *fake.calls.lock().unwrap(),
            ["/petstore/dynamodbtablename", "/petstore/imagescdnurl"]
        );
    }

    #[tokio::test]
    async fn availability_is_an_exact_eq_filter_anded_with_the_others() {
        let (fake, svc) = service(vec![item("001", "puppy", "brown", "p1")]);
        let p = SearchParams::from_query(Some("availability=%20&pettype=puppy"));
        svc.search(&p).await.unwrap();
        let p = SearchParams::from_query(Some("pettype=puppy&availability=Yes&availability=no"));
        svc.search(&p).await.unwrap();
        let scans = fake.scans.lock().unwrap();
        assert_eq!(scans[0].1, vec![("pettype", "puppy".to_string())]);
        assert_eq!(
            scans[1].1,
            vec![
                ("pettype", "puppy".to_string()),
                ("availability", "Yes,no".to_string())
            ]
        );
    }

    #[tokio::test]
    async fn unknown_pet_type_is_rejected_before_any_aws_call() {
        let (fake, svc) = service(vec![]);
        let params = SearchParams::from_query(Some("pettype=puppy&pettype=kitten"));
        match svc.search(&params).await.unwrap() {
            SearchResult::UnknownPetType(m) => assert_eq!(m, "puppy,kitten pet type not found"),
            other => panic!("{other:?}"),
        }
        let params = SearchParams::from_query(Some("pet_type=%20Cat%20"));
        match svc.search(&params).await.unwrap() {
            SearchResult::UnknownPetType(m) => assert_eq!(m, "cat pet type not found"),
            other => panic!("{other:?}"),
        }
        assert!(fake.calls.lock().unwrap().is_empty());
        assert!(fake.scans.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn bunny_searches_are_delayed() {
        let (_, svc) = service(vec![item("1", "bunny", "white", "b")]);
        let t = std::time::Instant::now();
        let p = SearchParams::from_query(Some("pettype=bunny"));
        assert_eq!(pets(svc.search(&p).await.unwrap()).len(), 1);
        assert!(t.elapsed() >= Duration::from_millis(50));
    }

    #[tokio::test]
    async fn missing_parameter_or_attribute_is_an_error() {
        let (_, svc) = service(vec![]);
        let svc = SearchService {
            names: ParameterNames::new("/nope", "a", "b", "c"),
            ..svc
        };
        assert!(svc.search(&SearchParams::default()).await.is_err());

        let mut broken = item("1", "puppy", "black", "p");
        broken.remove("price");
        let (_, svc) = service(vec![broken]);
        assert!(svc.search(&SearchParams::default()).await.is_err());
    }

    #[tokio::test]
    async fn non_string_attributes_are_null() {
        let mut odd = item("1", "puppy", "black", "p");
        odd.insert("price".into(), Attr::Other);
        let (_, svc) = service(vec![odd]);
        let p = pets(svc.search(&SearchParams::default()).await.unwrap());
        assert_eq!(p[0].price, None);
        assert_eq!(
            serde_json::to_value(&p[0]).unwrap()["price"],
            serde_json::Value::Null
        );
    }
}
