use actix_web::{HttpResponse, Result};

#[utoipa::path(
    get,
    path = "/api/help",
    tag = "Docs",
    responses(
        (status = 200, description = "BrainDB help markdown document", body = String, content_type = "text/markdown")
    )
)]
pub async fn get_help_docs() -> Result<HttpResponse> {
    for doc_path in [".docs/help.md", ".docs/README.md"] {
        if let Ok(content) = std::fs::read_to_string(doc_path) {
            return Ok(HttpResponse::Ok()
                .content_type("text/markdown")
                .body(content));
        }
    }

    let fallback =
        "# BrainDB_NEW Documentation\n\nProject documentation was not found in `.docs/help.md` or `.docs/README.md`.";
    Ok(HttpResponse::Ok()
        .content_type("text/markdown")
        .body(fallback))
}
