//! [`Bound`] — a value that must not outlive the thing it borrows through a
//! raw pointer.

/// `dependent` built from `owner`, dropped before it.
///
/// Rust drops fields in declaration order, so the order of the two fields below
/// is the safety guarantee: reordering them breaks it, and the test says so.
pub struct Bound<D, O> {
    dependent: D,
    _owner: O,
}

impl<D, O> Bound<D, O> {
    /// Builds the dependent while the owner is borrowed, then keeps both.
    pub fn new(owner: O, dependent: impl FnOnce(&O) -> Option<D>) -> Option<Self> {
        dependent(&owner).map(|dependent| Self {
            dependent,
            _owner: owner,
        })
    }

    pub const fn dependent(&self) -> &D {
        &self.dependent
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::Bound;

    struct Recorded<'log>(&'static str, &'log RefCell<Vec<&'static str>>);

    impl Drop for Recorded<'_> {
        fn drop(&mut self) {
            self.1.borrow_mut().push(self.0);
        }
    }

    #[test]
    fn the_dependent_is_dropped_before_its_owner() {
        let log = RefCell::new(Vec::new());
        let bound = Bound::new(Recorded("owner", &log), |_| {
            Some(Recorded("dependent", &log))
        });

        drop(bound);

        assert_eq!(*log.borrow(), ["dependent", "owner"]);
    }

    #[test]
    fn a_dependent_that_cannot_be_built_drops_the_owner() {
        let log = RefCell::new(Vec::new());

        let bound = Bound::<(), _>::new(Recorded("owner", &log), |_| None);

        assert!(bound.is_none());
        assert_eq!(*log.borrow(), ["owner"]);
    }
}
