use reqwest::{Method, StatusCode, Url};
use serde_json::Value;

pub const DEFAULT_AGENT_URL: &str = "http://127.0.0.1:8461";

#[derive(Debug, thiserror::Error)]
pub enum ClientError {
    #[error("WS_AGENT_TOKEN is not set")]
    MissingToken,
    #[error("invalid WS_AGENT_URL: {0}")]
    InvalidUrl(String),
    #[error("agent API request failed: {0}")]
    Transport(#[from] reqwest::Error),
    #[error("agent API returned invalid JSON: {0}")]
    InvalidResponse(#[from] serde_json::Error),
    #[error("HTTP {status}: {message}")]
    Http { status: StatusCode, message: String },
}

#[derive(Clone)]
pub struct AgentClient {
    http: reqwest::Client,
    base_url: Url,
    token: String,
}

impl AgentClient {
    pub fn from_env() -> Result<Self, ClientError> {
        let url = std::env::var("WS_AGENT_URL").unwrap_or_else(|_| DEFAULT_AGENT_URL.to_string());
        let token = std::env::var("WS_AGENT_TOKEN").map_err(|_| ClientError::MissingToken)?;
        Self::new(&url, &token)
    }

    pub fn new(base_url: &str, token: &str) -> Result<Self, ClientError> {
        let base_url = Url::parse(base_url).map_err(|e| ClientError::InvalidUrl(e.to_string()))?;
        if !matches!(base_url.scheme(), "http" | "https") || base_url.cannot_be_a_base() {
            return Err(ClientError::InvalidUrl(
                "expected an absolute HTTP(S) URL".into(),
            ));
        }
        Ok(Self {
            http: reqwest::Client::new(),
            base_url,
            token: token.to_string(),
        })
    }

    fn url(&self, path: &[&str]) -> Result<Url, ClientError> {
        let mut url = self.base_url.clone();
        url.path_segments_mut()
            .map_err(|_| ClientError::InvalidUrl("URL cannot contain path segments".into()))?
            .pop_if_empty()
            .extend(path);
        Ok(url)
    }

    async fn request(
        &self,
        method: Method,
        path: &[&str],
        query: &[(&str, String)],
        body: Option<Value>,
    ) -> Result<Value, ClientError> {
        let mut url = self.url(path)?;
        url.query_pairs_mut()
            .extend_pairs(query.iter().map(|(key, value)| (*key, value.as_str())));
        let request = self.http.request(method, url).bearer_auth(&self.token);
        let request = match body {
            Some(body) => request.json(&body),
            None => request,
        };
        let response = request.send().await?;
        let status = response.status();
        let text = response.text().await?;
        if !status.is_success() {
            let message = serde_json::from_str::<Value>(&text)
                .ok()
                .and_then(|body| body.get("error")?.as_str().map(str::to_string))
                .unwrap_or(text);
            return Err(ClientError::Http { status, message });
        }
        Ok(serde_json::from_str(&text)?)
    }

    /// POST `body` as the raw request body (a text, not JSON).
    async fn post_raw(&self, path: &[&str], query: &[(&str, String)], body: String) -> Result<Value, ClientError> {
        let mut url = self.url(path)?;
        url.query_pairs_mut().extend_pairs(query.iter().map(|(key, value)| (*key, value.as_str())));
        let response = self.http.post(url).bearer_auth(&self.token).header("content-type", "text/plain; charset=utf-8").body(body).send().await?;
        let status = response.status();
        let text = response.text().await?;
        if !status.is_success() {
            let message = serde_json::from_str::<Value>(&text).ok().and_then(|b| b.get("error")?.as_str().map(str::to_string)).unwrap_or(text);
            return Err(ClientError::Http { status, message });
        }
        Ok(serde_json::from_str(&text)?)
    }

    pub async fn import_preview(&self, input: &str) -> Result<Value, ClientError> {
        self.request(Method::POST, &["api", "import", "preview"], &[], Some(serde_json::json!({"input": input}))).await
    }

    pub async fn import_start(&self, plan_id: &str, edits: Value) -> Result<Value, ClientError> {
        self.request(Method::POST, &["api", "import"], &[], Some(serde_json::json!({"plan_id": plan_id, "edits": edits}))).await
    }

    pub async fn import_status(&self, job: Option<u64>) -> Result<Value, ClientError> {
        match job {
            Some(id) => self.request(Method::GET, &["api", "import", "jobs", &id.to_string()], &[], None).await,
            None => self.request(Method::GET, &["api", "import", "jobs"], &[], None).await,
        }
    }

    pub async fn texts_preview(&self, manuscript: &str, text: String, format: Option<&str>, name: Option<&str>) -> Result<Value, ClientError> {
        let mut query = Vec::new();
        if let Some(f) = format {
            query.push(("format", f.to_string()));
        }
        if let Some(n) = name {
            query.push(("name", n.to_string()));
        }
        self.post_raw(&["api", "manuscripts", manuscript, "texts", "preview"], &query, text).await
    }

    pub async fn texts_import(&self, manuscript: &str, text_id: &str, layer: &str) -> Result<Value, ClientError> {
        let body = serde_json::json!({"text_id": text_id, "layer": layer});
        self.request(Method::POST, &["api", "manuscripts", manuscript, "texts"], &[], Some(body)).await
    }

    pub async fn discover_search(&self, q: &str, source: Option<&str>, page: Option<u32>) -> Result<Value, ClientError> {
        let mut query = vec![("q", q.to_string())];
        if let Some(s) = source {
            query.push(("source", s.to_string()));
        }
        if let Some(p) = page {
            query.push(("page", p.to_string()));
        }
        self.request(Method::GET, &["api", "discover"], &query, None).await
    }

    pub async fn list_manuscripts(&self) -> Result<Value, ClientError> {
        self.request(Method::GET, &["api", "manuscripts"], &[], None)
            .await
    }

    pub async fn list_pages(&self, manuscript: &str) -> Result<Value, ClientError> {
        self.request(
            Method::GET,
            &["api", "manuscripts", manuscript, "pages"],
            &[],
            None,
        )
        .await
    }

    pub async fn get_page(&self, manuscript: &str, page: &str) -> Result<Value, ClientError> {
        self.request(
            Method::GET,
            &["api", "manuscripts", manuscript, "pages", page],
            &[],
            None,
        )
        .await
    }

    pub async fn list_annotations(
        &self,
        manuscript: &str,
        page: &str,
    ) -> Result<Value, ClientError> {
        self.request(
            Method::GET,
            &[
                "api",
                "manuscripts",
                manuscript,
                "pages",
                page,
                "annotations",
            ],
            &[],
            None,
        )
        .await
    }

    pub async fn add_annotation(
        &self,
        manuscript: &str,
        page: &str,
        body: Value,
    ) -> Result<Value, ClientError> {
        self.request(
            Method::POST,
            &[
                "api",
                "manuscripts",
                manuscript,
                "pages",
                page,
                "annotations",
            ],
            &[],
            Some(body),
        )
        .await
    }

    pub async fn update_annotation(&self, id: i64, body: Value) -> Result<Value, ClientError> {
        self.request(
            Method::PATCH,
            &["api", "annotations", &id.to_string()],
            &[],
            Some(body),
        )
        .await
    }

    pub async fn events_since(&self, seq: u64, limit: Option<u64>) -> Result<Value, ClientError> {
        let mut query = vec![("since", seq.to_string())];
        if let Some(limit) = limit {
            query.push(("limit", limit.to_string()));
        }
        self.request(Method::GET, &["api", "events"], &query, None)
            .await
    }

    pub async fn focus(&self, body: Value) -> Result<Value, ClientError> {
        self.request(Method::POST, &["api", "focus"], &[], Some(body))
            .await
    }

    pub async fn page_counts(&self, manuscript: &str, page: &str) -> Result<Value, ClientError> {
        self.request(
            Method::GET,
            &["api", "manuscripts", manuscript, "pages", page, "counts"],
            &[],
            None,
        )
        .await
    }

    pub async fn export_counts(&self, manuscript: &str) -> Result<Value, ClientError> {
        self.request(
            Method::GET,
            &["api", "manuscripts", manuscript, "counts", "export"],
            &[],
            None,
        )
        .await
    }

    pub async fn list_findings(&self, manuscript: &str, page: Option<&str>, q: Option<&str>) -> Result<Value, ClientError> {
        let mut query = Vec::new();
        if let Some(page) = page {
            query.push(("page", page.to_string()));
        }
        if let Some(q) = q {
            query.push(("q", q.to_string()));
        }
        self.request(Method::GET, &["api", "manuscripts", manuscript, "findings"], &query, None).await
    }

    pub async fn put_finding(&self, manuscript: &str, key: &str, body: Value) -> Result<Value, ClientError> {
        self.request(Method::PUT, &["api", "manuscripts", manuscript, "findings", key], &[], Some(body)).await
    }

    pub async fn list_tests(&self, manuscript: &str) -> Result<Value, ClientError> {
        self.request(Method::GET, &["api", "manuscripts", manuscript, "tests"], &[], None).await
    }

    pub async fn get_test(&self, manuscript: &str, key: &str) -> Result<Value, ClientError> {
        self.request(Method::GET, &["api", "manuscripts", manuscript, "tests", key], &[], None).await
    }

    pub async fn page_tests(&self, manuscript: &str, page: &str) -> Result<Value, ClientError> {
        self.request(Method::GET, &["api", "manuscripts", manuscript, "pages", page, "tests"], &[], None).await
    }

    pub async fn page_text(&self, manuscript: &str, page: &str) -> Result<Value, ClientError> {
        self.request(Method::GET, &["api", "manuscripts", manuscript, "pages", page, "text"], &[], None).await
    }

    pub async fn get_presets(&self, manuscript: &str) -> Result<Value, ClientError> {
        self.request(Method::GET, &["api", "manuscripts", manuscript, "presets"], &[], None).await
    }

    pub async fn put_presets(&self, manuscript: &str, body: Value) -> Result<Value, ClientError> {
        self.request(Method::PUT, &["api", "manuscripts", manuscript, "presets"], &[], Some(body)).await
    }

    pub async fn list_symbols(&self, manuscript: &str) -> Result<Value, ClientError> {
        self.request(Method::GET, &["api", "manuscripts", manuscript, "symbols"], &[], None).await
    }

    pub async fn put_symbol_set(&self, manuscript: &str, set: &str, body: Value) -> Result<Value, ClientError> {
        self.request(Method::PUT, &["api", "manuscripts", manuscript, "symbols", set], &[], Some(body)).await
    }

    pub async fn put_symbol(&self, manuscript: &str, set: &str, id: &str, body: Value) -> Result<Value, ClientError> {
        self.request(Method::PUT, &["api", "manuscripts", manuscript, "symbols", set, id], &[], Some(body)).await
    }

    pub async fn list_compositions(&self, manuscript: &str) -> Result<Value, ClientError> {
        self.request(Method::GET, &["api", "manuscripts", manuscript, "compositions"], &[], None).await
    }

    pub async fn list_equations(&self, manuscript: &str) -> Result<Value, ClientError> {
        self.request(Method::GET, &["api", "manuscripts", manuscript, "equations"], &[], None).await
    }

    pub async fn kb_search(&self, q: &str, k: Option<u32>, types: Option<&str>, page: Option<&str>) -> Result<Value, ClientError> {
        let mut query = vec![("q", q.to_string())];
        if let Some(k) = k { query.push(("k", k.to_string())); }
        if let Some(t) = types { query.push(("type", t.to_string())); }
        if let Some(p) = page { query.push(("page", p.to_string())); }
        self.request(Method::GET, &["api", "kb", "search"], &query, None).await
    }

    pub async fn kb_get(&self, id: &str) -> Result<Value, ClientError> {
        self.request(Method::GET, &["api", "kb", "get"], &[("id", id.to_string())], None).await
    }
}
