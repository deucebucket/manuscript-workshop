use crate::client::{AgentClient, ClientError};
use rmcp::handler::server::{router::tool::ToolRouter, wrapper::Parameters};
use rmcp::model::{CallToolResult, ServerCapabilities, ServerConfig};
use rmcp::schemars::{self, JsonSchema};
use rmcp::{tool, tool_handler, tool_router, ServerHandler};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Clone)]
pub struct Workshop {
    client: AgentClient,
    tool_router: ToolRouter<Self>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ManuscriptParams {
    pub manuscript: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct PageParams {
    pub manuscript: String,
    pub page: String,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct AddAnnotationParams {
    pub manuscript: String,
    pub page: String,
    pub kind: String,
    pub body: String,
    pub tags: Option<Vec<String>>,
    pub region: Option<Value>,
    pub parent: Option<i64>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct UpdateAnnotationParams {
    pub id: i64,
    pub body: Option<String>,
    pub status: Option<String>,
    pub tags: Option<Vec<String>>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ListFindingsParams {
    pub manuscript: String,
    /// Only findings on this page.
    pub page: Option<String>,
    /// Words that must all appear (case-insensitive).
    pub q: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct PutFindingParams {
    pub manuscript: String,
    /// Stable id (1-128 of A-Z a-z 0-9 . _ : -); writing the same key again updates the finding.
    pub key: String,
    /// Page id, or omit for a whole-manuscript finding.
    pub page: Option<String>,
    pub title: String,
    /// Markdown.
    pub body: Option<String>,
    /// Repository path or URL the finding comes from.
    pub source: Option<String>,
    pub tags: Option<Vec<String>>,
    /// supported | not_supported | open_lead | mixed | info
    pub status: String,
    pub round: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct PutPresetsParams {
    pub manuscript: String,
    /// Tag chips: [{"name": "Water", "tags": ["pipe", "spout"]}]. Replaces the whole palette, so
    /// read it with get_tag_palette first and send it back with your change.
    pub groups: Value,
    /// Templates that ask for details when placed: [{"name": "Woman", "tag": "woman",
    /// "fields": [{"key": "hair", "label": "Hair", "type": "choice", "options": ["loose", "covered"]}]}].
    /// Field types: choice, multi, text, number.
    pub templates: Option<Value>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct PutSymbolSetParams {
    pub manuscript: String,
    /// Set id (no ':'), e.g. "glyphs" or "parts".
    pub set: String,
    pub name: String,
    pub description: Option<String>,
    pub order: Option<i64>,
    pub source: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct PutSymbolParams {
    pub manuscript: String,
    pub set: String,
    pub id: String,
    pub name: String,
    /// A complete <svg> document (no scripts, event handlers or external links; at most 64 KB).
    pub svg: String,
    /// Snap points as fractions 0..1 of the symbol's width and height: [{"name": "top", "x": 0.5, "y": 0}].
    pub anchors: Option<Value>,
    pub tags: Option<Vec<String>>,
    pub source: Option<String>,
    /// Optional provenance object: {citation, url, date_start, date_end, date_basis, date_confidence,
    /// date_source, pre1450, licence, produced, verified, verified_note, meaning, meaning_source, flags}.
    /// At most 16 KB, strings at most 2000 bytes, at most 20 flags.
    pub provenance: Option<Value>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct TestParams {
    pub manuscript: String,
    pub key: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct EventsParams {
    pub seq: u64,
    pub limit: Option<u64>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct FocusParams {
    pub manuscript: String,
    pub page: String,
    pub region: Option<Value>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct KbSearchParams {
    /// Plain-words query.
    pub q: String,
    /// Results wanted (1-30, default 10).
    pub k: Option<u32>,
    /// Comma-separated chunk types to keep (e.g. "report,finding").
    pub types: Option<String>,
    /// Only chunks that mention this page id.
    pub page: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct KbGetParams {
    /// A chunk id from kb_search, or a record key.
    pub id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ImportPreviewParams {
    /// An https link to a IIIF manifest, a IIIF collection, or a catalogue or viewer page; or a path
    /// on the machine the workshop runs on (a folder of page images, a zip, a PDF).
    pub input: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ImportStartParams {
    /// The plan_id from import_preview (a plan is kept for one hour).
    pub plan_id: String,
    /// Optional changes to what the source said: {"title", "slug", "shelfmark", "institution", "date",
    /// "licence", "attribution", "allow_duplicate"}. Licence and attribution are always kept.
    pub edits: Option<Value>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ImportStatusParams {
    /// A job id from import_start; omit to list every job.
    pub job: Option<u64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct TextsPreviewParams {
    pub manuscript: String,
    /// The transcription itself (plain text, TEI, PAGE-XML, ALTO, IVTFF, CSV/TSV or hOCR), at most 32 MiB.
    pub text: String,
    /// plain, tei, page-xml, alto, ivtff, csv, tsv or hocr; omit to detect it from the content.
    pub format: Option<String>,
    /// The file name, to help detection.
    pub name: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct TextsImportParams {
    pub manuscript: String,
    /// The text_id from texts_preview.
    pub text_id: String,
    /// Layer name (1-128 of A-Z a-z 0-9 . _ : -); importing the same text again changes nothing.
    pub layer: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct DiscoverParams {
    /// Plain words to look for.
    pub q: String,
    /// Search only this source id (see "available" in an earlier answer); omit for all.
    pub source: Option<String>,
    /// Result page, from 1.
    pub page: Option<u32>,
}

fn reply(result: Result<Value, ClientError>) -> CallToolResult {
    match result {
        Ok(value) => CallToolResult::structured(value),
        Err(error) => CallToolResult::structured_error(json!({"error": error.to_string()})),
    }
}

#[tool_router]
impl Workshop {
    pub fn new(client: AgentClient) -> Self {
        Self {
            client,
            tool_router: Self::tool_router(),
        }
    }

    #[tool(description = "Search the project knowledge base (keyword + meaning). Read-only. Every hit has a path:line or path:p.N citation, a type and a status badge from the project's board; quote the citation when you use a hit.")]
    pub async fn kb_search(&self, Parameters(p): Parameters<KbSearchParams>) -> CallToolResult {
        reply(self.client.kb_search(&p.q, p.k, p.types.as_deref(), p.page.as_deref()).await)
    }

    #[tool(description = "Get one knowledge-base chunk in full by the id from kb_search (or every chunk of a record key). Read-only.")]
    pub async fn kb_get(&self, Parameters(p): Parameters<KbGetParams>) -> CallToolResult {
        reply(self.client.kb_get(&p.id).await)
    }

    #[tool(description = "List manuscripts in the workshop library")]
    pub async fn list_manuscripts(&self) -> CallToolResult {
        reply(self.client.list_manuscripts().await)
    }

    #[tool(description = "List pages in a manuscript")]
    pub async fn list_pages(
        &self,
        Parameters(params): Parameters<ManuscriptParams>,
    ) -> CallToolResult {
        reply(self.client.list_pages(&params.manuscript).await)
    }

    #[tool(description = "Get page dimensions, original image path and tiles URL")]
    pub async fn get_page(&self, Parameters(params): Parameters<PageParams>) -> CallToolResult {
        reply(self.client.get_page(&params.manuscript, &params.page).await)
    }

    #[tool(description = "List annotations on a manuscript page")]
    pub async fn list_annotations(
        &self,
        Parameters(params): Parameters<PageParams>,
    ) -> CallToolResult {
        reply(
            self.client
                .list_annotations(&params.manuscript, &params.page)
                .await,
        )
    }

    #[tool(description = "Add an annotation to a manuscript page")]
    pub async fn add_annotation(
        &self,
        Parameters(params): Parameters<AddAnnotationParams>,
    ) -> CallToolResult {
        let body = json!({
            "kind": params.kind,
            "body": params.body,
            "tags": params.tags.unwrap_or_default(),
            "region": params.region,
            "parent": params.parent,
        });
        reply(
            self.client
                .add_annotation(&params.manuscript, &params.page, body)
                .await,
        )
    }

    #[tool(description = "Update an annotation's body, status or tags")]
    pub async fn update_annotation(
        &self,
        Parameters(params): Parameters<UpdateAnnotationParams>,
    ) -> CallToolResult {
        let id = params.id;
        let mut body = serde_json::to_value(params).expect("update parameters serialize");
        body.as_object_mut()
            .expect("update parameters are an object")
            .remove("id");
        reply(self.client.update_annotation(id, body).await)
    }

    #[tool(description = "Get the hand-entered counts (configured fields, value or null if missing, note, author) for one page")]
    pub async fn get_page_counts(&self, Parameters(params): Parameters<PageParams>) -> CallToolResult {
        reply(self.client.page_counts(&params.manuscript, &params.page).await)
    }

    #[tool(description = "Export the counts of every page of a manuscript as JSON: pages in order by configured fields, null where missing")]
    pub async fn export_counts(&self, Parameters(params): Parameters<ManuscriptParams>) -> CallToolResult {
        reply(self.client.export_counts(&params.manuscript).await)
    }

    #[tool(description = "List research findings of a manuscript (optionally one page, or matching words)")]
    pub async fn list_findings(&self, Parameters(params): Parameters<ListFindingsParams>) -> CallToolResult {
        reply(self.client.list_findings(&params.manuscript, params.page.as_deref(), params.q.as_deref()).await)
    }

    #[tool(description = "Create or update a research finding (page-level or whole-manuscript). Idempotent by key; changes are versioned.")]
    pub async fn put_finding(&self, Parameters(params): Parameters<PutFindingParams>) -> CallToolResult {
        let body = json!({
            "page": params.page,
            "title": params.title,
            "body": params.body.unwrap_or_default(),
            "source": params.source,
            "tags": params.tags.unwrap_or_default(),
            "status": params.status,
            "round": params.round,
        });
        reply(self.client.put_finding(&params.manuscript, &params.key, body).await)
    }

    #[tool(description = "List the tests run on a manuscript with their whole-manuscript results")]
    pub async fn list_tests(&self, Parameters(params): Parameters<ManuscriptParams>) -> CallToolResult {
        reply(self.client.list_tests(&params.manuscript).await)
    }

    #[tool(description = "Get one test: definition, whole-manuscript result with history, and per-page results")]
    pub async fn get_test(&self, Parameters(params): Parameters<TestParams>) -> CallToolResult {
        reply(self.client.get_test(&params.manuscript, &params.key).await)
    }

    #[tool(description = "Get every test result recorded for one page")]
    pub async fn get_page_tests(&self, Parameters(params): Parameters<PageParams>) -> CallToolResult {
        reply(self.client.page_tests(&params.manuscript, &params.page).await)
    }

    #[tool(description = "Get the transcription text layers of one page")]
    pub async fn get_page_text(&self, Parameters(params): Parameters<PageParams>) -> CallToolResult {
        reply(self.client.page_text(&params.manuscript, &params.page).await)
    }

    #[tool(description = "Get the manuscript's tag palette: tag groups and tag templates (the blanks asked when a tag is placed)")]
    pub async fn get_tag_palette(&self, Parameters(params): Parameters<ManuscriptParams>) -> CallToolResult {
        reply(self.client.get_presets(&params.manuscript).await)
    }

    #[tool(description = "Replace the manuscript's tag palette (groups and templates). Versioned. Read it first and send it back with your change.")]
    pub async fn put_tag_palette(&self, Parameters(params): Parameters<PutPresetsParams>) -> CallToolResult {
        let body = json!({"groups": params.groups, "templates": params.templates.unwrap_or_else(|| json!([]))});
        reply(self.client.put_presets(&params.manuscript, body).await)
    }

    #[tool(description = "List the reference symbol sets of a manuscript with their SVG symbols")]
    pub async fn list_symbols(&self, Parameters(params): Parameters<ManuscriptParams>) -> CallToolResult {
        reply(self.client.list_symbols(&params.manuscript).await)
    }

    #[tool(description = "Create or update a reference symbol set (versioned)")]
    pub async fn put_symbol_set(&self, Parameters(p): Parameters<PutSymbolSetParams>) -> CallToolResult {
        let body = json!({"name": p.name, "description": p.description.unwrap_or_default(), "order": p.order.unwrap_or(0), "source": p.source});
        reply(self.client.put_symbol_set(&p.manuscript, &p.set, body).await)
    }

    #[tool(description = "Create or update one SVG symbol in a reference symbol set (versioned)")]
    pub async fn put_symbol(&self, Parameters(p): Parameters<PutSymbolParams>) -> CallToolResult {
        let mut body = json!({"name": p.name, "svg": p.svg, "anchors": p.anchors.unwrap_or_else(|| json!([])),
                          "tags": p.tags.unwrap_or_default(), "source": p.source});
        if let Some(pv) = p.provenance {
            body["provenance"] = pv;
        }
        reply(self.client.put_symbol(&p.manuscript, &p.set, &p.id, body).await)
    }

    #[tool(description = "List the saved symbol compositions of a manuscript")]
    pub async fn list_compositions(&self, Parameters(params): Parameters<ManuscriptParams>) -> CallToolResult {
        reply(self.client.list_compositions(&params.manuscript).await)
    }

    #[tool(description = "List the saved symbol equations of a manuscript (terms A + B → … = C, with each term's symbol/crop/composition and transform)")]
    pub async fn list_equations(&self, Parameters(params): Parameters<ManuscriptParams>) -> CallToolResult {
        reply(self.client.list_equations(&params.manuscript).await)
    }

    #[tool(description = "Read an import source (a link to a IIIF manifest, collection or catalogue page, or a local folder, zip or PDF) and return a plan_id and a plan: title, shelfmark, institution, date, licence, attribution, page count, warnings and a duplicate warning. Nothing is imported yet.")]
    pub async fn import_preview(&self, Parameters(p): Parameters<ImportPreviewParams>) -> CallToolResult {
        reply(self.client.import_preview(&p.input).await)
    }

    #[tool(description = "Start importing the plan from import_preview (optionally with metadata edits). Returns a job; the manuscript can be browsed as soon as its first pages exist. Poll import_status.")]
    pub async fn import_start(&self, Parameters(p): Parameters<ImportStartParams>) -> CallToolResult {
        reply(self.client.import_start(&p.plan_id, p.edits.unwrap_or_else(|| json!({}))).await)
    }

    #[tool(description = "Progress of import jobs: one job by id, or all of them (state, phase, pages done and total, errors)")]
    pub async fn import_status(&self, Parameters(p): Parameters<ImportStatusParams>) -> CallToolResult {
        reply(self.client.import_status(p.job).await)
    }

    #[tool(description = "Read a transcription and show how it would be added to a manuscript: detected format, pages matched, sample lines, warnings, and a text_id. Writes nothing.")]
    pub async fn texts_preview(&self, Parameters(p): Parameters<TextsPreviewParams>) -> CallToolResult {
        reply(self.client.texts_preview(&p.manuscript, p.text, p.format.as_deref(), p.name.as_deref()).await)
    }

    #[tool(description = "Add the previewed transcription to the manuscript as a text layer with the given name. Returns how many pages were written and how many were unchanged.")]
    pub async fn texts_import(&self, Parameters(p): Parameters<TextsImportParams>) -> CallToolResult {
        reply(self.client.texts_import(&p.manuscript, &p.text_id, &p.layer).await)
    }

    #[tool(description = "Search open IIIF aggregators for manuscripts. Each source answers separately (hits with manifest links, or why it could not); pass a hit's manifest_url to import_preview.")]
    pub async fn discover_search(&self, Parameters(p): Parameters<DiscoverParams>) -> CallToolResult {
        reply(self.client.discover_search(&p.q, p.source.as_deref(), p.page).await)
    }

    #[tool(description = "Get workshop events after a sequence number")]
    pub async fn events_since(
        &self,
        Parameters(params): Parameters<EventsParams>,
    ) -> CallToolResult {
        reply(self.client.events_since(params.seq, params.limit).await)
    }

    #[tool(description = "Ask open viewers to focus on a page or region")]
    pub async fn focus(&self, Parameters(params): Parameters<FocusParams>) -> CallToolResult {
        let body = serde_json::to_value(params).expect("focus parameters serialize");
        reply(self.client.focus(body).await)
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for Workshop {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
    }
}
