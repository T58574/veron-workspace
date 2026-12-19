use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};

/// Standardized HTTP error returned by API handlers.
///
/// Serializes as `{ "error": "<message>" }` with the attached HTTP status code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VeronError {
    pub status: StatusCode,
    pub message: String,
}

impl VeronError {
    pub fn new(status: StatusCode, message: impl Into<String>) -> Self {
        Self {
            status,
            message: message.into(),
        }
    }

    pub fn bad_request(message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, message)
    }

    pub fn forbidden(message: impl Into<String>) -> Self {
        Self::new(StatusCode::FORBIDDEN, message)
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(StatusCode::NOT_FOUND, message)
    }

    pub fn bad_gateway(message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_GATEWAY, message)
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, message)
    }
}

impl IntoResponse for VeronError {
    fn into_response(self) -> Response {
        (
            self.status,
            Json(serde_json::json!({ "error": self.message })),
        )
            .into_response()
    }
}

#[cfg(test)]
mod tests {
    use super::VeronError;
    use axum::{http::StatusCode, response::IntoResponse};

    #[tokio::test]
    async fn veron_error_serializes_as_json_error_object() {
        let resp = VeronError::bad_request("invalid name").into_response();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
        let bytes = axum::body::to_bytes(resp.into_body(), 4096).await.unwrap();
        let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(json["error"], "invalid name");
    }
}
