//! Changes prefabs, and finds what is in them.

use serde_json::Value;

use crate::json::list;

/// Changes a prefab as one of its instances says.
pub(super) fn patch(root: &mut Value, patch: &Value) {
    let id = |target: &Value| target["IdValue"].as_str().unwrap_or_default().to_owned();
    for added in list(&patch["AddedObjects"]) {
        let container = added["ContainerProperty"].as_str().unwrap_or_default();
        let parent = find(root, &id(&added["Parent"]));
        let siblings = parent.and_then(|parent| parent.get_mut(container)?.as_array_mut());
        if let Some(siblings) = siblings {
            siblings.push(added["Data"].clone());
        }
    }
    for change in list(&patch["PropertyOverrides"]) {
        let target = find(root, &id(&change["Target"])).and_then(Value::as_object_mut);
        if let Some((target, name)) = target.zip(change["Property"].as_str()) {
            target.insert(name.to_owned(), change["Value"].clone());
        }
    }
    for removed in list(&patch["RemovedObjects"]) {
        // An object that is off is the same as none, and its parent need not be searched.
        if let Some(target) = find(root, &id(&removed["Id"])).and_then(Value::as_object_mut) {
            target.insert("Enabled".to_owned(), Value::from(false));
            target.insert("__enabled".to_owned(), Value::from(false));
        }
    }
}

/// Returns the object or component with this id.
fn find<'a>(object: &'a mut Value, id: &str) -> Option<&'a mut Value> {
    if object["__guid"] == id {
        return Some(object);
    }
    let fields = object.as_object_mut()?.iter_mut();
    let lists = fields.filter(|(name, _)| matches!(name.as_str(), "Components" | "Children"));
    let parts = lists.filter_map(|(_, list)| list.as_array_mut()).flatten();
    parts.into_iter().find_map(|part| find(part, id))
}
