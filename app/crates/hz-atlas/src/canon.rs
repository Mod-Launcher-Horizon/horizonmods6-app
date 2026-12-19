//! Canonical JSON used as the signed payload: sorted keys at every level, no whitespace.
use serde_json::Value;

pub fn canonical_json(v: &Value) -> String {
    let mut out = String::new();
    write(v, &mut out);
    out
}

fn write(v: &Value, out: &mut String) {
    match v {
        Value::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write(item, out);
            }
            out.push(']');
        }
        Value::Object(map) => {
            // Sorted explicitly: serde_json's map order depends on a feature other crates may enable.
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            out.push('{');
            for (i, k) in keys.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&Value::String(k.clone()).to_string());
                out.push(':');
                write(&map[k], out);
            }
            out.push('}');
        }
        scalar => out.push_str(&scalar.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn sorts_keys_deeply_and_keeps_array_order() {
        let v = json!({"b":[3,{"z":1,"a":"x y"}],"a":null,"c":true});
        assert_eq!(canonical_json(&v), r#"{"a":null,"b":[3,{"a":"x y","z":1}],"c":true}"#);
    }

    #[test]
    fn escapes_keys_and_strings() {
        assert_eq!(canonical_json(&json!({"q\"":"l\n"})), r#"{"q\"":"l\n"}"#);
    }
}
