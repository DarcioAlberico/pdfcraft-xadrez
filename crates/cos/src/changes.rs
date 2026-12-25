//! What a document reads differently from an earlier state of itself, object by object.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use craft_pdf::cos::{Document, Object, SourceIdentity};

/// The unsaved objects of a document at one moment, by reference: taking it copies no object.
///
/// Where `ReadState` says whether a document still reads the same, this says which objects do
/// not, so a value kept per object or per page is dropped only for those an edit changed.
#[derive(Clone)]
pub struct ObjectState {
    source: SourceIdentity,
    objects: BTreeMap<u32, (u16, Arc<Object>)>,
}

impl ObjectState {
    pub fn new(doc: &Document) -> Self {
        Self { source: doc.source_identity(), objects: unsaved(doc) }
    }

    /// The objects `doc` reads differently from this state: each one changed, added or freed on
    /// either side, by number. `None` when `doc` reads another source (a saved file read again,
    /// another document), where nothing can be told object by object. A trailer that changed
    /// changes no object, and is not said here.
    pub fn changed(&self, doc: &Document) -> Option<BTreeSet<u32>> {
        if self.source != doc.source_identity() {
            return None;
        }
        let now = unsaved(doc);
        let mut out: BTreeSet<u32> =
            self.objects.iter().filter(|(num, then)| !now.get(num).is_some_and(|n| same(then, n))).map(|(num, _)| *num).collect();
        out.extend(now.keys().filter(|num| !self.objects.contains_key(num)));
        Some(out)
    }
}

impl std::fmt::Debug for ObjectState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ObjectState").field("unsaved_objects", &self.objects.len()).finish_non_exhaustive()
    }
}

/// Every unsaved object with its generation. A freed object reads as null.
fn unsaved(doc: &Document) -> BTreeMap<u32, (u16, Arc<Object>)> {
    doc.modified_objects().into_iter().map(|num| (num, (doc.generation(num), doc.try_get(num).unwrap_or_else(|_| Arc::new(Object::Null))))).collect()
}

/// The same object, not an equal one: comparing contents would read every stream. Two nulls are
/// the same whichever they are (a freed object has no object of its own to compare).
fn same((g, a): &(u16, Arc<Object>), (h, b): &(u16, Arc<Object>)) -> bool {
    g == h && (Arc::ptr_eq(a, b) || matches!((&**a, &**b), (Object::Null, Object::Null)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A state tells which objects a later state of the same document reads differently: set,
    /// added or freed since, on either side (an undo goes back), and nothing of another document.
    #[test]
    fn a_state_says_which_objects_changed() {
        let mut doc = Document::new_empty();
        let a = doc.add(Object::Int(1));
        let b = doc.add(Object::Int(2));
        let state = ObjectState::new(&doc);
        let snapshot = doc.clone();
        assert_eq!(state.changed(&doc), Some(BTreeSet::new()));
        doc.set(a, Object::Int(3));
        let c = doc.add(Object::Int(4));
        assert_eq!(state.changed(&doc), Some(BTreeSet::from([a.num, c.num])));
        doc.free(b);
        assert_eq!(state.changed(&doc), Some(BTreeSet::from([a.num, b.num, c.num])));
        // An object freed before the state was taken, and still freed, is not a change.
        assert_eq!(ObjectState::new(&doc).changed(&doc), Some(BTreeSet::new()));
        // Back to the snapshot (an undo): what the edits changed, seen from the later state.
        assert_eq!(ObjectState::new(&doc).changed(&snapshot), Some(BTreeSet::from([a.num, b.num, c.num])));
        assert_eq!(state.changed(&snapshot), Some(BTreeSet::new()));
        let mut other = Document::new_empty();
        other.add(Object::Int(1));
        assert_eq!(state.changed(&other), None);
    }
}
