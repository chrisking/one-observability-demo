//! Request parameters as Spring binds them for the original's `SearchController`, and the
//! normalization done by its `SearchQuery`.

/// Java's `String.trim()`: strips every char up to and including U+0020 from both ends.
pub fn java_trim(s: &str) -> &str {
    s.trim_matches(|c: char| c <= '\u{20}')
}

/// The original's `SearchQuery.isEmptyParameter`: null or blank.
pub fn is_empty_parameter(s: &str) -> bool {
    java_trim(s).is_empty()
}

fn hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Percent-decode `raw` as UTF-8 (invalid escapes kept literally, invalid UTF-8 replaced).
/// With `plus_as_space`, `+` is a space, as in a query string.
pub fn percent_decode(raw: &str, plus_as_space: bool) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                if let (Some(h), Some(l)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                    out.push(h * 16 + l);
                    i += 3;
                    continue;
                }
                out.push(b'%');
            }
            b'+' if plus_as_space => out.push(b' '),
            b => out.push(b),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The query string's parameters in order, decoded as the servlet container does.
pub fn parse_query(query: Option<&str>) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for part in query.unwrap_or("").split('&') {
        if part.is_empty() {
            continue;
        }
        let (name, value) = part.split_once('=').unwrap_or((part, ""));
        let name = percent_decode(name, true);
        if name.is_empty() {
            continue;
        }
        out.push((name, percent_decode(value, true)));
    }
    out
}

/// A `@RequestParam(defaultValue = "") String`: every value of `name` joined with commas,
/// or empty when the parameter is absent.
pub fn request_param(params: &[(String, String)], name: &str) -> String {
    let values: Vec<&str> = params
        .iter()
        .filter(|(n, _)| n == name)
        .map(|(_, v)| v.as_str())
        .collect();
    values.join(",")
}

/// The raw controller arguments of `GET /api/search`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchParams {
    pub pet_type: String,
    pub pet_type_alias: String,
    pub pet_color: String,
    pub pet_color_alias: String,
    pub pet_id: String,
    pub pet_id_alias: String,
    pub user_id: String,
    pub user_id_alias: String,
    pub availability: String,
}

impl SearchParams {
    pub fn from_query(query: Option<&str>) -> Self {
        let params = parse_query(query);
        let p = |name: &str| request_param(&params, name);
        Self {
            pet_type: p("pettype"),
            pet_type_alias: p("pet_type"),
            pet_color: p("petcolor"),
            pet_color_alias: p("pet_color"),
            pet_id: p("petid"),
            pet_id_alias: p("pet_id"),
            user_id: p("userId"),
            user_id_alias: p("user_id"),
            availability: p("availability"),
        }
    }

    /// The primary name wins unless it is blank.
    fn resolve<'a>(primary: &'a str, alias: &'a str) -> &'a str {
        if is_empty_parameter(primary) {
            alias
        } else {
            primary
        }
    }

    pub fn resolved_user_id(&self) -> &str {
        Self::resolve(&self.user_id, &self.user_id_alias)
    }

    /// The `availability` filter: the raw value, compared exactly (no trimming or case
    /// folding), or `None` when absent or blank.
    pub fn availability_filter(&self) -> Option<&str> {
        (!is_empty_parameter(&self.availability)).then_some(self.availability.as_str())
    }

    pub fn query(&self) -> SearchQuery {
        SearchQuery {
            pet_type: Self::resolve(&self.pet_type, &self.pet_type_alias).to_string(),
            pet_color: Self::resolve(&self.pet_color, &self.pet_color_alias).to_string(),
            pet_id: Self::resolve(&self.pet_id, &self.pet_id_alias).to_string(),
        }
    }
}

/// The original's `SearchQuery`, after alias resolution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchQuery {
    pub pet_type: String,
    pub pet_color: String,
    pub pet_id: String,
}

impl SearchQuery {
    pub fn validated_pet_type(&self) -> String {
        if is_empty_parameter(&self.pet_type) {
            return String::new();
        }
        java_trim(&self.pet_type.to_lowercase()).to_string()
    }

    pub fn normalized_pet_color(&self) -> String {
        if is_empty_parameter(&self.pet_color) {
            return String::new();
        }
        java_trim(&self.pet_color.to_lowercase()).to_string()
    }

    pub fn normalized_pet_id(&self) -> String {
        if is_empty_parameter(&self.pet_id) {
            return String::new();
        }
        java_trim(&self.pet_id).to_string()
    }
}

/// Pet types the search accepts.
pub fn is_known_pet_type(pet_type: &str) -> bool {
    matches!(pet_type, "puppy" | "kitten" | "bunny")
}

/// The image folder of a pet type (anything unknown is a kitten, as in the original).
pub fn folder_name(pet_type: &str) -> &'static str {
    match pet_type {
        "bunny" => "bunnies",
        "puppy" => "puppies",
        _ => "kittens",
    }
}

/// `<folder>/<image>.jpg`
pub fn image_key(pet_type: &str, image: &str) -> String {
    format!("{}/{}.jpg", folder_name(pet_type), image)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trims_like_java() {
        assert_eq!(java_trim(" \t\n a b \u{1}"), "a b");
        assert_eq!(java_trim("\u{a0}x"), "\u{a0}x");
        assert!(is_empty_parameter("  \t"));
        assert!(!is_empty_parameter(" x "));
    }

    #[test]
    fn decodes_query_strings() {
        assert_eq!(
            parse_query(Some("pettype=%20kitten%20&a+b=c+d&flag&=x&&e=%zz%4")),
            vec![
                ("pettype".into(), " kitten ".into()),
                ("a b".into(), "c d".into()),
                ("flag".into(), "".into()),
                ("e".into(), "%zz%4".into()),
            ]
        );
        assert_eq!(percent_decode("/api/%73earch", false), "/api/search");
        assert_eq!(percent_decode("a+b%C3%A9%", false), "a+bé%");
        assert!(parse_query(None).is_empty());
    }

    #[test]
    fn repeated_values_are_joined_with_commas() {
        let p = SearchParams::from_query(Some("pettype=puppy&pettype=kitten"));
        assert_eq!(p.pet_type, "puppy,kitten");
        let p = SearchParams::from_query(Some("pettype=&pettype=kitten"));
        assert_eq!(p.pet_type, ",kitten");
    }

    #[test]
    fn aliases_and_precedence() {
        let q = SearchParams::from_query(Some("pet_type=kitten&pettype=puppy")).query();
        assert_eq!(q.pet_type, "puppy");
        let q = SearchParams::from_query(Some("pettype=%20&pet_type=kitten")).query();
        assert_eq!(q.pet_type, "kitten");
        let q = SearchParams::from_query(Some("pet_color=Brown&pet_id=7")).query();
        assert_eq!((q.pet_color.as_str(), q.pet_id.as_str()), ("Brown", "7"));
        let p = SearchParams::from_query(Some("user_id=u2&userId=u1"));
        assert_eq!(p.resolved_user_id(), "u1");
        let p = SearchParams::from_query(Some("user_id=u2"));
        assert_eq!(p.resolved_user_id(), "u2");
    }

    #[test]
    fn availability_filter_is_exact_and_ignores_blank() {
        let f = |q: &str| {
            SearchParams::from_query(Some(q))
                .availability_filter()
                .map(str::to_string)
        };
        assert_eq!(f("pettype=kitten"), None);
        assert_eq!(f("availability="), None);
        assert_eq!(f("availability=%20%09%20"), None);
        assert_eq!(f("availability=yes"), Some("yes".into()));
        assert_eq!(f("availability=%20YES%20"), Some(" YES ".into()));
        assert_eq!(f("availability=yes&availability=no"), Some("yes,no".into()));
        assert_eq!(f("Availability=no"), None);
    }

    #[test]
    fn normalization() {
        let q = SearchQuery {
            pet_type: " KiTTen ".into(),
            pet_color: "BROWN\t".into(),
            pet_id: " 001A ".into(),
        };
        assert_eq!(q.validated_pet_type(), "kitten");
        assert_eq!(q.normalized_pet_color(), "brown");
        assert_eq!(q.normalized_pet_id(), "001A");
        let blank = SearchQuery {
            pet_type: "  ".into(),
            pet_color: String::new(),
            pet_id: " ".into(),
        };
        assert_eq!(blank.validated_pet_type(), "");
        assert_eq!(blank.normalized_pet_color(), "");
        assert_eq!(blank.normalized_pet_id(), "");
    }

    #[test]
    fn pet_types_and_keys() {
        assert!(is_known_pet_type("bunny") && !is_known_pet_type("cat"));
        assert_eq!(image_key("puppy", "p1"), "puppies/p1.jpg");
        assert_eq!(image_key("bunny", "b1"), "bunnies/b1.jpg");
        assert_eq!(image_key("kitten", "k1"), "kittens/k1.jpg");
        assert_eq!(image_key("other", "x"), "kittens/x.jpg");
    }
}
