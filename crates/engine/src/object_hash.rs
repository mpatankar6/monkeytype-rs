//! Port of the `object-hash` npm package (v3, default options: sha1, hex,
//! `respectType`, sorted object keys, ordered arrays) for JSON values. The
//! client signs each result with it and the server checks the signature.
//!
//! With `respectType`, every plain object also serializes its `prototype`,
//! `__proto__` and `constructor`. Those are `Object.prototype` and the
//! `Object` function, which the hasher tracks in its circular-reference list,
//! so their output depends on whether they were seen before.

use serde_json::Value;

use crate::format::js_number_to_string;

struct Hasher {
    out: String,
    /// Objects and arrays visited so far (`context` upstream), used only for
    /// their count: JSON values are never circular.
    context_len: usize,
    /// Index of `Object.prototype` and the `Object` function in `context`.
    object_prototype: Option<usize>,
    object_fn: Option<usize>,
}

impl Hasher {
    fn string(&mut self, s: &str) {
        self.out.push_str("string:");
        self.out.push_str(&s.encode_utf16().count().to_string());
        self.out.push(':');
        self.out.push_str(s);
    }

    /// `_function(Object)`.
    fn object_function(&mut self) {
        self.out.push_str("fn:");
        self.string("[native]");
        self.string("function-name:Object");
        match self.object_fn {
            Some(i) => self.string(&format!("[CIRCULAR:{i}]")),
            None => {
                self.object_fn = Some(self.context_len);
                self.context_len += 1;
                // a native function: no special keys, and `Object` has no own enumerable keys
                self.out.push_str("object:0:");
            }
        }
    }

    /// `dispatch(Object.prototype)`.
    fn object_prototype(&mut self) {
        match self.object_prototype {
            Some(i) => self.string(&format!("[CIRCULAR:{i}]")),
            None => {
                self.object_prototype = Some(self.context_len);
                self.context_len += 1;
                self.out.push_str("object:3:");
                self.string("prototype");
                self.out.push_str(":Undefined,");
                self.string("__proto__");
                self.out.push_str(":Null,");
                self.string("constructor");
                self.out.push(':');
                self.object_function();
                self.out.push(',');
            }
        }
    }

    fn dispatch(&mut self, v: &Value) {
        match v {
            Value::Null => self.out.push_str("Null"),
            Value::Bool(b) => self.out.push_str(if *b { "bool:true" } else { "bool:false" }),
            Value::Number(n) => {
                self.out.push_str("number:");
                self.out.push_str(&js_number_to_string(n.as_f64().unwrap_or(f64::NAN)));
            }
            Value::String(s) => self.string(s),
            Value::Array(items) => {
                self.context_len += 1;
                self.out.push_str("array:");
                self.out.push_str(&items.len().to_string());
                self.out.push(':');
                for item in items {
                    self.dispatch(item);
                }
            }
            Value::Object(map) => {
                self.context_len += 1;
                let mut keys: Vec<&String> = map.keys().collect();
                // Array.prototype.sort compares UTF-16 code units
                keys.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
                self.out.push_str("object:");
                self.out.push_str(&(keys.len() + 3).to_string());
                self.out.push(':');
                self.string("prototype");
                self.out.push_str(":Undefined,");
                self.string("__proto__");
                self.out.push(':');
                self.object_prototype();
                self.out.push(',');
                self.string("constructor");
                self.out.push(':');
                self.object_function();
                self.out.push(',');
                for key in keys {
                    self.string(key);
                    self.out.push(':');
                    self.dispatch(&map[key]);
                    self.out.push(',');
                }
            }
        }
    }
}

/// The string `object-hash` feeds to sha1.
pub fn serialize(v: &Value) -> String {
    let mut h = Hasher { out: String::new(), context_len: 0, object_prototype: None, object_fn: None };
    h.dispatch(v);
    h.out
}

/// `objectHash(value)`: sha1, hex.
pub fn object_hash(v: &Value) -> String {
    sha1_smol::Sha1::from(serialize(v).as_bytes()).digest().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn serializes_like_object_hash() {
        // traced by hand from object-hash 3.0.0's typeHasher
        let s = serialize(&json!({"b": [1, "x"], "a": {"c": null}}));
        let proto = "string:9:prototype:Undefined,string:9:__proto__:";
        let ctor = "string:11:constructor:fn:string:8:[native]string:20:function-name:Object";
        let expected = format!(
            "object:5:{proto}object:3:string:9:prototype:Undefined,string:9:__proto__:Null,{ctor}object:0:,,\
             {ctor}string:12:[CIRCULAR:2],\
             string:1:a:object:4:{proto}string:12:[CIRCULAR:1],{ctor}string:12:[CIRCULAR:2],string:1:c:Null,,\
             string:1:b:array:2:number:1string:1:x,"
        );
        assert_eq!(s, expected);
    }

    #[test]
    fn hashes_with_sha1_hex() {
        let h = object_hash(&json!({"wpm": 100.5}));
        assert_eq!(h.len(), 40);
        assert_ne!(h, object_hash(&json!({"wpm": 100.4})));
        assert_eq!(h, object_hash(&json!({"wpm": 100.5})));
    }
}
