//! Helpers the parser's tests share.

use serde_json::Value;

/// `tree` without source positions and trailing comments, as the coverage screen compares trees.
pub(crate) fn written(mut tree: Value) -> Value {
    tree.as_object_mut().into_iter().for_each(|map| {
        map.remove("span");
        map.remove("trailing_comments");
        map.values_mut()
            .for_each(|child| *child = written(child.take()));
    });
    tree.as_array_mut()
        .into_iter()
        .flatten()
        .for_each(|item| *item = written(item.take()));
    tree
}
