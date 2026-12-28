//! [`EditGate`] — which of the edits waiting for the clipboard may still be
//! made: a paste (#498) or the removal of a cut (#521).

/// Names one request to the clipboard, so that its late answer is recognised.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EditTicket(u64);

/// Tickets issued since the user last touched the address bar.
///
/// The clipboard waits for another program, so its answer can arrive after the
/// user has moved on. Closing the gate turns every answer still on its way into
/// nothing; requests made one after another are all answered.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EditGate {
    issued: u64,
    closed_below: u64,
}

impl EditGate {
    /// A ticket for a request made now.
    pub const fn issue(&mut self) -> EditTicket {
        let ticket = EditTicket(self.issued);
        self.issued = self.issued.saturating_add(1);
        ticket
    }

    /// Refuses every ticket issued so far.
    pub const fn close(&mut self) {
        self.closed_below = self.issued;
    }

    /// Whether the answer to `ticket` may still be applied.
    #[must_use]
    pub const fn admits(&self, ticket: EditTicket) -> bool {
        ticket.0 >= self.closed_below && ticket.0 < self.issued
    }
}
