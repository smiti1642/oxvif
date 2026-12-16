//! Analytics service: a static catalogue of two video analytics
//! configurations, `VAC_1` and `VAC_2`.
//!
//! The mock models no `VideoAnalyticsConfiguration` in Media, so profiles do
//! not reference these tokens and nothing can change them. Each configuration
//! holds one field-detector rule and one cell-motion module whose values
//! differ, so a reader that ignores the token is visible. `MyFieldDetectorRule`
//! is the rule the event pull point reports. Both configurations are served by
//! one engine, so the supported catalogue does not depend on the token.
use crate::mock::{
    fault::{Code, Fault, INVALID_ARG_VAL, NO_CONFIG},
    helpers::soap,
    request::Node,
};

const NS: &str = "http://www.onvif.org/ver20/analytics/wsdl";
const XS: &str = "http://www.w3.org/2001/XMLSchema";

/// Rule instances one configuration can hold, as `SupportedRules/@Limit`.
const RULE_LIMIT: u32 = 4;
/// Module instances one configuration can hold, as `SupportedAnalyticsModules/@Limit`.
const MODULE_LIMIT: u32 = 2;

/// One analytics configuration: its token, its rule and its module.
struct Configuration {
    token: &'static str,
    rule: &'static str,
    /// Polygon vertices of the rule's `Field`, in normalized coordinates.
    field: &'static [(&'static str, &'static str)],
    module: &'static str,
    sensitivity: u32,
}

const CONFIGURATIONS: &[Configuration] = &[
    Configuration {
        token: "VAC_1",
        rule: "MyFieldDetectorRule",
        field: &[("-0.5", "-0.5"), ("0.5", "-0.5"), ("0.5", "0.5")],
        module: "MyCellMotionModule",
        sensitivity: 50,
    },
    Configuration {
        token: "VAC_2",
        rule: "MyFieldDetectorRule2",
        field: &[("0", "0"), ("1", "0"), ("1", "1"), ("0", "1")],
        module: "MyCellMotionModule2",
        sensitivity: 80,
    },
];

fn response(op: &str, body: &str) -> String {
    soap(
        &format!("xmlns:tan=\"{NS}\" xmlns:xs=\"{XS}\""),
        &format!("<tan:{op}Response>{body}</tan:{op}Response>"),
    )
}

/// Rule and module support are advertised; the option reads and supported
/// metadata are not routed, so their flags say so or stay absent.
pub fn resp_service_capabilities() -> String {
    response(
        "GetServiceCapabilities",
        r#"<tan:Capabilities RuleSupport="true" AnalyticsModuleSupport="true" RuleOptionsSupported="false" AnalyticsModuleOptionsSupported="false"/>"#,
    )
}

/// `GetRules`, `GetAnalyticsModules`, `GetSupportedRules` and
/// `GetSupportedAnalyticsModules`. Each requires a `ConfigurationToken` naming
/// `VAC_1` or `VAC_2`.
pub fn handle(op: &str, operation: &Node) -> String {
    let token = match operation.required_child_text(NS, "ConfigurationToken") {
        Ok(token) => token,
        Err(error) => return error.to_fault(),
    };
    let Some(c) = CONFIGURATIONS.iter().find(|c| c.token == token) else {
        return Fault::new(
            Code::Sender,
            &[INVALID_ARG_VAL, NO_CONFIG],
            &format!("Analytics configuration not found: {token}"),
        )
        .to_xml();
    };
    let body = match op {
        "GetRules" => {
            let points: String = c
                .field
                .iter()
                .map(|(x, y)| format!(r#"<tt:Point x="{x}" y="{y}"/>"#))
                .collect();
            format!(
                r#"<tan:Rule Name="{}" Type="tt:FieldDetector"><tt:Parameters><tt:ElementItem Name="Field"><tt:Polygon>{points}</tt:Polygon></tt:ElementItem></tt:Parameters></tan:Rule>"#,
                c.rule
            )
        }
        "GetAnalyticsModules" => format!(
            r#"<tan:AnalyticsModule Name="{}" Type="tt:CellMotionEngine"><tt:Parameters><tt:SimpleItem Name="Sensitivity" Value="{}"/></tt:Parameters></tan:AnalyticsModule>"#,
            c.module, c.sensitivity
        ),
        "GetSupportedRules" => format!(
            r#"<tan:SupportedRules Limit="{RULE_LIMIT}"><tt:RuleDescription Name="tt:FieldDetector"><tt:Parameters><tt:ElementItemDescription Name="Field" Type="tt:Polygon"/></tt:Parameters></tt:RuleDescription></tan:SupportedRules>"#
        ),
        // GetSupportedAnalyticsModules: dispatch routes only these four.
        _ => format!(
            r#"<tan:SupportedAnalyticsModules Limit="{MODULE_LIMIT}"><tt:AnalyticsModuleDescription Name="tt:CellMotionEngine"><tt:Parameters><tt:SimpleItemDescription Name="Sensitivity" Type="xs:integer"/></tt:Parameters></tt:AnalyticsModuleDescription></tan:SupportedAnalyticsModules>"#
        ),
    };
    response(op, &body)
}
