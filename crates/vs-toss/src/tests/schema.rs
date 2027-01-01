//! Looks at what the app sends with the eyes of the API: by the schemas in its own documents.
//! Those aren't in the repository. Whoever doesn't have them tests without that look.

use std::io::Write;
use std::sync::OnceLock;

use chrono::NaiveDate;
use serde_json::Value;

const DOCUMENT: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/toss/latest_openapi.json"
);

fn schemas() -> Option<&'static Value> {
    static ALL: OnceLock<Option<Value>> = OnceLock::new();
    let all = ALL.get_or_init(|| {
        let Ok(text) = std::fs::read_to_string(DOCUMENT) else {
            // Not with a macro, as the output of tests that pass isn't shown.
            let _ = writeln!(
                std::io::stderr(),
                "note: {DOCUMENT} is missing, so requests aren't compared with the schemas of the API"
            );
            return None;
        };
        let mut whole: Value = serde_json::from_str(&text).unwrap();
        Some(whole["components"]["schemas"].take())
    });
    all.as_ref()
}

fn schema(name: &str) -> &'static Value {
    &schemas().expect("looked for before")[name]
}

/// What is wrong with a body, with the path to it.
pub fn trouble(name: &str, body: &Value) -> Option<String> {
    let found = schemas().and_then(|all| look(&all[name], body, "").err());
    found.or_else(|| match name {
        "OrderCreateRequest" => priced(body, "price"),
        "ConditionalOrderCreateRequest" => conditional(body),
        _ => None,
    })
}

fn look(schema: &Value, v: &Value, path: &str) -> Result<(), String> {
    let text = v.as_str().unwrap_or_default();
    let number = v.as_f64().unwrap_or_default();
    for (key, rule) in schema.as_object().unwrap() {
        let limit = || rule.as_f64().unwrap();
        let parts = || rule.as_array().unwrap().iter();
        let is_fine = match key.as_str() {
            "$ref" => {
                let name = rule.as_str().unwrap().rsplit('/').next();
                look(self::schema(name.unwrap()), v, path)?;
                true
            }
            "allOf" => {
                for part in parts() {
                    look(part, v, path)?;
                }
                true
            }
            "oneOf" => match schema["discriminator"]["mapping"][kind(v)].as_str() {
                // So that it says what is wrong with the one that was meant.
                Some(name) => {
                    look(self::schema(name.rsplit('/').next().unwrap()), v, path)?;
                    true
                }
                None => parts().filter(|part| look(part, v, path).is_ok()).count() == 1,
            },
            "type" => match rule {
                Value::Array(all) => all.iter().any(|name| is_of(v, name)),
                name => is_of(v, name),
            },
            "enum" => parts().any(|one| one == v),
            "const" => rule == v,
            "pattern" => fits(rule.as_str().unwrap(), text),
            "minLength" => text.chars().count() as f64 >= limit(),
            "maxLength" => text.chars().count() as f64 <= limit(),
            "minimum" => number >= limit(),
            "maximum" => number <= limit(),
            "exclusiveMinimum" => number > limit(),
            "minItems" => v.as_array().unwrap().len() as f64 >= limit(),
            "format" => rule != "date" || text.parse::<NaiveDate>().is_ok(),
            "items" => {
                for (i, item) in v.as_array().unwrap().iter().enumerate() {
                    look(rule, item, &format!("{path}[{i}]"))?;
                }
                true
            }
            "required" => {
                for name in parts().map(|name| name.as_str().unwrap()) {
                    if v.get(name).is_none() {
                        return Err(format!("{path}.{name} is missing"));
                    }
                }
                true
            }
            "properties" => {
                for (name, value) in v.as_object().unwrap() {
                    // The API refuses what it doesn't know.
                    let Some(rule) = rule.get(name) else {
                        return Err(format!("{path}.{name} isn't known"));
                    };
                    look(rule, value, &format!("{path}.{name}"))?;
                }
                true
            }
            "description" | "example" | "title" | "default" | "nullable" | "discriminator" => true,
            other => panic!("{other} can't be looked at"),
        };
        if !is_fine {
            return Err(format!("{path}: {v} isn't of {key} {rule}"));
        }
    }
    Ok(())
}

fn kind(v: &Value) -> &str {
    v["type"].as_str().unwrap_or_default()
}

fn is_of(v: &Value, name: &Value) -> bool {
    match name.as_str().unwrap() {
        "object" => v.is_object(),
        "array" => v.is_array(),
        "string" => v.is_string(),
        "boolean" => v.is_boolean(),
        "number" => v.is_number(),
        "integer" => v.is_i64() || v.is_u64(),
        "null" => v.is_null(),
        other => panic!("{other}"),
    }
}

fn fits(pattern: &str, text: &str) -> bool {
    let is_number = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    match pattern {
        r"^\d+(\.\d+)?$" => text.split('.').count() <= 2 && text.split('.').all(is_number),
        r"^[a-zA-Z0-9\-_]+$" => {
            let is_known = |b: u8| b.is_ascii_alphanumeric() || b == b'-' || b == b'_';
            !text.is_empty() && text.bytes().all(is_known)
        }
        other => panic!("{other}"),
    }
}

/// The documents only say in words when there has to be a price.
fn priced(body: &Value, price: &str) -> Option<String> {
    let is_limit = body["orderType"] == "LIMIT";
    (is_limit != body[price].is_string()).then(|| format!("{price} and the type don't match"))
}

fn conditional(body: &Value) -> Option<String> {
    let is_single = body["type"] == "SINGLE";
    if is_single != body["second"].is_null() {
        return Some("the number of conditions doesn't match the type".into());
    }
    if !is_single && body["orderType"] != "LIMIT" {
        return Some("only a single one may order at the market price".into());
    }
    let legs = [&body["first"], &body["second"]].into_iter();
    let mut legs = legs.filter(|leg| !leg.is_null());
    legs.find_map(|leg| {
        let is_limit = body["orderType"] == "LIMIT";
        let is_right = is_limit == leg["orderPrice"].is_string();
        (!is_right).then(|| "orderPrice and the type don't match".into())
    })
}

#[test]
fn bodies_that_the_api_refuses_are_found() {
    use serde_json::json;
    if schemas().is_none() {
        return;
    }
    let order = json!({"symbol": "AAPL", "side": "BUY", "orderType": "LIMIT", "price": "190",
        "quantity": "1", "clientOrderId": "vs-1"});
    assert_eq!(trouble("OrderCreateRequest", &order), None);
    for (key, value) in [
        ("quantity", json!(1)),
        ("quantity", json!("1,000")),
        ("orderAmount", json!("5")),
        ("side", json!("HOLD")),
        ("clientOrderId", json!("with a space")),
        ("clientOrderId", json!("x".repeat(37))),
        ("orderType", json!("MARKET")),
        ("note", json!("")),
    ] {
        let mut wrong = order.clone();
        wrong[key] = value;
        assert!(trouble("OrderCreateRequest", &wrong).is_some(), "{wrong}");
    }
    let average = |period: u16| json!({"type": "SMA", "symbol": "AAPL", "period": period});
    let strategy = |right: Value| {
        json!({"name": "n", "baseMarket": "US", "endDate": "2026-09-10", "tradingRules":
            {"rules": [{"type": "IF", "condition": {"type": "CROSS", "direction": "UP",
                "left": average(2), "right": right}, "then": []}]}})
    };
    let look = |right| trouble("StrategyCreateRequest", &strategy(right)).unwrap_or_default();
    assert_eq!(look(average(3)), "");
    // It names the place, as the API does.
    assert!(look(average(1)).starts_with(".tradingRules.rules[0].condition.right.period"));
    assert!(look(json!({"type": "CONST", "value": "3"})).contains("right.value"));
}
