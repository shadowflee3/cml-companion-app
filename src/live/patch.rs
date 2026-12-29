//! Only what changed. A change is JSON in the shape of what it changes: a field that is gone is null, and a list goes whole.
//! So there is no null in what is compared: a reading that isn't known is left out. CML.tools puts the changes together
//! again (`patch` in its lib/patch.ts).

use serde_json::{Map, Value};

/// Without fields that are null.
pub fn bare(value: Value) -> Value {
    match value {
        Value::Object(fields) => {
            Value::Object(fields.into_iter().filter(|(_, v)| !v.is_null()).map(|(k, v)| (k, bare(v))).collect())
        }
        Value::Array(list) => Value::Array(list.into_iter().map(bare).collect()),
        other => other,
    }
}

/// What turns `old` into `new`. None when they are the same. Both are `bare`.
pub fn diff(old: &Value, new: &Value) -> Option<Value> {
    let (Value::Object(before), Value::Object(after)) = (old, new) else {
        return (old != new).then(|| new.clone());
    };
    let mut changes = Map::new();
    for name in before.keys().filter(|name| !after.contains_key(*name)) {
        changes.insert(name.clone(), Value::Null);
    }
    for (name, value) in after {
        let change = before.get(name).map_or_else(|| Some(value.clone()), |old| diff(old, value));
        if let Some(change) = change {
            changes.insert(name.clone(), change);
        }
    }
    (!changes.is_empty()).then_some(Value::Object(changes))
}

/// What the site does with a change, for the tests.
#[cfg(test)]
pub fn patch(old: &mut Value, change: &Value) {
    let Value::Object(changes) = change else {
        *old = change.clone();
        return;
    };
    if !old.is_object() {
        *old = Value::Object(Map::new());
    }
    let fields = old.as_object_mut().unwrap();
    for (name, change) in changes {
        if change.is_null() {
            fields.remove(name);
        } else {
            patch(fields.entry(name).or_insert(Value::Null), change);
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_change_holds_what_is_new_and_what_is_gone() {
        let old = json!({ "t": 1, "hull": 0.9, "extra": { "speed": 10, "landed": true }, "faces": [1, 2] });
        let new = json!({ "t": 2, "hull": 0.9, "extra": { "speed": 10, "mode": "scm" }, "faces": [1, 3] });
        let change = diff(&old, &new).unwrap();
        assert_eq!(change, json!({ "t": 2, "extra": { "landed": null, "mode": "scm" }, "faces": [1, 3] }));
        let mut patched = old.clone();
        patch(&mut patched, &change);
        assert_eq!(patched, new);
        assert_eq!(diff(&new, &new), None);
    }

    #[test]
    fn what_is_not_known_is_left_out() {
        let status = json!({ "hull": null, "extra": { "speed": null, "faces": [null, 1] } });
        assert_eq!(bare(status), json!({ "extra": { "faces": [null, 1] } }));
    }
}
