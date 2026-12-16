//! SOAP-layer error types.
//!
//! [`SoapError`] covers everything that can go wrong after a successful HTTP
//! response has been received: XML parse failures, missing required elements,
//! and SOAP Fault responses from the device.

use thiserror::Error;

/// Production XML resource whose workload limit was exceeded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum XmlResource {
    /// UTF-8 input bytes, including attributes and markup.
    Bytes,
    /// Element depth, with the root at depth one.
    Depth,
    /// Total elements, including self-closing elements.
    Nodes,
}

impl std::fmt::Display for XmlResource {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Bytes => "input byte",
            Self::Depth => "element depth",
            Self::Nodes => "element count",
        })
    }
}

/// Errors arising from SOAP response parsing or device-reported faults.
///
/// # Matching
///
/// This enum is `#[non_exhaustive]`: a minor release may add variants, so a
/// `match` outside this crate needs a wildcard arm.
///
/// ```
/// use oxvif::soap::SoapError;
///
/// fn subcode(err: &SoapError) -> Option<&str> {
///     match err {
///         SoapError::Fault { subcode, .. } => subcode.as_deref(),
///         _ => None,
///     }
/// }
/// ```
///
/// A `match` that lists every variant and no wildcard does not compile:
///
/// ```compile_fail,E0004
/// use oxvif::soap::SoapError;
///
/// fn kind(err: &SoapError) -> &'static str {
///     match err {
///         SoapError::XmlParse(_) => "xml",
///         SoapError::ResourceLimit { .. } => "limit",
///         SoapError::MissingBody => "body",
///         SoapError::MissingField(_) => "field",
///         SoapError::UnexpectedResponse(_) => "response",
///         SoapError::Fault { .. } => "fault",
///         SoapError::InvalidValue { .. } => "value",
///     }
/// }
/// ```
#[derive(Debug, Error, PartialEq)]
#[non_exhaustive]
pub enum SoapError {
    /// The raw response bytes could not be parsed as XML.
    #[error("XML parse error: {0}")]
    XmlParse(String),

    /// Complete production XML exceeded a workload limit. No response text is
    /// retained in this error. This local refusal is not automatically retryable.
    #[error("XML {resource} limit exceeded ({limit})")]
    ResourceLimit { resource: XmlResource, limit: usize },

    /// The response did not contain a `<s:Body>` element.
    #[error("Missing <s:Body> in SOAP response")]
    MissingBody,

    /// A required XML element or attribute was absent in the response.
    #[error("Missing required field: {0}")]
    MissingField(&'static str),

    /// The response body did not contain the expected operation response tag.
    /// This may indicate the device sent a different operation response.
    #[error("Expected response tag '{0}' not found in Body")]
    UnexpectedResponse(String),

    /// The device returned a `<s:Fault>` with a structured code and reason.
    ///
    /// `subcode` is the first `Code/Subcode/Value` (e.g. `ter:NotAuthorized`)
    /// when included. Deeper nested subcodes are not exposed by this variant;
    /// the field is not redefined as the most-specific code. Prefix spelling
    /// is retained, not namespace-normalized. `detail` is extracted readable
    /// `<Detail>` text, not the raw XML fragment.
    #[error("SOAP fault [{code}]: {reason}")]
    Fault {
        code: String,
        reason: String,
        subcode: Option<String>,
        detail: Option<String>,
    },

    /// A field was present but its value could not be interpreted.
    #[error("Invalid value '{value}' for field '{field}'")]
    InvalidValue { field: &'static str, value: String },
}

impl SoapError {
    fn standard_subcode(&self) -> Option<&str> {
        let Self::Fault {
            subcode: Some(code),
            ..
        } = self
        else {
            return None;
        };
        if let Some(expanded) = code.strip_prefix('{') {
            let (namespace, local) = expanded.split_once('}')?;
            matches!(
                namespace,
                "http://www.onvif.org/ver10/error" | "http://www.w3.org/2005/08/addressing"
            )
            .then_some(local)
        } else {
            code.rsplit(':').next()
        }
    }

    /// Whether the device explicitly reported an unsupported operation.
    pub fn action_not_supported(&self) -> bool {
        matches!(
            self.standard_subcode(),
            Some("ActionNotSupported" | "OptionalActionNotImplemented")
        )
    }

    /// Whether a device fault explicitly denied authorization.
    pub fn not_authorized(&self) -> bool {
        self.standard_subcode() == Some("NotAuthorized")
    }

    /// Convenience constructor for [`SoapError::MissingField`].
    pub fn missing(field: &'static str) -> Self {
        Self::MissingField(field)
    }

    /// Convenience constructor for [`SoapError::InvalidValue`].
    pub fn invalid(field: &'static str, value: impl Into<String>) -> Self {
        Self::InvalidValue {
            field,
            value: value.into(),
        }
    }
}
