//! Explicit multi-mod layering (`definitions/` insert-only + `patches/` set/replace/remove)
//! with leaf provenance tracking and deletion tombstones (`06_final_design.md §3.1`).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::DataCompileError;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModManifest {
    pub id: String,
    pub version: String,
    #[serde(default)]
    pub load_order: i32,
    #[serde(default)]
    pub dependencies: Vec<String>,
    /// Explicit mod IDs whose keys/tombstones this mod is permitted to override.
    #[serde(default)]
    pub overrides: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeafOrigin {
    pub mod_id: String,
    pub file: String,
    pub pointer: String,
    pub deleted_tombstone: bool,
}

/// Canonical pointer-tracked document merger across `base` + sorted mod stack.
#[derive(Debug, Clone, Default)]
pub struct LayeredDataMerger {
    pub root: Value,
    pub origins: BTreeMap<String, LeafOrigin>,
}

impl LayeredDataMerger {
    pub fn new() -> Self {
        Self {
            root: Value::Object(Map::new()),
            origins: BTreeMap::new(),
        }
    }

    /// Insert a base document at `mount_path` (e.g. `["rules", "core_rules"]`).
    pub fn mount_base(&mut self, mount_path: &[&str], file: &str, value: Value) -> Result<(), DataCompileError> {
        let ptr = format!("/{}", mount_path.join("/"));
        set_at_path(&mut self.root, mount_path, value.clone(), file, &ptr)?;
        record_origins(&mut self.origins, "base", file, &ptr, &value, false);
        Ok(())
    }

    /// Apply an insert-only definition file from `mod_id` at `mount_path`.
    /// Duplicate IDs (or resurrecting a tombstoned key without explicit `overrides`) are rejected!
    pub fn apply_definition(
        &mut self,
        mod_id: &str,
        overrides: &BTreeSet<String>,
        mount_path: &[&str],
        file: &str,
        entries: Value,
    ) -> Result<(), DataCompileError> {
        let Value::Object(obj) = entries else {
            return Err(DataCompileError::MergeConflict {
                file: file.to_string(),
                pointer: format!("/{}", mount_path.join("/")),
                message: "definitions file must be a JSON object mapping canonical IDs to records"
                    .to_string(),
            });
        };
        let parent_ptr = format!("/{}", mount_path.join("/"));
        let target_obj = ensure_object_at_path(&mut self.root, mount_path, file, &parent_ptr)?;

        for (id, record) in obj {
            let entry_ptr = format!("{parent_ptr}/{id}");
            if let Some(prev) = self.origins.get(&entry_ptr) {
                if prev.mod_id != mod_id && !overrides.contains(&prev.mod_id) {
                    let kind = if prev.deleted_tombstone {
                        "deleted tombstone"
                    } else {
                        "existing definition"
                    };
                    return Err(DataCompileError::MergeConflict {
                        file: file.to_string(),
                        pointer: entry_ptr,
                        message: format!(
                            "mod `{mod_id}` collides with {kind} from `{}` ({}) without declaring it in `overrides`",
                            prev.mod_id, prev.file
                        ),
                    });
                }
            }
            if target_obj.contains_key(&id) {
                return Err(DataCompileError::MergeConflict {
                    file: file.to_string(),
                    pointer: entry_ptr,
                    message: format!(
                        "definitions/ is insert-only: ID `{id}` already exists (use patches/ to modify)"
                    ),
                });
            }
            record_origins(&mut self.origins, mod_id, file, &entry_ptr, &record, false);
            target_obj.insert(id, record);
        }
        Ok(())
    }

    /// Apply an explicit patch document (`{ "target": "/rules/core_rules", "set": {...}, "replace": {...}, "remove": [...] }`).
    /// Forbids `null`-as-delete and enforces conflict checking against previous mods and deletion tombstones!
    pub fn apply_patch(
        &mut self,
        mod_id: &str,
        overrides: &BTreeSet<String>,
        file: &str,
        patch_doc: Value,
    ) -> Result<(), DataCompileError> {
        let Value::Object(obj) = patch_doc else {
            return Err(DataCompileError::MergeConflict {
                file: file.to_string(),
                pointer: "/".to_string(),
                message: "patch file must be a JSON object".to_string(),
            });
        };
        let target = obj
            .get("target")
            .and_then(|v| v.as_str())
            .ok_or_else(|| DataCompileError::MergeConflict {
                file: file.to_string(),
                pointer: "/target".to_string(),
                message: "patch document requires string `target` JSON pointer".to_string(),
            })?;
        let segments = parse_pointer(target, file)?;

        if let Some(rem) = obj.get("remove") {
            let Value::Array(keys) = rem else {
                return Err(DataCompileError::MergeConflict {
                    file: file.to_string(),
                    pointer: "/remove".to_string(),
                    message: "`remove` must be an array of field names".to_string(),
                });
            };
            for k in keys {
                let Some(field) = k.as_str() else {
                    return Err(DataCompileError::MergeConflict {
                        file: file.to_string(),
                        pointer: "/remove".to_string(),
                        message: "each entry in `remove` must be a string field name".to_string(),
                    });
                };
                let leaf_ptr = format!("{target}/{field}");
                self.check_conflict(mod_id, overrides, file, &leaf_ptr)?;
                let parent = get_object_mut(&mut self.root, &segments, file, target)?;
                parent.remove(field);
                // Record deletion tombstone so a later mod cannot silently recreate without `overrides`!
                self.origins.insert(
                    leaf_ptr.clone(),
                    LeafOrigin {
                        mod_id: mod_id.to_string(),
                        file: file.to_string(),
                        pointer: leaf_ptr,
                        deleted_tombstone: true,
                    },
                );
            }
        }

        if let Some(set_val) = obj.get("set") {
            let Value::Object(fields) = set_val else {
                return Err(DataCompileError::MergeConflict {
                    file: file.to_string(),
                    pointer: "/set".to_string(),
                    message: "`set` must be a JSON object".to_string(),
                });
            };
            for (k, v) in fields {
                if v.is_null() {
                    return Err(DataCompileError::MergeConflict {
                        file: file.to_string(),
                        pointer: format!("{target}/{k}"),
                        message: "null-as-delete is forbidden; use explicit `remove: [...]`"
                            .to_string(),
                    });
                }
                let leaf_ptr = format!("{target}/{k}");
                self.check_conflict(mod_id, overrides, file, &leaf_ptr)?;
                let parent = get_object_mut(&mut self.root, &segments, file, target)?;
                if let Some(arr_op) = parse_append_unique(v) {
                    let cur = parent
                        .entry(k.clone())
                        .or_insert_with(|| Value::Array(Vec::new()));
                    let Value::Array(existing) = cur else {
                        return Err(DataCompileError::MergeConflict {
                            file: file.to_string(),
                            pointer: leaf_ptr,
                            message: "`$op: append_unique` target is not an array".to_string(),
                        });
                    };
                    for item in arr_op {
                        if !existing.contains(&item) {
                            existing.push(item);
                        }
                    }
                    self.origins.insert(
                        leaf_ptr.clone(),
                        LeafOrigin {
                            mod_id: mod_id.to_string(),
                            file: file.to_string(),
                            pointer: leaf_ptr,
                            deleted_tombstone: false,
                        },
                    );
                } else {
                    record_origins(&mut self.origins, mod_id, file, &leaf_ptr, v, false);
                    parent.insert(k.clone(), v.clone());
                }
            }
        }

        if let Some(rep_val) = obj.get("replace") {
            if rep_val.is_null() {
                return Err(DataCompileError::MergeConflict {
                    file: file.to_string(),
                    pointer: target.to_string(),
                    message: "null-as-delete is forbidden in `replace`".to_string(),
                });
            }
            self.check_conflict(mod_id, overrides, file, target)?;
            let seg_refs: Vec<&str> = segments.iter().map(|s| s.as_str()).collect();
            set_at_path(&mut self.root, &seg_refs, rep_val.clone(), file, target)?;
            record_origins(&mut self.origins, mod_id, file, target, rep_val, false);
        }

        Ok(())
    }

    fn check_conflict(
        &self,
        mod_id: &str,
        overrides: &BTreeSet<String>,
        file: &str,
        ptr: &str,
    ) -> Result<(), DataCompileError> {
        if let Some(prev) = self.origins.get(ptr) {
            if prev.mod_id != "base" && prev.mod_id != mod_id && !overrides.contains(&prev.mod_id) {
                let kind = if prev.deleted_tombstone {
                    "deletion tombstone"
                } else {
                    "patch/definition"
                };
                return Err(DataCompileError::MergeConflict {
                    file: file.to_string(),
                    pointer: ptr.to_string(),
                    message: format!(
                        "mod `{mod_id}` conflicts with {kind} by mod `{}` ({}) — add `{}` to `overrides` in manifest.json",
                        prev.mod_id, prev.file, prev.mod_id
                    ),
                });
            }
        }
        Ok(())
    }
}

fn parse_append_unique(val: &Value) -> Option<Vec<Value>> {
    let obj = val.as_object()?;
    if obj.get("$op")?.as_str()? == "append_unique" {
        Some(obj.get("values")?.as_array()?.clone())
    } else {
        None
    }
}

fn parse_pointer(ptr: &str, file: &str) -> Result<Vec<String>, DataCompileError> {
    if !ptr.starts_with('/') || ptr.len() < 2 {
        return Err(DataCompileError::MergeConflict {
            file: file.to_string(),
            pointer: ptr.to_string(),
            message: "JSON pointer must start with '/' and be non-empty".to_string(),
        });
    }
    Ok(ptr[1..]
        .split('/')
        .map(|s| s.replace("~1", "/").replace("~0", "~"))
        .collect())
}

fn ensure_object_at_path<'a>(
    root: &'a mut Value,
    path: &[&str],
    file: &str,
    ptr: &str,
) -> Result<&'a mut Map<String, Value>, DataCompileError> {
    let mut cur = root;
    for &seg in path {
        let obj = cur.as_object_mut().ok_or_else(|| DataCompileError::MergeConflict {
            file: file.to_string(),
            pointer: ptr.to_string(),
            message: format!("path segment `{seg}` parent is not a JSON object"),
        })?;
        cur = obj
            .entry(seg.to_string())
            .or_insert_with(|| Value::Object(Map::new()));
    }
    cur.as_object_mut().ok_or_else(|| DataCompileError::MergeConflict {
        file: file.to_string(),
        pointer: ptr.to_string(),
        message: "target path is not a JSON object".to_string(),
    })
}

fn get_object_mut<'a>(
    root: &'a mut Value,
    path: &[String],
    file: &str,
    ptr: &str,
) -> Result<&'a mut Map<String, Value>, DataCompileError> {
    let mut cur = root;
    for seg in path {
        let obj = cur.as_object_mut().ok_or_else(|| DataCompileError::MergeConflict {
            file: file.to_string(),
            pointer: ptr.to_string(),
            message: format!("cannot traverse non-object at `{seg}`"),
        })?;
        cur = obj.get_mut(seg).ok_or_else(|| DataCompileError::MergeConflict {
            file: file.to_string(),
            pointer: ptr.to_string(),
            message: format!("patch target `{ptr}` does not exist (missing `{seg}`)"),
        })?;
    }
    cur.as_object_mut().ok_or_else(|| DataCompileError::MergeConflict {
        file: file.to_string(),
        pointer: ptr.to_string(),
        message: format!("patch target `{ptr}` is not a JSON object"),
    })
}

fn set_at_path(
    root: &mut Value,
    path: &[&str],
    val: Value,
    file: &str,
    ptr: &str,
) -> Result<(), DataCompileError> {
    if path.is_empty() {
        *root = val;
        return Ok(());
    }
    let parent = ensure_object_at_path(root, &path[..path.len() - 1], file, ptr)?;
    parent.insert(path[path.len() - 1].to_string(), val);
    Ok(())
}

fn record_origins(
    origins: &mut BTreeMap<String, LeafOrigin>,
    mod_id: &str,
    file: &str,
    ptr: &str,
    val: &Value,
    deleted: bool,
) {
    origins.insert(
        ptr.to_string(),
        LeafOrigin {
            mod_id: mod_id.to_string(),
            file: file.to_string(),
            pointer: ptr.to_string(),
            deleted_tombstone: deleted,
        },
    );
    if let Value::Object(obj) = val {
        for (k, child) in obj {
            let child_ptr = format!("{ptr}/{k}");
            record_origins(origins, mod_id, file, &child_ptr, child, deleted);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json_gate::parse_strict_integer_json;

    #[test]
    fn deletion_tombstone_blocks_silent_resurrection_without_override() {
        let mut m = LayeredDataMerger::new();
        m.mount_base(
            &["rules", "core_rules"],
            "core_rules.json",
            parse_strict_integer_json("core_rules.json", r#"{"bond_months": 24, "extra": 1}"#)
                .unwrap(),
        )
        .unwrap();

        let no_ov = BTreeSet::new();
        m.apply_patch(
            "mod_a",
            &no_ov,
            "mod_a/p.json",
            parse_strict_integer_json(
                "mod_a/p.json",
                r#"{"target": "/rules/core_rules", "remove": ["extra"]}"#,
            )
            .unwrap(),
        )
        .unwrap();

        // Mod B trying to recreate `extra` without declaring override on `mod_a` MUST fail!
        let conflict = m.apply_patch(
            "mod_b",
            &no_ov,
            "mod_b/p.json",
            parse_strict_integer_json(
                "mod_b/p.json",
                r#"{"target": "/rules/core_rules", "set": {"extra": 99}}"#,
            )
            .unwrap(),
        );
        assert!(conflict.is_err());

        // Declaring override on `mod_a` succeeds cleanly!
        let ov_a: BTreeSet<String> = ["mod_a".to_string()].into_iter().collect();
        m.apply_patch(
            "mod_b",
            &ov_a,
            "mod_b/p.json",
            parse_strict_integer_json(
                "mod_b/p.json",
                r#"{"target": "/rules/core_rules", "set": {"extra": 99}}"#,
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(m.root["rules"]["core_rules"]["extra"].as_i64(), Some(99));
    }

    #[test]
    fn rejects_null_as_delete_in_patch() {
        let mut m = LayeredDataMerger::new();
        m.mount_base(
            &["rules", "core_rules"],
            "core_rules.json",
            parse_strict_integer_json("core_rules.json", r#"{"bond_months": 24}"#).unwrap(),
        )
        .unwrap();
        let err = m.apply_patch(
            "mod_a",
            &BTreeSet::new(),
            "p.json",
            parse_strict_integer_json(
                "p.json",
                r#"{"target": "/rules/core_rules", "set": {"bond_months": null}}"#,
            )
            .unwrap(),
        );
        assert!(err.is_err());
    }
}
